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
    file_limit: usize,
    early: bool,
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
            file_limit: 0,
            early: false,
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
            file_limit: 0,
            early: false,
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
        store.file_limit = self.file_limit;
        store.early = self.early;
        store.independent.clone_from(&self.independent);
        let store = Arc::new(store);
        map.insert(owner.into(), store.clone());
        Ok(Some(store))
    }

    /// Enable immutable file handles for this collection. The application
    /// decides its size cap and whether pending records may be published.
    pub fn attachments(mut self, max_bytes: usize, early: bool) -> Self {
        self.file_limit = max_bytes;
        self.early = early;
        self
    }

    fn asset(&self, owner: &str, id: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        self.file
            .with_extension("attachments")
            .join(format!("{:x}", Sha256::digest(owner.as_bytes())))
            .join(format!("{:x}.blob", Sha256::digest(id.as_bytes())))
    }

    /// Access is restricted to a verified owner and a published record.
    pub fn attachment(&self, owner: &str, id: &str) -> Result<Vec<u8>, Error> {
        if let Some(store) = self.partition(owner)? {
            return store.attachment(owner, id);
        }
        let db = self.boards.lock().map_err(Error::internal)?;
        if self.file_limit == 0
            || !db.get(owner).is_some_and(|b| {
                b.records.values().any(|r| {
                    r["fileStatus"] == "ready"
                        && r["attachments"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|key| key == id))
                })
            })
        {
            return Err(Error::NotFound);
        }
        fs::read(self.asset(owner, id)).map_err(Error::internal)
    }

    /// Remove abandoned staging files after an application chosen grace period.
    /// Never delete a handle referenced by a live or pending record.
    pub fn clean_attachments(&self, owner: &str, age: Duration) -> Result<usize, Error> {
        if let Some(store) = self.partition(owner)? {
            return store.clean_attachments(owner, age);
        }
        let db = self.boards.lock().map_err(Error::internal)?;
        let Some(board) = db.get(owner) else {
            return Ok(0);
        };
        let mut keep = std::collections::BTreeSet::new();
        for row in board.records.values() {
            for id in row["attachments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let file = self.asset(owner, id);
                keep.insert(file.with_extension("part"));
                keep.insert(file);
            }
        }
        let dir = self.asset(owner, "").parent().unwrap().to_owned();
        if !dir.exists() {
            return Ok(0);
        }
        let mut count = 0;
        for entry in fs::read_dir(dir).map_err(Error::internal)? {
            let entry = entry.map_err(Error::internal)?;
            if !keep.contains(&entry.path())
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|d| d >= age)
            {
                fs::remove_file(entry.path()).map_err(Error::internal)?;
                count += 1;
            }
        }
        Ok(count)
    }

    fn stage(&self, owner: &str, upload: &Value) -> Result<Value, Error> {
        use base64::Engine;
        use std::io::{Read, Seek, Write};
        let id = identifier(&upload["id"])?;
        let size = sequence(&upload["size"])
            .filter(|n| *n > 0 && *n <= self.file_limit as u64)
            .ok_or_else(bad)?;
        let offset = sequence(&upload["offset"]).ok_or_else(bad)?;
        let data = base64::engine::general_purpose::STANDARD
            .decode(upload["bytes"].as_str().ok_or_else(bad)?)
            .map_err(|_| bad())?;
        if data.is_empty() || data.len() > 49152 || offset + data.len() as u64 > size {
            return Err(bad());
        }
        let file = self.asset(owner, id);
        let temp = file.with_extension("part");
        fs::create_dir_all(file.parent().unwrap()).map_err(Error::internal)?;
        let complete = file.exists();
        let mut f = if complete {
            fs::File::open(&file)
        } else {
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&temp)
        }
        .map_err(Error::internal)?;
        let mut length = f.metadata().map_err(Error::internal)?.len();
        if offset > length || length > size || complete && length != size {
            return Err(bad());
        }
        f.seek(std::io::SeekFrom::Start(offset))
            .map_err(Error::internal)?;
        let overlap = (length - offset).min(data.len() as u64) as usize;
        let mut prior = vec![0; overlap];
        f.read_exact(&mut prior).map_err(Error::internal)?;
        if prior != data[..overlap] {
            return Err(bad());
        }
        if !complete {
            f.write_all(&data[overlap..]).map_err(Error::internal)?;
            f.sync_all().map_err(Error::internal)?;
            length += (data.len() - overlap) as u64;
            if length == size {
                fs::rename(temp, file).map_err(Error::internal)?
            }
        }
        Ok(json!({"status":"success","data":{"offset":length}}))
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
        if let Some(upload) = request.get("upload") {
            if self.file_limit == 0 || !db.get(owner).is_some_and(|b| request["owner"] == b.owner) {
                return Err(Error::Forbidden);
            }
            return self.stage(owner, upload);
        }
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
                            "id" | "deleted"
                                | "revision"
                                | "pending"
                                | "conflict"
                                | "fileStatus"
                                | "fileBatch"
                                | "failedFile"
                                | "pendingOp"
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
                    if let Some(batch) = change.get("finish") {
                        if !self.early
                            || !batch.is_string()
                            || fields.len() != 1
                            || fields.get("attachments").is_none()
                        {
                            return Err(bad());
                        }
                        // Finishing a reservation may never recreate a row or replace newer files.
                        conflict = deleted
                            || record["fileBatch"] != *batch
                            || record["attachments"] != patch["attachments"]
                            || !matches!(record["fileStatus"].as_str(), Some("pending" | "failed"));
                    }
                    if !conflict {
                        if let Some(files) = fields.get("attachments") {
                            let files =
                                files.as_array().filter(|a| a.len() <= 64).ok_or_else(bad)?;
                            if self.file_limit == 0 {
                                return Err(Error::Forbidden);
                            }
                            let pending = self.early
                                && change["early"] == true
                                && change.get("finish").is_none()
                                && !files.is_empty();
                            let failed = change["failed"] == true && change.get("finish").is_some();
                            for file in files {
                                let id = identifier(file)?;
                                if !pending && !failed && !self.asset(owner, id).is_file() {
                                    return Err(bad());
                                }
                            }
                            record["fileStatus"] = json!(if failed {
                                "failed"
                            } else if pending {
                                "pending"
                            } else {
                                "ready"
                            });
                            if failed && files.contains(&change["failedFile"]) {
                                record["failedFile"] = change["failedFile"].clone();
                            } else {
                                record.as_object_mut().unwrap().remove("failedFile");
                            }
                            if !failed {
                                record["fileBatch"] = json!(op)
                            }
                        }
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
            || sequence(&request["epoch"]) != Some(board.epoch);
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
    #[test]
    fn attachment_recovery_and_late_completion() {
        let path = std::env::temp_dir().join(crate::random_token());
        let open = || {
            Collection::partitioned(&path, 2, None)
                .unwrap()
                .attachments(100, true)
        };
        let c = open();
        let owner = c.sync("red", &json!({}), |_| true).unwrap()["data"]["owner"].clone();
        let upload =
            |id: &str| json!({"owner":owner,"upload":{"size":3,"offset":0,"id":id,"bytes":"YWJj"}});
        let save = json!({"owner":owner,"change":{"op":"save","id":"report","base":0,
            "patch":{"title":"Report","attachments":["one","two","three"]}}});
        assert!(c.sync("blue", &upload("one"), |_| true).is_err());
        for id in ["one", "two"] {
            c.sync("red", &upload(id), |_| true).unwrap();
        }
        assert!(c.sync("red", &save, |_| true).is_err());
        assert!(c.attachment("red", "one").is_err());
        c.sync("red", &upload("three"), |_| true).unwrap();
        drop(c);
        let c = open();
        assert_eq!(
            c.sync("red", &upload("three"), |_| true).unwrap()["data"]["offset"],
            3
        );
        for _ in 0..2 {
            let d = c.sync("red", &save, |_| true).unwrap()["data"].clone();
            assert_eq!(d["cursor"], 1);
            assert_eq!(d["records"][0]["attachments"].as_array().unwrap().len(), 3);
        }
        assert_eq!(c.attachment("red", "two").unwrap(), b"abc");
        assert!(c.attachment("blue", "two").is_err());
        let send = |change: Value| {
            c.sync("red", &json!({"owner":owner,"change":change}), |_| true)
                .unwrap()
        };
        let begin = |op: &str, base: u64| {
            send(
                json!({"op":op,"id":"x","base":base,"patch":{"title":"old","attachments":["four"]},"early":true}),
            )
        };
        let finish = |op: &str, batch: &str, failed: bool| {
            send(
                json!({"op":op,"id":"x","base":2,"finish":batch,"failed":failed,"patch":{"attachments":["four"]}}),
            )
        };
        assert_eq!(
            begin("start", 0)["data"]["records"][1]["fileStatus"],
            "pending"
        );
        assert_eq!(
            finish("error", "start", true)["data"]["records"][1]["fileStatus"],
            "failed"
        );
        send(json!({"op":"edit","id":"x","base":3,"patch":{"title":"new"}}));
        c.sync("red", &upload("four"), |_| true).unwrap();
        assert!(c.attachment("red", "four").is_err());
        for _ in 0..2 {
            let v = finish("end", "start", false);
            assert_eq!(v["data"]["cursor"], 5);
            assert_eq!(v["data"]["records"][1]["title"], "new");
            assert_eq!(v["data"]["records"][1]["fileStatus"], "ready");
        }
        begin("second", 5);
        send(json!({"op":"remove","id":"x","base":6,"patch":{"attachments":[]}}));
        assert_eq!(finish("late", "second", false)["status"], "conflict");
        begin("third", 7);
        send(json!({"op":"delete","id":"x","base":8,"patch":null}));
        assert_eq!(finish("later", "third", false)["status"], "conflict");
        assert_eq!(c.clean_attachments("red", Duration::ZERO).unwrap(), 1);
        assert!(c.attachment("red", "four").is_err());
        fs::remove_dir_all(path).unwrap();
    }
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
