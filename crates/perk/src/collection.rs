//! Durable sync for small collections served by one application process.
//! Use one shared Collection per file. The handler authenticates the caller
//! and supplies a stable tenant/account/profile key, never a client-supplied ID.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Mutex, time::Duration};

#[derive(Default, Clone, Serialize, Deserialize)]
struct Board {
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
    changed: tokio::sync::watch::Sender<u64>,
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
            changed: tokio::sync::watch::channel(0).0,
            retain,
            lifetime,
            independent: vec![],
        })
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
        let mut signal = self.changed.subscribe();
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
        let mut db = self.boards.lock().map_err(Error::internal)?;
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
                    let merge = base > 0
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
            self.changed.send_modify(|n| *n = n.wrapping_add(1));
        }
        let since = sequence(&request["cursor"]).unwrap_or(0);
        let gap =
            since < board.cursor.saturating_sub(board.events.len() as u64) || since > board.cursor;
        let events = board
            .events
            .iter()
            .filter(|e| gap || e["sequence"].as_u64().is_some_and(|n| n > since))
            .collect::<Vec<_>>();
        Ok(
            json!({"status":if conflict{"conflict"}else{"success"},"data":{
                "owner":board.owner,"cursor":board.cursor,"gap":gap,"events":events,"ack":ack,"merged":merged,"retain":self.retain,
                "lifetime":self.lifetime.map(|t|t.as_secs()),"records":board.records.values().collect::<Vec<_>>()
            }}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
