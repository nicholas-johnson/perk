//! Offline interaction harness. The only inputs are a compiled screen, fixture
//! replies and synthetic events. No server, process clock or platform APIs.
use perk::native_eval::{DataEntry, Loaded, Resolved, Screen, from_json};
use perk_compiler::tooling::NativeInspection;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn owner(r: &Value) -> &str {
    r["instance"].as_str().or_else(|| r["name"].as_str()).unwrap()
}
fn same_read(a: &Value, b: &Value) -> bool {
    a["name"] == b["name"] && a["args"] == b["args"]
}
fn args(r: &Value) -> Vec<(String, Option<String>)> {
    r["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().map(String::from)))
        .collect()
}

fn controls<'a>(tree: &'a [Value], out: &mut Vec<&'a Value>) {
    for node in tree {
        if node.get("widget").is_some() {
            out.push(node);
        }
        if let Some(children) = node["children"].as_array() {
            controls(children, out);
        }
    }
}
fn label(node: &Value) -> String {
    node["attrs"]["label"].as_str().map(str::to_owned).unwrap_or_else(|| {
        node["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n["text"].as_str())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

struct Replay {
    screen: Screen,
    view: Resolved,
    data: Vec<DataEntry>,
    clock: u64,
    foreground: bool,
    subscriptions: BTreeMap<String, (Value, bool)>,
    width: u32,
    next: u64,
    // Local instance -> generation. An identical read can have many subscribers.
    pending: BTreeMap<String, u64>,
    shared: BTreeSet<u64>,
    records: BTreeMap<String, String>,
    paused: BTreeSet<String>,
    timers: BTreeMap<String, (u64, u64)>,
    delayed: BTreeMap<(u64, u64), Value>,
    requests: Vec<Value>,
    ignored: Vec<u64>,
}

impl Replay {
    fn request(&mut self, r: &Value, share: bool) {
        let key = owner(r);
        let peer = self
            .view
            .sources
            .iter()
            .filter(|v| same_read(r, v))
            .find_map(|v| self.pending.get(owner(v)).filter(|t| self.shared.contains(*t)).copied());
        let ticket = if share && let Some(t) = peer {
            t
        } else {
            self.next += 1;
            if share {
                self.shared.insert(self.next);
            }
            self.requests
                .push(json!({"ticket":self.next,"at":self.clock,"source":r["name"],"instance":key,"args":r["args"]}));
            self.next
        };
        self.pending.insert(key.into(), ticket);
    }

    fn refresh(&mut self, key: &str) -> Result<(), String> {
        let r = self
            .view
            .sources
            .iter()
            .find(|r| owner(r) == key)
            .ok_or_else(|| format!("no active source instance {key}"))?
            .clone();
        if r["hideStale"] == true {
            self.data.retain(|d| d.source != key);
        }
        self.request(&r, false);
        Ok(())
    }

    fn rebuild(&mut self) -> Result<(), String> {
        for _ in 0..32 {
            let view = self.screen.resolve_at(&self.data, self.width);
            let live: BTreeSet<_> = view.sources.iter().map(owner).collect();
            self.pending.retain(|key, _| {
                live.contains(key.as_str())
                    && self
                        .view
                        .sources
                        .iter()
                        .any(|old| owner(old) == key && view.sources.iter().any(|new| owner(new) == key && same_read(old, new)))
            });
            self.shared.retain(|t| self.pending.values().any(|v| v == t));
            self.paused.retain(|key| live.contains(key.as_str()));
            self.data
                .retain(|d| view.sources.iter().any(|r| owner(r) == d.source && args(r) == d.args));
            self.timers.retain(|key, _| live.contains(key.as_str()) && self.foreground);
            let previous = std::mem::replace(&mut self.view, view);
            let mut changed = false;
            self.records.retain(|key, _| self.screen.state.contains_key(key));
            let mut widgets = vec![];
            controls(&self.view.tree, &mut widgets);
            for w in widgets {
                if w["widget"] == "TextField"
                    && let Some(record) = w["attrs"]["record"].as_str().filter(|s| !s.is_empty())
                    && let Some(slot) = self.view.input_slot(w["id"].as_str().unwrap())
                    && self.records.get(&slot).is_none_or(|old| old != record)
                {
                    self.records.insert(slot.clone(), record.into());
                    self.screen
                        .state
                        .insert(slot, from_json(&json!(w["attrs"]["initial"].as_str().unwrap_or_default())));
                    changed = true;
                }
            }
            for r in self.view.sources.clone() {
                let key = owner(&r);
                let entry = self.data.iter().find(|d| d.source == key);
                let status = match entry.map(|e| &e.loaded) {
                    None => "loading",
                    Some(_) if self.pending.contains_key(key) => "stale",
                    Some(Loaded::Failed(_)) => "failed",
                    Some(Loaded::Value(_)) => "fresh",
                };
                if let Some(slot) = r["status"].as_str() {
                    let v = from_json(&json!(status));
                    if self.screen.state.get(slot) != Some(&v) {
                        self.screen.state.insert(slot.into(), v);
                        changed = true;
                    }
                }
                if r["poll"].is_null() && entry.is_some() {
                    self.paused.insert(key.to_string());
                } else if entry.is_none() {
                    self.paused.remove(key);
                }
                if entry.is_none() && !self.pending.contains_key(key) {
                    self.request(&r, true);
                }
                if let Some(seconds) = r["poll"].as_u64().filter(|_| self.foreground) {
                    let prior = previous.sources.iter().find(|v| owner(v) == key && same_read(v, &r));
                    if prior.is_none() || self.timers.get(key).map(|t| t.0) != Some(seconds) {
                        self.timers.insert(key.into(), (seconds, self.clock.saturating_add(seconds)));
                        if self.paused.remove(key) && prior.is_some_and(|v| v["poll"].is_null()) && !self.pending.contains_key(key) {
                            self.refresh(key)?;
                            changed = true;
                        }
                    }
                } else {
                    self.timers.remove(key);
                }
            }
            if !changed {
                return Ok(());
            }
        }
        Err("source status bindings did not settle".into())
    }

    fn complete(&mut self, ticket: u64, step: &Value) -> Result<(), String> {
        let mut accepted = false;
        for r in &self.view.sources {
            let key = owner(r);
            if self.pending.get(key) != Some(&ticket) {
                continue;
            }
            self.pending.remove(key);
            self.data.retain(|d| d.source != key);
            let loaded = if let Some(error) = step["error"].as_str() {
                Loaded::Failed(error.into())
            } else {
                Loaded::Value(from_json(step.get("value").ok_or("reply needs value or error")?))
            };
            self.data.push(DataEntry {
                source: key.into(),
                args: args(r),
                loaded,
            });
            accepted = true;
        }
        if !accepted {
            self.ignored.push(ticket);
        }
        self.rebuild()
    }

    fn advance(&mut self, seconds: u64) -> Result<(), String> {
        let end = self.clock.checked_add(seconds).ok_or("clock overflow")?;
        // A pending read cannot poll again. Skip missed ticks in one jump.
        loop {
            let due = self
                .timers
                .iter()
                .filter(|(k, _)| !self.pending.contains_key(*k))
                .map(|(_, t)| t.1)
                .chain(self.delayed.keys().map(|p| p.0))
                .min();
            let next = due.unwrap_or(end).min(end);
            self.clock = next;
            let mut fire = vec![];
            for (key, (period, at)) in &mut self.timers {
                if *at <= next {
                    if !self.pending.contains_key(key) {
                        fire.push(key.clone());
                    }
                    *at = next.checked_add(*period - (next - *at) % *period).ok_or("clock overflow")?;
                }
            }
            for key in fire {
                self.refresh(&key)?;
            }
            while let Some((&(at, _), _)) = self.delayed.first_key_value()
                && at <= next
            {
                let ((_, ticket), step) = self.delayed.pop_first().unwrap();
                self.complete(ticket, &step)?;
            }
            if next == end {
                break;
            }
        }
        Ok(())
    }

    fn step(&mut self, step: &Value) -> Result<(), String> {
        if let Some(ticket) = step["reply"].as_u64() {
            if ticket == 0 || ticket > self.next {
                return Err(format!("unknown request ticket {ticket}"));
            }
            let after = step["after"].as_u64().unwrap_or(0);
            if after == 0 {
                return self.complete(ticket, step);
            }
            self.delayed
                .insert((self.clock.checked_add(after).ok_or("clock overflow")?, ticket), step.clone());
        } else if let Some(seconds) = step["advance"].as_u64() {
            self.advance(seconds)?;
        } else if let Some(key) = step["refresh"].as_str() {
            self.refresh(key)?;
        } else if let Some(visible) = step["foreground"].as_bool() {
            if !self.foreground && visible {
                for r in self.view.sources.clone() {
                    if !self.pending.contains_key(owner(&r)) {
                        self.refresh(owner(&r))?;
                    }
                }
            }
            self.foreground = visible;
        } else if let Some(event) = step["event"].as_str() {
            let mut widgets = vec![];
            controls(&self.view.tree, &mut widgets);
            controls(&self.view.services, &mut widgets);
            widgets.retain(|w| {
                if let Some(service) = step["service"].as_str() {
                    w["attrs"]["name"] == service && w["widget"] == "Service"
                } else if let Some(id) = step["id"].as_str() {
                    w["id"] == id
                } else {
                    step["label"] == label(w)
                }
            });
            let node = match widgets.as_slice() {
                [only] => *only,
                _ if step["index"].is_u64() => *widgets
                    .get(step["index"].as_u64().unwrap() as usize)
                    .ok_or("no matching control at index")?,
                _ => {
                    return Err(format!(
                        "expected one control, matched {}. Specify id or label and index",
                        widgets.len()
                    ));
                }
            };
            let id = node["id"].as_str().unwrap();
            let attrs = &node["attrs"];
            if attrs["disabled"] == true {
                return Err(format!("{id} is disabled"));
            }
            if event == "click"
                && let Some(key) = attrs["refresh"].as_str()
            {
                self.refresh(&key.to_owned())?;
            } else if event == "click"
                && let Some(slot) = attrs["result"].as_str()
            {
                let answer = step.get("result").ok_or("a command click needs a synthetic result")?;
                self.screen.state.insert(slot.into(), from_json(answer));
                if answer["status"] == "success"
                    && let Some(key) = attrs["invalidate"].as_str()
                {
                    self.refresh(&key.to_owned())?;
                }
            } else {
                let results = step["results"].as_array().map(Vec::as_slice)
                    .or_else(||step.get("result").map(std::slice::from_ref)).unwrap_or_default();
                if !self.screen.dispatch_with_results(&self.view, id, event, step["value"].as_str(), results) {
                    return Err(format!("no matching {event} handler, invalid input or missing synthetic results on {id}"));
                }
            }
        } else if let Some(expect) = step.get("expect") {
            if expect.as_object().is_none_or(|o| o.is_empty()) {
                return Err("empty assertion".into());
            }
            let mut widgets = vec![];
            controls(&self.view.tree, &mut widgets);
            for (key, want) in expect.as_object().unwrap() {
                let got = match key.as_str() {
                    "pending" => json!(self.pending.values().collect::<BTreeSet<_>>().len()),
                    "requests" => json!(self.next),
                    "labels" => json!(widgets.iter().map(|w| label(w)).collect::<Vec<_>>()),
                    "values" => json!(
                        widgets
                            .iter()
                            .filter(|w| w["widget"] == "TextField")
                            .map(|w| &w["attrs"]["value"])
                            .collect::<Vec<_>>()
                    ),
                    "state" => self.screen.state_json(),
                    _ => return Err(format!("unknown assertion {key}")),
                };
                if got != *want {
                    return Err(format!("expected {key} {want}, got {got}"));
                }
            }
        } else {
            return Err("expected event, refresh, reply, advance, foreground or expect".into());
        }
        self.rebuild()
    }

    fn snapshot(&mut self, prior: &Value) -> Value {
        let state = self.screen.state_json();
        let mut changed = state.as_object().unwrap().clone();
        changed.retain(|key, value| prior.get(key) != Some(value));
        let removed = prior
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys())
            .filter(|k| state.get(*k).is_none())
            .collect::<Vec<_>>();
        let mut widgets = vec![];
        controls(&self.view.tree, &mut widgets);
        let widgets: Vec<_> = widgets
            .iter()
            .map(|w| json!({"id":w["id"],"widget":w["widget"],"label":label(w),"on":w["on"],"value":w["attrs"]["value"]}))
            .collect();
        let mut lifecycle = Vec::new();
        let mut active = BTreeMap::new();
        for request in &self.view.services {
            if request["widget"] == "Appearance" { continue }
            let id = request["id"].as_str().unwrap();
            let attrs = &request["attrs"];
            let old = self.subscriptions.remove(id);
            let replaced = old.as_ref().is_some_and(|(v, _)| v["identity"] != attrs["identity"] || v["name"] != attrs["name"]);
            if replaced { lifecycle.push(json!({"id":id, "event":"dispose"})); }
            if replaced || old.is_none() { lifecycle.push(json!({"id":id, "event":"start"})); }
            if old.as_ref().is_some_and(|(v, _)| v != attrs) && !replaced {
                lifecycle.push(json!({"id":id, "event":"update"}));
            }
            if replaced || old.as_ref().is_none_or(|(_, was)| *was != self.foreground) {
                lifecycle.push(json!({"id":id, "event":if self.foreground { "resume" } else { "suspend" }}));
            }
            active.insert(id.to_owned(), (attrs.clone(), self.foreground));
        }
        for id in self.subscriptions.keys() {
            lifecycle.push(json!({"id":id, "event":"dispose"}));
        }
        self.subscriptions = active;
        json!({"lifecycle":lifecycle,"at":self.clock,"changed":changed,"removed":removed,"requests":std::mem::take(&mut self.requests),
            "ignored":std::mem::take(&mut self.ignored),"pending":self.pending,"sources":self.view.sources,"widgets":widgets,"services":self.view.services})
    }
}

pub(super) fn run(compiled: &NativeInspection, fixture: &Value) -> Result<Value, String> {
    let steps = fixture["steps"].as_array().ok_or("scenario needs a steps array")?;
    let mut session = Replay {
        screen: Screen::open(&compiled.document, &compiled.params)?,
        view: Resolved::default(),
        data: vec![],
        clock: 0,
        foreground: true,
        subscriptions: BTreeMap::new(),
        width: fixture["width"].as_u64().unwrap_or(390).try_into().map_err(|_| "invalid width")?,
        next: 0,
        pending: BTreeMap::new(),
        shared: BTreeSet::new(),
        records: BTreeMap::new(),
        paused: BTreeSet::new(),
        timers: BTreeMap::new(),
        delayed: BTreeMap::new(),
        requests: vec![],
        ignored: vec![],
    };
    session.rebuild()?;
    let mut trace = vec![session.snapshot(&Value::Null)];
    for (n, step) in steps.iter().enumerate() {
        let prior = session.screen.state_json();
        session.step(step).map_err(|e| format!("step {}: {e}", n + 1))?;
        trace.push(session.snapshot(&prior));
    }
    Ok(json!({"route":compiled.report["route"],"trace":trace}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn replay_device_outcomes_without_requesting_location() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-controls");
        let page = perk_compiler::tooling::inspect_native(&example, "/").unwrap();
        assert_eq!(page.report["functions"]["locate"]["steps"][0]["effect"], "location");
        let steps = json!({"steps":[
            {"event":"click","label":"Check accuracy","result":{"status":"denied"}},
            {"event":"click","label":"Check accuracy","result":{"status":"success","data":{"accuracy":12}}}
        ]});
        let trace = run(&page, &steps).unwrap();
        assert_eq!(trace["trace"][1]["changed"]["status"], "denied");
        assert_eq!(trace["trace"][2]["changed"]["metres"], 12);
    }

    #[test]
    fn inspect_and_replay_editors() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-controls");
        let page = perk_compiler::tooling::inspect_native(&example, "/editors").unwrap();
        assert_eq!(page.report["projection"], json!(["original.paragraph.original_text"]));
        let facts = page.report["facts"].as_array().unwrap();
        let sources: Vec<_> = facts.iter().filter(|f| f["kind"] == "source").collect();
        assert_eq!(sources.len(), 3);
        assert_ne!(sources[0]["status"], sources[1]["status"]);
        assert!(
            facts
                .iter()
                .any(|f| f["reason"] == "onclick" && f["file"] == "src/lib/Editor.native.perk" && f["line"].is_number())
        );
        assert!(sources[2]["perRow"] == true);
        let fixture = std::fs::read(example.join("tests/editors.json")).unwrap();
        let trace = run(&page, &serde_json::from_slice(&fixture).unwrap()).unwrap();
        let steps = trace["trace"].as_array().unwrap();
        assert!(steps.iter().any(|s| s["ignored"] == json!([3])));
        assert_eq!(steps[6]["changed"].as_object().unwrap().len(), 1);
        assert!(steps[6]["changed"].as_object().unwrap().keys().next().unwrap().contains("[B]"));
        let err = run(&page, &json!({"steps":[{"event":"input","label":"Draft B","value":"x"}]})).unwrap_err();
        assert!(err.contains("step 1") && err.contains("matched 2"), "{err}");
    }

    #[test]
    fn replay_staged_preview_upload() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-controls");
        let page = perk_compiler::tooling::inspect_native(&example, "/media").unwrap();
        assert_eq!(page.report["functions"]["store"]["steps"][0]["effect"], "upload");
        let fixture = std::fs::read(example.join("tests/media.json")).unwrap();
        let trace = run(&page, &serde_json::from_slice(&fixture).unwrap()).unwrap();
        assert_eq!(trace["trace"][2]["changed"]["stored"], "Stored");
    }

    #[test]
    fn nested_handler_projection_and_argument_only_dependency() {
        let root = std::env::temp_dir().join(format!("perk-cli-inspect-{}", std::process::id()));
        let routes = root.join("src/routes");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::write(
            routes.join("index.native.perk"),
            r#"
          <script>
            import { book, chapter } from "$sources";
            let draft = $state("");
          </script>
          <Screen>
            <TextField label="Editor" bind:value={draft} />
            <DataSource source={book} load="server" let:b>
              {#each b.parts as part (part.id)}
                <Button onclick={() => draft = part.author?.display_name}>Use author</Button>
              {/each}
              <DataSource source={chapter} load="client" args={{ id: b.featured_id }} let:c poll={c.live ? 8 : null}>
                <Text>{c.title}</Text>
              </DataSource>
            </DataSource>
          </Screen>"#,
        )
        .unwrap();
        let current = perk_compiler::tooling::inspect_native(&root, "/");
        let old = perk_compiler::tooling::native_baseline_016(&root, "/");
        std::fs::remove_dir_all(root).unwrap();
        let current = current.unwrap();
        assert_eq!(
            current.report["projection"],
            json!([
                "book.featured_id",
                "book.parts.author.display_name",
                "book.parts.id",
                "chapter.live",
                "chapter.title"
            ])
        );
        assert!(
            old.unwrap()["projection"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "book.parts.author")
        );
        let out = run(
            &current,
            &json!({"steps":[
                {"reply":1,"value":{"featured_id":"A","parts":[{"id":"p","author":{"display_name":"Ada"}}]}},
                {"event":"click","label":"Use author"},
                {"expect":{"values":["Ada"],"requests":2}},
                {"reply":2,"value":{"title":"Now","live":true}},
                {"advance":7},{"expect":{"requests":2}},
                {"advance":1},{"expect":{"requests":3}}
            ]}),
        )
        .unwrap();
        assert_eq!(out["trace"][1]["requests"][0]["args"], json!([["id", "A"]]));
    }

    #[test]
    fn late_dependency_and_per_instance_clock() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("native/vectors/screens.json");
        let cases: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let doc = &cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == "dependent poll")
            .unwrap()["document"];
        let compiled = NativeInspection {
            document: doc.clone(),
            report: json!({"route":"/"}),
            params: BTreeMap::new(),
        };
        let trace = run(
            &compiled,
            &json!({"steps":[
                {"reply":1,"value":{}}, {"expect":{"requests":1}},
                {"refresh":"book"}, {"reply":2,"value":{"id":"A"}},
                {"reply":3,"after":10,"value":{"title":"Late"}},
                {"refresh":"book"}, {"reply":4,"value":{"id":"B"}},
                {"reply":5,"value":{"title":"Current","live":true}},
                {"advance":10}, {"expect":{"requests":6,"pending":1}},
                {"reply":6,"value":{"title":"Quiet"}}, {"advance":7}, {"expect":{"pending":0}},
                {"advance":1}, {"reply":7,"value":{"closed":true,"title":"Closed"}},
                {"advance":29}, {"expect":{"pending":0}}, {"advance":1},
                {"reply":8,"value":{"closed":true,"title":"Closed"}},
                {"event":"click","label":"Mute"}, {"advance":100}, {"expect":{"requests":8}},
                {"event":"click","label":"Mute"}, {"expect":{"requests":9}},
                {"reply":9,"value":{"title":"Current"}}, {"foreground":false}, {"advance":100},
                {"expect":{"requests":9}}, {"foreground":true}, {"expect":{"requests":11}}
            ]}),
        )
        .unwrap();
        assert_eq!(trace["trace"][9]["ignored"], json!([3]));
        assert!(
            trace["trace"][9]["widgets"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w["label"] == "Current")
        );
    }
}
