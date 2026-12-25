//! Durable sync for small collections served by one application process.
//! Use one shared Collection per file. The handler authenticates the caller
//! and supplies a stable tenant/account/profile key, never a client-supplied ID.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default, Clone, Serialize, Deserialize)]
struct Board {
    #[serde(default)]
    epoch: u64,
    owner: String,
    cursor: u64,
    records: BTreeMap<String, Value>,
    changes: BTreeMap<String, BTreeMap<String, u64>>,
    receipts: BTreeMap<String, (Value, u64, bool)>,
    events: Vec<Value>,
}

/// A per-owner snapshot, durable replay receipts and a bounded activity feed.
/// Offline lifetime is granted by the server. Zero requires a live connection.
pub struct Collection {
    file: PathBuf,
    boards: Mutex<BTreeMap<String, Board>>,
    changed: Mutex<BTreeMap<String, tokio::sync::watch::Sender<u64>>>,
    partitions: Option<Mutex<BTreeMap<String, Arc<Collection>>>>,
    retain: usize,
    lifetime: Option<Duration>,
    independent: Vec<String>,
}

// Kotlin encodes an integral Double as 1.0. Keep counters exactly representable.
fn sequence(value: &Value) -> Option<u64> {
    value
        .as_f64()
        .filter(|v| (0.0..=9007199254740991.0).contains(v) && v.fract() == 0.0)
        .map(|v| v as u64)
}

fn bad() -> Error {
    Error::BadRequest("Invalid collection change".into())
}
fn identifier(v: &Value) -> Result<&str, Error> {
    v.as_str()
        .filter(|s| {
            (1..=128).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .ok_or_else(bad)
}

impl Collection {
    pub fn open(
        path: impl Into<PathBuf>,
        retain: usize,
        lifetime: Option<Duration>,
    ) -> Result<Self, Error> {
        let file = path.into();
        let boards = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(Error::internal(e)),
        };
        Ok(Self {
            file,
            boards: Mutex::new(boards),
            changed: Mutex::default(),
            partitions: None,
            retain,
            lifetime,
            independent: vec![],
        })
    }

    /// Atomically replace one owner's file per transaction. Open one shared
    /// instance per directory. Unrelated owners never wait behind a file commit.
    pub fn partitioned(
        directory: impl Into<PathBuf>,
        retain: usize,
        lifetime: Option<Duration>,
    ) -> Result<Self, Error> {
        let file = directory.into();
        fs::create_dir_all(&file).map_err(Error::internal)?;
        Ok(Self {
            file,
            boards: Mutex::default(),
            changed: Mutex::default(),
            partitions: Some(Mutex::default()),
            retain,
            lifetime,
            independent: vec![],
        })
    }

    fn partition(&self, owner: &str) -> Result<Option<Arc<Self>>, Error> {
        use sha2::{Digest, Sha256};
        let Some(map) = &self.partitions else {
            return Ok(None);
        };
        let mut map = map.lock().map_err(Error::internal)?;
        if let Some(store) = map.get(owner) {
            return Ok(Some(store.clone()));
        }
        let path = self
            .file
            .join(format!("{:x}.json", Sha256::digest(owner.as_bytes())));
        let mut store = Self::open(path, self.retain, self.lifetime)?;
        store.independent.clone_from(&self.independent);
        let store = Arc::new(store);
        map.insert(owner.into(), store.clone());
        Ok(Some(store))
    }

    /// Automatic merge requires every field on both sides to be listed here.
    pub fn independent(mut self, fields: &[&str]) -> Self {
        self.independent = fields.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Long polls wake on a write. Callers should check authorization again
    /// after waking and before returning data.
    pub async fn wait(&self, owner: &str, request: &Value) {
        if request["wait"] != true || !request["change"].is_null() {
            return;
        }
        if let Ok(Some(store)) = self.partition(owner) {
            return store.wait_local(owner, request).await;
        }
        self.wait_local(owner, request).await
    }

    async fn wait_local(&self, owner: &str, request: &Value) {
        let Ok(mut signal) = self.changed.lock().map(|mut channels| {
            channels
                .entry(owner.to_owned())
                .or_insert_with(|| tokio::sync::watch::channel(0).0)
                .subscribe()
        }) else {
            return;
        };
        let caught_up = self.boards.lock().ok().is_some_and(|b| {
            b.get(owner).is_some_and(|s| {
                sequence(&request["cursor"]) == Some(s.cursor) && request["owner"] == s.owner
            })
        });
        if caught_up {
            let _ = tokio::time::timeout(Duration::from_secs(15), signal.changed()).await;
        }
    }

    /// The validator receives the final merged record. A failed check commits nothing.
    pub fn sync(
        &self,
        owner: &str,
        request: &Value,
        validate: impl Fn(&Value) -> bool,
    ) -> Result<Value, Error> {
        if owner.is_empty() || !request.is_object() {
            return Err(bad());
        }
        if let Some(store) = self.partition(owner)? {
            return store.sync(owner, request, validate);
        }
        let mut db = self.boards.lock().map_err(Error::internal)?;
        if request["change"].is_null()
            && let Some(board) = db.get(owner)
        {
            return Ok(self.response(board, request, false, None, false));
        }
        let mut board = db.get(owner).cloned().unwrap_or_default();
        let first = board.owner.is_empty();
        if first {
            board.owner = crate::random_token()
        }
        let change = &request["change"];
        let mut ack = None;
        let mut merged = false;
        let mut conflict = false;
        let mut edited = false;
        if !change.is_null() {
            if request["owner"] != board.owner {
                return Err(Error::Forbidden);
            }
            let id = identifier(&change["id"])?;
            let op = identifier(&change["op"])?;
            let base = sequence(&change["base"]).ok_or_else(bad)?;
            let patch = change.get("patch").ok_or_else(bad)?;
            if let Some((prior, revision, combined)) = board.receipts.get(op) {
                if prior != change {
                    return Err(bad());
                }
                ack = Some(*revision);
                merged = *combined;
            } else if sequence(&change["epoch"]).unwrap_or(0) != board.epoch {
                // Never apply an operation whose deduplication history was compacted.
                conflict = true;
            } else {
                let previous = board.records.get(id);
                let revision = previous.and_then(|x| x["revision"].as_u64()).unwrap_or(0);
                let deleted = previous.is_some_and(|x| x["deleted"] == true);
                let mut record = previous.cloned().unwrap_or_else(|| json!({"id":id}));
                let changes = board.changes.entry(id.into()).or_default();
                let next = board.cursor + 1;
                if patch.is_null() {
                    conflict = !deleted && (base != revision || revision == 0);
                    record = json!({"id":id,"deleted":true});
                } else {
                    let fields = patch
                        .as_object()
                        .filter(|p| !p.is_empty())
                        .ok_or_else(bad)?;
                    if fields.keys().any(|f| {
                        matches!(
                            f.as_str(),
                            "id" | "deleted" | "revision" | "pending" | "conflict"
                        )
                    }) {
                        return Err(bad());
                    }
                    let merge = change["reviewed"] != true
                        && base > 0
                        && base < revision
                        && fields.keys().all(|k| self.independent.contains(k))
                        && changes
                            .iter()
                            .filter(|(_, v)| **v > base)
                            .all(|(k, _)| self.independent.contains(k) && !fields.contains_key(k));
                    merged = merge;
                    conflict = deleted || (base != revision && !merge);
                    if !conflict {
                        for (k, v) in fields {
                            record[k] = v.clone();
                            changes.insert(k.clone(), next);
                        }
                        if !validate(&record) {
                            return Err(bad());
                        }
                    }
                }
                if !conflict {
                    let rev = if deleted {
                        revision
                    } else {
                        board.cursor = next;
                        record["revision"] = json!(next);
                        board.records.insert(id.into(), record.clone());
                        board
                            .events
                            .push(json!({"sequence":next,"op":op,"record":record}));
                        let drop = board.events.len().saturating_sub(self.retain);
                        board.events.drain(..drop);
                        next
                    };
                    board
                        .receipts
                        .insert(op.to_owned(), (change.clone(), rev, merged));
                    ack = Some(rev);
                    edited = true;
                }
            }
        }
        if first || edited {
            // Keep the latest receipt through a rollover so a lost ACK is safe.
            if board.receipts.len() > self.retain.saturating_mul(2).max(256) {
                board.epoch += 1;
                board.receipts.retain(|id, _| change["op"] == *id);
                board.records.retain(|_, r| r["deleted"] != true);
                board.changes.retain(|id, _| board.records.contains_key(id));
            }
            let mut transaction = db.clone();
            transaction.insert(owner.into(), board.clone());
            let tmp = self
                .file
                .with_extension(format!("{}.tmp", crate::random_token()));
            let save = || -> Result<(), Error> {
                let mut f = fs::File::create_new(&tmp).map_err(Error::internal)?;
                serde_json::to_writer(&mut f, &transaction)?;
                f.sync_all().map_err(Error::internal)?;
                fs::rename(&tmp, &self.file).map_err(Error::internal)
            };
            if let Err(e) = save() {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            *db = transaction;
            if let Some(channel) = self.changed.lock().map_err(Error::internal)?.get(owner) {
                channel.send_modify(|n| *n = n.wrapping_add(1));
            }
        }
        Ok(self.response(&board, request, conflict, ack, merged))
    }
    fn response(
        &self,
        board: &Board,
        request: &Value,
        conflict: bool,
        ack: Option<u64>,
        merged: bool,
    ) -> Value {
        let since = sequence(&request["cursor"]).unwrap_or(0);
        let gap =
            since < board.cursor.saturating_sub(board.events.len() as u64) || since > board.cursor;
        let events = board
            .events
            .iter()
            .filter(|e| gap || e["sequence"].as_u64().is_some_and(|n| n > since))
            .collect::<Vec<_>>();
        let snapshot = request["owner"] != board.owner
            || gap
            || request["delta"] != true
            || request["epoch"] != board.epoch;
        let mut reply = json!({"status":if conflict{"conflict"}else{"success"},"data":{
            "owner":board.owner,"epoch":board.epoch,"cursor":board.cursor,"gap":gap,"events":events,"ack":ack,"merged":merged,"retain":self.retain,
            "lifetime":self.lifetime.map(|t|t.as_secs()),"delta":!snapshot
        }});
        if snapshot {
            reply["data"]["records"] = json!(board.records.values().collect::<Vec<_>>());
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn isolated_delta_and_expired_retry() {
        let path = std::env::temp_dir().join(crate::random_token());
        let c = Collection::partitioned(&path, 1, None)
            .unwrap()
            .independent(&["a", "b"]);
        let init = |key| c.sync(key, &json!({}), |_| true).unwrap()["data"]["owner"].clone();
        let owner = init("red");
        let blue = init("blue");
        let poll = json!({"delta":true,"wait":true,"owner":owner,"cursor":0,"epoch":0});
        let wait = c.wait("red", &poll);
        tokio::pin!(wait);
        tokio::select! {_=&mut wait=>panic!(),_=tokio::time::sleep(Duration::from_millis(2))=>{}}
        c.sync(
            "blue",
            &json!({"owner":blue,"change":{"op":"b","id":"b","base":0,"patch":{"a":1}}}),
            |_| true,
        )
        .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut wait)
                .await
                .is_err()
        );
        let send = |i: u64, base: u64, patch: Value| {
            c.sync("red",&json!({"owner":owner,"change":{"id":"x","op":i.to_string(),"base":base,"patch":patch,"reviewed":true}}),|_|true).unwrap()
        };
        let create = json!({"a":true});
        send(1, 0, create.clone());
        wait.await;
        let delta = c.sync("red", &poll, |_| true).unwrap();
        assert!(delta["data"].get("records").is_none());
        assert_eq!(delta["data"]["events"][0]["sequence"], 1);
        send(2, 1, json!({"b":true}));
        assert_eq!(send(3, 1, create.clone())["status"], "conflict");
        for n in 3..257 {
            send(n, n - 1, create.clone());
        }
        send(257, 256, Value::Null);
        assert_eq!(send(1, 0, create)["status"], "conflict");
        assert_eq!(
            c.sync("red", &json!({}), |_| true).unwrap()["data"]["records"],
            json!([])
        );
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn two_devices_receipts_conflicts_and_retention() {
        let file = std::env::temp_dir().join(format!("{}.json", crate::random_token()));
        let open = || {
            Collection::open(&file, 2, Some(Duration::from_secs(60)))
                .unwrap()
                .independent(&["colour", "done"])
        };
        let store = open();
        let owner = store.sync("a", &json!({}), |_| true).unwrap()["data"]["owner"].clone();
        let send = |s: &Collection, op: &str, base: u64, patch: Value| {
            s.sync(
                "a",
                &json!({"owner":owner,"change":{"id":"x","op":op,"base":base,"patch":patch}}),
                |_| true,
            )
            .unwrap()
        };
        let create = json!({"title":"buy milk","done":false});
        assert_eq!(send(&store, "1", 0, create.clone())["data"]["ack"], 1);
        drop(store);
        let store = open();
        assert_eq!(send(&store, "1", 0, create)["data"]["cursor"], 1);
        assert_eq!(send(&store, "2", 1, json!({"done":true}))["data"]["ack"], 2);
        let reply = send(&store, "3", 1, json!({"colour":"blue"}));
        assert_eq!(reply["data"]["ack"], 3);
        assert_eq!(reply["data"]["merged"], true);
        assert_eq!(
            send(&store, "3", 1, json!({"colour":"blue"}))["data"]["merged"],
            true
        );
        assert_eq!(reply["data"]["gap"], true);
        assert_eq!(reply["data"]["events"][0]["sequence"], 2);
        assert_eq!(
            send(&store, "4", 1, json!({"done":false}))["status"],
            "conflict"
        );
        assert_eq!(
            send(&store, "5", 1, json!({"title":"oat milk"}))["status"],
            "conflict"
        );
        assert_eq!(send(&store, "6", 2, Value::Null)["status"], "conflict");
        assert_eq!(send(&store, "7", 3, Value::Null)["data"]["ack"], 4);
        assert_eq!(
            send(&store, "8", 3, json!({"done":false}))["status"],
            "conflict"
        );
        assert!(
            store
                .sync("b", &json!({"owner":owner,"change":{"op":"1"}}), |_| true)
                .is_err()
        );
        assert_eq!(
            store.sync("b", &json!({}), |_| true).unwrap()["data"]["records"],
            json!([])
        );
        fs::remove_file(file).unwrap();
    }
}
