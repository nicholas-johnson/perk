//! The vectors every phone runtime must reproduce.
//!
//! Each test compiles real `.native.perk` source with the Perk compiler,
//! runs the reference evaluator over the result, and compares the answers to
//! the files in `crates/perk-cli/native/vectors/`. The Swift and Kotlin
//! runtimes read the same files in their own tests.
//!
//! After a deliberate change to the evaluator or to a case here, write the
//! files again and read the diff:
//!
//! ```text
//! PERK_BLESS=1 cargo test -p perk-native-spec
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use perk_native_spec::route::{self, Route, Target};
use perk_native_spec::{DataEntry, Loaded, Scope, Screen, Val, assign, eval, from_json, from_tagged, to_tagged};
use serde_json::{Value, json};

fn vectors_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../perk-cli/native/vectors")
}

/// Compares `value` with the committed file, or writes it under `PERK_BLESS=1`.
fn check(name: &str, value: &Value) {
    let path = vectors_dir().join(name);
    let text = serde_json::to_string_pretty(value).unwrap() + "\n";
    if std::env::var_os("PERK_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(committed == text, "{} is out of date. Run `PERK_BLESS=1 cargo test -p perk-native-spec`, read the diff, and make the Swift and Kotlin runtimes agree.", path.display());
}

/// Compiles screen files and returns `screens.json`.
fn compile(label: &str, files: &[(String, String)]) -> Value {
    compile_with_config(label, files, "")
}

fn compile_with_config(label: &str, files: &[(String, String)], config: &str) -> Value {
    let dir = std::env::temp_dir().join(format!("perk-native-spec-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, src) in files {
        let path = dir.join("routes").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, src).unwrap();
    }
    if !config.is_empty() {
        std::fs::write(dir.join("perk.toml"), config).unwrap();
    }
    let cfg = perk_compiler::Config {
        routes_dir: dir.join("routes"),
        out_dir: dir.join("out"),
        crate_dir: dir.clone(),
        state_type: "crate::AppState".into(),
        sources_module: "crate::sources".into(),
        dev: false,
        tailwind: None,
        css_scope: true,
        static_output: false,
        render_markdown: None,
    };
    perk_compiler::compile_quiet(&cfg).unwrap_or_else(|e| panic!("{e}"));
    let text = std::fs::read_to_string(dir.join("out").join(perk_compiler::NATIVE_SCREENS)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    serde_json::from_str(&text).unwrap()
}

fn document<'a>(screens: &'a Value, path: &str) -> &'a Value {
    screens["screens"].as_array().unwrap().iter().find(|s| s["path"] == path).map(|s| &s["document"]).unwrap_or_else(|| panic!("no screen at {path}"))
}

fn state_of(tagged: &Value) -> BTreeMap<String, Val> {
    tagged.as_object().unwrap().iter().map(|(k, v)| (k.clone(), from_tagged(v))).collect()
}

const NAMES: &[&str] = &["a", "b", "c", "n", "s", "flag", "name", "count", "items", "obj"];

fn script() -> String {
    let lets: String = NAMES.iter().map(|n| {
        let seed = if *n == "items" { "[]" } else { "null" };
        format!("  let {n} = $state({seed});\n")
    }).collect();
    format!("<script>\n{lets}</script>\n")
}

/// `(expression, scope)`. The scope is written in the tagged form, so a case
/// can hold `undefined` and `NaN`.
fn expression_cases() -> Vec<(&'static str, Value)> {
    let undefined = json!({ "$undefined": true });
    let nan = json!({ "$num": "NaN" });
    let inf = json!({ "$num": "Infinity" });
    let ninf = json!({ "$num": "-Infinity" });
    let mut cases: Vec<(&'static str, Value)> = vec![
        // Literals.
        ("\"text\"", json!({})),
        ("'single'", json!({})),
        ("1", json!({})),
        ("1.5", json!({})),
        ("true", json!({})),
        ("false", json!({})),
        ("null", json!({})),
        ("undefined", json!({})),
        ("c.missing", json!({})),
        ("c", json!({})),
    ];
    for (expr, state) in [
        ("Math.max(1, Math.min(n, obj.stock))", json!({"n": 12, "obj": {"stock": 7}})),
        ("Math.max(1, Math.min(n, obj.stock))", json!({"n": -2, "obj": {"stock": 7}})),
        ("Math.abs(n)", json!({"n": -3.25})),
        ("Math.floor(n)", json!({"n": -1.25})),
        ("Math.ceil(n)", json!({"n": 1.25})),
        ("Math.trunc('-3.75')", json!({})),
        ("Math.round(Math.abs(n))", json!({"n": -2.5})),
        ("Math.round(n)", json!({"n": -2.5})),
        ("Math.round(n)", json!({"n": 0.49999999999999994})),
        ("Math.round(n)", json!({"n": ninf})),
        ("Math.trunc(n)", json!({"n": nan})),
        ("1 / Math.round(n)", json!({"n": -0.5})),
        ("1 / Math.ceil(n)", json!({"n": -0.25})),
        ("1 / Math.trunc(n)", json!({"n": -0.25})),
        ("Math.min('5', true)", json!({})),
        ("Math.max(null, -9)", json!({})),
        ("Math.min(n, 5)", json!({"n": nan})),
        ("Math.max(1, n)", json!({"n": undefined})),
        ("1 / Math.min(0, -0)", json!({})),
        ("1 / Math.max(-0, 0)", json!({})),
        ("items.includes(s)", json!({"items": ["post", "pickup"], "s": "post"})),
        ("items.includes(n)", json!({"items": ["1", null], "n": 1})),
        ("items.includes(n)", json!({"items": [nan], "n": nan})),
        ("items.includes(s)", json!({"items": ["é"], "s": "e\u{301}"})),
    ] {
        cases.push((expr, state));
    }
    // Shared arithmetic, nullish and conditional expressions.
    for expr in ["1 + 2 * 3", "(1 + 2) * 3", "5 - 8", "-5 % 2", "1 / 0", "0 / 0", "7 % 0", "'sum=' + (2 + 3)", "'8' - true", "null + 'x'", "a ? 0 : b ? 1 : 2", "a?.name ?? 'n/a'"] {
        cases.push((expr, json!({ "a": null, "b": true })));
    }
    for a in [json!(null), undefined.clone(), json!(0), json!(""), json!(false), json!("Ada")] {
        cases.push(("a?.length ?? 7", json!({ "a": a })));
        cases.push(("a ?? 'fallback'", json!({ "a": a })));
        cases.push(("a ? 'yes' : 'no'", json!({ "a": a })));
    }
    cases.push(("obj?.inner?.n ?? 7", json!({ "obj": { "inner": { "n": 0 } } })));
    // How a number reads as text.
    for n in [
        json!(0),
        json!(-0.0),
        json!(7),
        json!(-7),
        json!(0.1),
        json!(0.30000000000000004),
        json!(4.35),
        json!(100),
        json!(123456789),
        json!(0.000001),
        json!(0.0000001),
        json!(1.5e-7),
        json!(1e21),
        json!(1e20),
        json!(123456789012345680000.0),
        json!(1.2345e25),
        json!(1e300),
        json!(5e-324),
        json!(1.7976931348623157e308),
        json!(9007199254740992.0),
        json!(9007199254740993.0),
        json!(0.3333333333333333),
        json!(-1e-7),
        json!(2.5e-5),
        json!(123.456),
        nan.clone(),
        inf.clone(),
        ninf.clone(),
    ] {
        cases.push(("n", json!({ "n": n })));
    }
    // Truthiness.
    for a in [json!(""), json!("0"), json!(" "), json!(0), json!(-0.0), json!(1), nan.clone(), json!(null), undefined.clone(), json!([]), json!({}), json!(false), json!(true), inf.clone()] {
        cases.push(("!a", json!({ "a": a })));
    }
    for (a, b) in [(json!(1), json!("")), (json!("x"), json!([])), (json!(0), json!(null)), (json!(null), json!("y"))] {
        cases.push(("a && b", json!({ "a": a, "b": b })));
        cases.push(("a || b", json!({ "a": a, "b": b })));
    }
    cases.push(("!(a === b) || c", json!({ "a": 1, "b": 1, "c": 0 })));
    cases.push(("!a && !b", json!({ "a": "", "b": 0 })));
    cases.push(("(a || b) && c", json!({ "a": 0, "b": "x", "c": [] })));
    // Strict equality never converts.
    for (a, b) in [
        (json!(1), json!(1)),
        (json!(1), json!("1")),
        (json!("a"), json!("a")),
        (json!("a"), json!("A")),
        (json!(null), json!(null)),
        (json!(null), undefined.clone()),
        (undefined.clone(), undefined.clone()),
        (nan.clone(), nan.clone()),
        (json!(0), json!(-0.0)),
        (json!(true), json!(1)),
        (json!(true), json!(true)),
        (json!([]), json!([])),
        (json!({}), json!({})),
        (json!(""), json!(0)),
        (json!(""), json!(null)),
        (inf.clone(), inf.clone()),
        (json!("é"), json!("e\u{301}")),
    ] {
        cases.push(("a === b", json!({ "a": a, "b": b })));
        cases.push(("a !== b", json!({ "a": a, "b": b })));
    }
    // Two strings compare by UTF-16 code unit. Anything else compares as numbers.
    for (a, b) in [
        (json!(2), json!(10)),
        (json!("2"), json!("10")),
        (json!("10"), json!(9)),
        (json!("a"), json!("b")),
        (json!("Z"), json!("a")),
        (json!("abc"), json!("abd")),
        (json!("ab"), json!("abc")),
        (json!(""), json!("a")),
        (json!("a"), json!("a")),
        (json!("😀"), json!("～")),
        (json!("é"), json!("z")),
        (json!(null), json!(1)),
        (undefined.clone(), json!(1)),
        (json!(true), json!(0)),
        (json!(false), json!(true)),
        (json!(" 12 "), json!(13)),
        (json!("\u{a0}12"), json!(13)),
        (json!("\u{feff}12"), json!(13)),
        (json!("1e3"), json!(999)),
        (json!("1E3"), json!(999)),
        (json!("0x10"), json!(17)),
        (json!("abc"), json!(1)),
        (json!("Infinity"), json!(1e308)),
        (json!("+Infinity"), json!(1e308)),
        (json!("-Infinity"), json!(0)),
        (json!("infinity"), json!(0)),
        (json!("inf"), json!(0)),
        (json!("NaN"), json!(0)),
        (json!("nan"), json!(0)),
        (json!(""), json!(1)),
        (json!("1_000"), json!(2000)),
        (json!(".5"), json!(1)),
        (json!("5."), json!(6)),
        (json!("+5"), json!(6)),
        (json!("-5"), json!(-4)),
        (json!("--5"), json!(0)),
        (json!("1e"), json!(5)),
        (json!("e5"), json!(5)),
        (json!("1e+2"), json!(101)),
        (json!("1.5.2"), json!(2)),
        (json!("."), json!(1)),
        (json!("1 2"), json!(13)),
        (json!("٣"), json!(4)),
        (json!("1e400"), json!(1e308)),
        (json!("0.1"), json!(0.1)),
        (json!([]), json!(1)),
        (json!([5]), json!(6)),
        (json!({}), json!(1)),
        (nan.clone(), json!(1)),
        (json!(1), nan.clone()),
        (inf.clone(), ninf.clone()),
        (json!(1), json!(1)),
    ] {
        for op in ["a < b", "a <= b", "a > b", "a >= b"] {
            cases.push((op, json!({ "a": a, "b": b })));
        }
    }
    // Fields and `.length`.
    let obj = json!({ "name": "Ada", "tags": ["x", "y", "z"], "inner": { "deep": { "n": 4 } }, "none": null });
    for expr in ["obj.name", "obj.tags", "obj.tags.length", "obj.inner.deep.n", "obj.inner.missing", "obj.inner.missing.more", "obj.none", "obj.none.x", "obj.length", "obj.name.length", "obj.name.first", "obj.tags.first", "obj.inner", "obj.inner.deep.n.length"] {
        cases.push((expr, json!({ "obj": obj })));
    }
    for s in [json!(""), json!("héllo"), json!("😀"), json!("e\u{301}"), json!(12345), json!(null), undefined.clone(), json!(true), json!([1, [2, 3]]), json!({ "a": 1, "b": 2 })] {
        cases.push(("s.length", json!({ "s": s })));
    }
    // How a value reads as text.
    for s in [json!([1, null, "a", [2, 3], true]), json!([]), json!([[]]), json!({ "a": 1 }), json!(true), json!(false), json!(null), undefined.clone(), json!("  kept  "), json!([nan.clone(), undefined.clone(), 1.5])] {
        cases.push(("s", json!({ "s": s })));
    }
    cases
}

#[test]
fn expressions() {
    let cases = expression_cases();
    let body: String = cases.iter().map(|(expr, _)| format!("<Text>{{{expr}}}</Text>\n")).collect();
    let screens = compile("expr", &[("index.native.perk".into(), format!("{}<Screen>\n{body}</Screen>\n", script()))]);
    let texts = document(&screens, "/")["tree"][0]["children"].as_array().unwrap().clone();
    assert_eq!(texts.len(), cases.len());
    let params = BTreeMap::new();
    let mut out = Vec::new();
    for ((source, scope), node) in cases.iter().zip(&texts) {
        let expr = &node["children"][0]["expr"];
        let state = state_of(scope);
        let value = eval(expr, &Scope { state: &state, params: &params, bindings: Vec::new() });
        out.push(json!({
            "source": source,
            "expr": expr,
            "scope": scope,
            "value": to_tagged(&value),
            "text": value.to_text(),
            "truthy": value.truthy(),
        }));
    }
    check("expressions.json", &json!({ "v": 1, "cases": out }));
}

/// `(handler, state, the value the event passes)`.
fn handler_cases() -> Vec<(&'static str, Value, Option<&'static str>)> {
    let undefined = json!({ "$undefined": true });
    let nan = json!({ "$num": "NaN" });
    let mut cases = Vec::new();
    for count in [json!(0), json!(1.5), json!("a"), json!("5"), json!(null), undefined.clone(), json!(true), json!([1, 2]), json!({}), nan.clone(), json!(0.1)] {
        for handler in ["() => count += 1", "() => count -= 1", "() => count *= 2", "() => count /= 2", "() => count /= 0", "() => count++", "() => count--", "count++", "() => count += \"!\"", "() => count += 0.2"] {
            cases.push((handler, json!({ "count": count }), None));
        }
    }
    for (a, b) in [(json!(1), json!("1")), (json!("1"), json!(1)), (json!(1), json!(true)), (json!(1), json!(null)), (json!(1), undefined.clone()), (json!("x"), json!(null)), (json!("x"), undefined.clone()), (json!(null), json!(null)), (json!([1, null]), json!([undefined.clone(), 2])), (json!(2), json!("3")), (json!(1e21), json!(1)), (json!("a"), json!({}))] {
        for handler in ["() => a += b", "() => a -= b", "() => a *= b", "() => a = b", "() => a = a === b", "() => flag = a < b"] {
            cases.push((handler, json!({ "a": a, "b": b, "flag": false }), None));
        }
    }
    let obj = json!({ "id": "x", "tags": ["one", "two"] });
    for handler in ["() => name = \"Ada\"", "() => flag = !flag", "() => a = obj", "() => a = obj.tags", "() => n = obj.tags.length", "() => a = obj.missing", "() => s = obj.id", "() => a = null", "() => flag = name === \"\" || n > 2"] {
        cases.push((handler, json!({ "name": "", "flag": false, "obj": obj, "n": 3, "a": 1, "s": "" }), None));
    }
    for value in ["", "héllo", "  spaced  ", "12", "😀"] {
        for handler in ["(text) => name = text", "(text) => name += text", "(text) => n = text.length", "(text) => flag = text.length > 3", "(text) => n += text", "(text) => n -= text", "(value) => flag = value === name", "() => name = \"fixed\""] {
            cases.push((handler, json!({ "name": "héllo", "n": 1, "flag": false }), Some(value)));
        }
    }
    cases
}

#[test]
fn handlers() {
    let cases = handler_cases();
    let body: String = cases.iter().map(|(handler, _, value)| if value.is_some() { format!("<TextField oninput={{{handler}}} />\n") } else { format!("<Button onclick={{{handler}}}>x</Button>\n") }).collect();
    let screens = compile("handlers", &[("index.native.perk".into(), format!("{}<Screen>\n{body}</Screen>\n", script()))]);
    let widgets = document(&screens, "/")["tree"][0]["children"].as_array().unwrap().clone();
    assert_eq!(widgets.len(), cases.len());
    let params = BTreeMap::new();
    let mut out = Vec::new();
    for ((source, state_json, value), widget) in cases.iter().zip(&widgets) {
        let handler = widget["on"].as_object().unwrap().values().next().unwrap();
        let state = state_of(state_json);
        let (set, after) = assign(handler, &Scope { state: &state, params: &params, bindings: Vec::new() }, *value).unwrap();
        let mut case = json!({ "source": source, "handler": handler, "state": state_json, "set": set, "after": to_tagged(&after) });
        if let Some(v) = value {
            case["value"] = json!(v);
        }
        out.push(case);
    }
    check("handlers.json", &json!({ "v": 1, "cases": out }));
}

/// One thing that happens to a screen.
enum Step {
    /// The data the screen now holds. Each entry is one source's answer.
    Data(Vec<DataEntry>),
    /// An event on the widget at this index path of the resolved tree.
    Event(&'static [usize], &'static str, Option<&'static str>),
}

fn loaded(source: &str, args: &[(&str, Option<&str>)], value: Value) -> DataEntry {
    DataEntry { source: source.into(), args: args.iter().map(|(k, v)| (k.to_string(), v.map(str::to_owned))).collect(), loaded: Loaded::Value(from_json(&value)) }
}

fn failed(source: &str, args: &[(&str, Option<&str>)], message: &str) -> DataEntry {
    DataEntry { source: source.into(), args: args.iter().map(|(k, v)| (k.to_string(), v.map(str::to_owned))).collect(), loaded: Loaded::Failed(message.into()) }
}

fn data_json(data: &[DataEntry]) -> Value {
    Value::Array(
        data.iter()
            .map(|d| {
                let args: Vec<Value> = d.args.iter().map(|(k, v)| json!([k, v])).collect();
                match &d.loaded {
                    Loaded::Value(v) => json!({ "source": d.source, "args": args, "value": to_tagged(v) }),
                    Loaded::Failed(m) => json!({ "source": d.source, "args": args, "error": m }),
                }
            })
            .collect(),
    )
}

fn widget_id(tree: &[Value], path: &[usize]) -> String {
    let mut node = &tree[path[0]];
    for i in &path[1..] {
        node = &node["children"][*i];
    }
    node["id"].as_str().unwrap_or_else(|| panic!("no widget at {path:?}: {node}")).to_owned()
}

fn run(name: &str, document: &Value, params: &[(&str, &str)], steps: Vec<Step>) -> Value {
    let params: BTreeMap<String, String> = params.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut screen = Screen::open(document, &params).unwrap();
    let mut data: Vec<DataEntry> = Vec::new();
    let mut resolved = screen.resolve(&data);
    let mut out = vec![json!({ "do": "open", "state": screen.state_json(), "resolved": resolved.to_json() })];
    for step in steps {
        let mut record = match step {
            Step::Data(next) => {
                data = next;
                json!({ "do": "data", "data": data_json(&data) })
            }
            Step::Event(path, event, value) => {
                let id = widget_id(&resolved.tree, path);
                assert!(screen.dispatch(&resolved, &id, event, value), "{name}: no `{event}` handler on {id}");
                let mut record = json!({ "do": "event", "id": id, "event": event });
                if let Some(v) = value {
                    record["value"] = json!(v);
                }
                record
            }
        };
        resolved = screen.resolve(&data);
        record["state"] = screen.state_json();
        record["resolved"] = resolved.to_json();
        out.push(record);
    }
    json!({ "name": name, "document": document, "params": params, "steps": out })
}

#[test]
fn audio_time_updates_drive_numeric_seek_targets() {
    let source = r#"<script>
        let elapsed = $state(0);
        let target = $state(0);
    </script>
    <Screen>
        <Audio label="Talk" src="https://example.org/talk.m4a" seek={target}
            ontimeupdate={(n) => elapsed = n} onended={() => elapsed = 0} />
        <Button onclick={() => target = elapsed + 15}>Skip ahead</Button>
    </Screen>"#;
    let compiled = compile("audio-seek", &[("index.native.perk".into(), source.into())]);
    let mut screen = Screen::open(document(&compiled, "/"), &BTreeMap::new()).unwrap();
    let initial = screen.resolve(&[]);
    assert!(!screen.dispatch(&initial, "0.0", "timeupdate", Some("NaN")));
    assert!(screen.dispatch(&initial, "0.0", "timeupdate", Some("2.75")));
    let playing = screen.resolve(&[]);
    assert_eq!(playing.tree[0]["children"][0]["attrs"]["seek"], "0");
    assert!(screen.dispatch(&playing, "0.1", "click", None));
    let skipped = screen.resolve(&[]);
    assert_eq!(skipped.tree[0]["children"][0]["attrs"]["seek"], "17.75");
    assert!(screen.dispatch(&skipped, "0.0", "ended", None));
    assert!(matches!(screen.state["elapsed"], Val::Num(0.0)));
}

#[test]
fn responsive_screen() {
    let source = r#"<script>let shown = $state(false);</script>
    <Screen title={viewport.compact ? "narrow" : viewport.medium ? "middle" : "wide"}>
      <SplitView bind:open={shown}>
        <Sidebar><Button onclick={() => shown = true}>Open</Button></Sidebar>
        <Detail>
          {#if viewport.expanded}<Text>Wide</Text>{/if}
          <Grid minColumnWidth={180} />
        </Detail>
      </SplitView>
    </Screen>
    <style>
      Screen { gap: 8; max-width: 1200; }
      @medium { Screen { gap: 16; } }
      @expanded { Screen { gap: 24; } }
    </style>"#;
    let files = [("index.native.perk".into(), source.into())];
    let compiled = compile("responsive", &files);
    check_responsive(document(&compiled, "/"), 600, 840, "responsive.json");
    let custom = compile_with_config("responsive-custom", &files, "[native.breakpoints]\nmedium = 640\nexpanded = 1024");
    check_responsive(document(&custom, "/"), 640, 1024, "responsive-custom.json");
}

fn check_responsive(doc: &Value, medium: u32, expanded: u32, file: &str) {
    let mut screen = Screen::open(doc, &BTreeMap::new()).unwrap();
    let initial = screen.resolve_at(&[], 390);
    assert!(screen.dispatch(&initial, "0.0.0.0", "click", None));
    for (width, gap, count) in [(medium - 1, 8, 1), (medium, 16, 1), (expanded - 1, 16, 1), (expanded, 24, 2), (390, 8, 1)] {
        let resolved = screen.resolve_at(&[], width);
        let root = &resolved.tree[0];
        assert_eq!(root["style"]["gap"], gap);
        assert_eq!(root["attrs"]["title"], match gap { 8 => "narrow", 16 => "middle", _ => "wide" });
        let split = &root["children"][0];
        assert_eq!(split["attrs"]["open"], true);
        assert_eq!(split["children"][1]["children"].as_array().unwrap().len(), count);
    }
    check(file, doc);
}

#[test]
fn screens() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("screens");
    let files: Vec<(String, String)> = ["requests", "structured", "controls", "extension", "upload", "preferences", "webview", "counter", "todos", "search", "text", "picker", "blog/[slug]"]
        .iter()
        .map(|name| {
            let rel = format!("{name}.native.perk");
            let src = std::fs::read_to_string(dir.join(&rel)).unwrap();
            (rel, src)
        })
        .collect();
    let compiled = compile("screens", &files);

    let two_tasks = json!({
        "show": "all", "showAll": true, "showOpen": false, "showDone": false, "emptyLabel": "Nothing to do.", "leftLabel": "1 task left", "hasDone": true,
        "items": [
            { "id": "t1", "text": "Buy milk", "done": false, "textClass": "open", "toggleLabel": "Finish Buy milk", "note": null },
            { "id": "t2", "text": "Write & ship", "done": true, "textClass": "done", "toggleLabel": "Reopen Write & ship", "note": "kept" },
        ],
    });
    let reordered = json!({
        "show": "done", "showAll": false, "showOpen": false, "showDone": true, "emptyLabel": "Nothing finished yet.", "leftLabel": "0 tasks left", "hasDone": true,
        "items": [
            { "id": "t2", "text": "Write & ship", "done": true, "textClass": "done", "toggleLabel": "Reopen Write & ship", "note": "kept" },
        ],
    });
    let no_tasks = json!({ "show": "all", "showAll": true, "showOpen": false, "showDone": false, "emptyLabel": "Nothing to do.", "leftLabel": "0 tasks left", "hasDone": false, "items": [] });
    let hits = json!({ "total": 12, "hits": [{ "slug": "first", "title": "First" }, { "slug": "a b", "title": "Second" }] });
    let rust_hits = json!({ "total": 1, "hits": [{ "slug": "rust", "title": "Rust" }] });
    let q_empty: &[(&str, Option<&str>)] = &[("q", Some("")), ("page", None), ("kind", Some("post"))];
    let q_rust: &[(&str, Option<&str>)] = &[("q", Some("rust")), ("page", None), ("kind", Some("post"))];
    let q_rust_2: &[(&str, Option<&str>)] = &[("q", Some("rust")), ("page", Some("2")), ("kind", Some("post"))];
    let picks = json!({ "items": [{ "id": "a", "text": "Ada" }, { "id": "b", "text": "Bea 😀" }] });

    let editors = editor_screens();
    let double = document(&editors, "/editors");
    let requests = Screen::open(double,&BTreeMap::new()).unwrap().resolve(&[]).sources;
    let loaded_b = loaded(requests[1]["instance"].as_str().unwrap(), &[("id",Some("B"))],
        json!({"paragraph":{"original_text":"Initial B"}}));
    let nested = compile("dependent-poll", &[("index.native.perk".into(),r#"
        <script>import { book, chapter } from "$sources"; let muted = $state(false);</script>
        <Screen>
          <Button onclick={() => muted = !muted}>Mute</Button>
          <DataSource source={book} load="server" let:b>
            {#if b.id}
              <DataSource source={chapter} load="client" args={{ id: b.id }} let:c
                poll={muted || !c.title ? null : c.closed ? 30 : c.live ? 3 : 8}>
                <Text>{c.title}</Text>
              </DataSource>
            {/if}
          </DataSource>
        </Screen>"#.into())]);
    let cases = vec![
        run("editors",double,&[],vec![
            Step::Event(&[0,0,0,1],"input",Some("A draft")),
            Step::Data(vec![loaded_b]),
            Step::Event(&[0,0,1,2],"click",None),
            Step::Event(&[0,0,6,1],"input",Some("B draft")),
            Step::Event(&[0,0,2],"click",None),
            Step::Event(&[0,0,3],"click",None),
            Step::Event(&[0,0,4],"click",None),
        ]),
        run("dependent poll",document(&nested,"/"),&[],vec![
            Step::Data(vec![loaded("book",&[],json!({"id":"1"}))]),
            Step::Data(vec![loaded("book",&[],json!({"id":"1"})),loaded("chapter",&[("id",Some("1"))],json!({"live":true,"title":"Intro"}))]),
            Step::Event(&[0,0],"click",None),
            Step::Event(&[0,0],"click",None),
            Step::Data(vec![loaded("book",&[],json!({"id":"2"}))]),
        ]),
        run("controls", document(&compiled, "/controls"), &[], vec![
            Step::Event(&[0, 0], "input", Some("true")),
            Step::Event(&[0, 1], "input", Some("3")),
            Step::Event(&[0, 2], "input", Some("Express, tracked")),
            Step::Event(&[0, 3], "input", Some("false")),
        ]),
        run("requests", document(&compiled, "/requests"), &[], vec![]),
        run("structured", document(&compiled, "/structured"), &[], vec![
            Step::Event(&[0, 0], "pick", Some(r#"{"id":"a","enabled":true}"#)),
            Step::Event(&[0, 0], "replace", Some("[]")),
        ]),
        run("extension", document(&compiled, "/extension"), &[], vec![
            Step::Event(&[0, 0, 0], "change", Some("0.5")),
            Step::Event(&[0, 0, 0], "toggle", Some("true")),
            Step::Event(&[0, 0, 0], "toggle", Some("false")),
            Step::Event(&[0, 0, 0], "status", Some("Location permission denied")),
        ]),
        run("upload", document(&compiled, "/upload"), &[], vec![
            Step::Event(&[0, 0], "input", Some("line one\nline two 📷")),
            Step::Event(&[0, 1], "status", Some("cancelled")),
            Step::Event(&[0, 1], "status", Some("tooLarge")),
            Step::Event(&[0, 1], "status", Some("failed")),
            Step::Event(&[0, 1], "status", Some("uploaded")),
        ]),
        run("preferences", document(&compiled, "/preferences"), &[], vec![
            Step::Event(&[0, 0], "input", Some("light")),
            Step::Event(&[0, 1], "input", Some("restored")),
            Step::Event(&[0, 2], "input", Some("edited")),
            Step::Event(&[0, 1], "status", Some("failed")),
            Step::Event(&[0, 3], "click", None),
        ]),
        run("webview", document(&compiled, "/webview"), &[], vec![
            Step::Event(&[0, 0], "status", Some("ready")),
            Step::Event(&[0, 0], "position", Some("12")),
            Step::Event(&[0, 1], "click", None),
        ]),
        run(
            "counter",
            document(&compiled, "/counter"),
            &[],
            vec![
                Step::Event(&[0, 0, 2, 2], "click", None),
                Step::Event(&[0, 0, 2, 2], "click", None),
                Step::Event(&[0, 0, 2, 0], "click", None),
                Step::Event(&[0, 0, 1], "input", Some("Ada")),
                Step::Event(&[0, 0, 1], "input", Some("")),
                Step::Event(&[0, 0, 2, 2], "click", None),
                Step::Event(&[0, 0, 3], "click", None),
            ],
        ),
        run(
            "todos",
            document(&compiled, "/todos"),
            &[],
            vec![
                Step::Data(vec![loaded("list", &[], two_tasks.clone())]),
                Step::Event(&[0, 0, 0], "input", Some("Walk the dog")),
                Step::Data(vec![loaded("list", &[], reordered)]),
                Step::Data(vec![loaded("list", &[], no_tasks)]),
                Step::Data(vec![failed("list", &[], "The server could not be reached.")]),
                Step::Data(vec![]),
            ],
        ),
        run(
            "search",
            document(&compiled, "/search"),
            &[],
            vec![
                Step::Event(&[0, 1], "click", None),
                Step::Data(vec![loaded("results", q_empty, json!({ "total": 0, "hits": [] }))]),
                Step::Data(vec![loaded("results", q_empty, hits.clone())]),
                Step::Event(&[0, 0], "input", Some("rust")),
                Step::Data(vec![loaded("results", q_empty, hits.clone()), loaded("results", q_rust, rust_hits.clone())]),
                Step::Event(&[0, 2], "click", None),
                Step::Data(vec![loaded("results", q_rust, rust_hits), failed("results", q_rust_2, "No more pages.")]),
                Step::Event(&[0, 1], "click", None),
            ],
        ),
        run(
            "text",
            document(&compiled, "/text"),
            &[],
            vec![
                Step::Event(&[0, 12], "click", None),
                Step::Event(&[0, 13], "click", None),
                Step::Event(&[0, 14], "click", None),
                Step::Event(&[0, 15], "click", None),
            ],
        ),
        run(
            "picker",
            document(&compiled, "/picker"),
            &[],
            vec![Step::Data(vec![loaded("list", &[], picks)]), Step::Event(&[0, 1], "click", None), Step::Event(&[0, 3], "click", None), Step::Event(&[0, 0], "click", None)],
        ),
        run(
            "blog post",
            document(&compiled, "/blog/{slug}"),
            &[("slug", "first")],
            vec![Step::Data(vec![loaded("post", &[("slug", Some("first")), ("full", Some("true"))], json!({ "title": "The first post", "next": "second one" }))])],
        ),
    ];
    check("screens.json", &json!({ "v": 1, "cases": cases }));
}

fn target_json(routes: &[Route], target: &Target) -> Value {
    match target {
        Target::Screen { route, path, params, query } => json!({
            "kind": "screen",
            "route": routes[*route].path,
            "path": path,
            "params": params.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            "query": query.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        }),
        Target::Web { url } => json!({ "kind": "web", "url": url }),
        Target::External { url } => json!({ "kind": "external", "url": url }),
        Target::None => json!({ "kind": "none" }),
    }
}

#[test]
fn routes() {
    let route = |path: &str, params: &[&str], optional: &[&str]| Route { path: path.into(), params: params.iter().map(|s| s.to_string()).collect(), optional: optional.iter().map(|s| s.to_string()).collect() };
    let routes = vec![
        route("/", &[], &[]),
        route("/todos", &[], &[]),
        route("/blog/{slug}", &["slug"], &[]),
        route("/blog/new", &[], &[]),
        route("/blog/{slug}/comments/{id}", &["slug", "id"], &[]),
        route("/docs/{*path}", &["path"], &[]),
        route("/docs/intro", &[], &[]),
        route("/{lang}/about", &["lang"], &["lang"]),
        route("/shop/{category}/{item}", &["category", "item"], &["category", "item"]),
        route("/{*rest}", &["rest"], &[]),
        route("/login", &[], &[]),
        route("/users/{name}", &["name"], &[]),
        route("/users/{id=int}", &["id"], &[]),
        route("/users/{id=uuid}", &["id"], &[]),
        route("/users/{code=alpha}", &["code"], &[]),
        route("/users/new", &[], &[]),
        route("/reports/{year=int}", &["year"], &["year"]),
        route("/orders/{id=int}", &["id"], &["id"]),
        route("/orders/{slug}", &["slug"], &[]),
    ];
    // Without the catch-all, a path with no screen is a web page.
    let no_rest: Vec<Route> = routes.iter().filter(|r| r.path != "/{*rest}").cloned().collect();

    let hrefs = [
        ("/", "/"),
        ("/", "/users/%30%31/?tab=a"),
        ("/", "/users/new"),
        ("/", "/users/Ada"),
        ("/", "/users/a%2Fb"),
        ("/", "/users/caf%C3%A9"),
        ("/", "/users/１２"),
        ("/", "/users//23"),
        ("/", "/users/123e4567-e89b-12D3-a456-426614174000"),
        ("/", "/users/123e4567-e89b-12D3-a456-42661417400G"),
        ("/", "/reports"),
        ("/", "/reports/2026"),
        ("/", "/reports/-1"),
        ("/", "/orders/123"),
        ("/", "/todos"),
        ("/", "/todos/"),
        ("/", "/todos?show=open"),
        ("/", "/todos?show=open&__client=web&x=a+b&y=%C3%A9&z"),
        ("/", "/todos#list"),
        ("/", "/todos/?show=done#list"),
        ("/todos", "?show=done"),
        ("/todos", "?"),
        ("/blog/first", "?page=2&page=3"),
        ("/", "/blog/first"),
        ("/", "/blog/new"),
        ("/", "/blog/a%20b"),
        ("/", "/blog/a%2Fb"),
        ("/", "/blog/caf%C3%A9"),
        ("/", "/blog/100%"),
        ("/", "/blog/first/comments/7"),
        ("/", "/blog/first/comments"),
        ("/", "/blog"),
        ("/", "/docs/intro"),
        ("/", "/docs/a/b/c"),
        ("/", "/docs"),
        ("/", "/about"),
        ("/", "/fr/about"),
        ("/", "/shop"),
        ("/", "/shop/books"),
        ("/", "/shop/books/dune"),
        ("/", "/shop/books/dune/extra"),
        ("/", "/pricing"),
        ("/", "/pricing?plan=pro#faq"),
        ("/", "/login"),
        ("/", "//cdn.example.com/a.png"),
        ("/", "https://example.com/a?b=c#d"),
        ("/", "http://example.com"),
        ("/", "mailto:someone@example.com"),
        ("/", "tel:+15551234567"),
        ("/", "#top"),
        ("/", ""),
        ("/", "   "),
        ("/", "  /todos  "),
        ("/", "next"),
        ("/", "./next"),
        ("/", "../up"),
    ];
    let mut targets = Vec::new();
    for (current, href) in hrefs {
        targets.push(json!({ "current": current, "href": href, "target": target_json(&no_rest, &route::target(&no_rest, current, href)), "with_rest": target_json(&routes, &route::target(&routes, current, href)) }));
    }

    let queries: Vec<Value> = ["", "?", "a=1", "a=1&b=2", "a=1&a=2", "a", "a=", "=b", "a=b=c", "a=two+words", "a=%C3%A9&b=%E2%9C%93", "a=100%", "a=%zz", "a=%2", "&&a=1&&", "a%20b=c%26d", "a=%FF", "q=%F0%9F%98%80", "a=%E2%82", "a=%E2%82%41", "a=%F0%9F%98", "a=%C0%80", "a=%ED%A0%80", "a=%F4%90%80%80", "a=x%80y%BFz"]
        .iter()
        .map(|raw| json!({ "raw": raw, "pairs": route::parse_query(raw).iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>() }))
        .collect();

    let pair_sets: Vec<Vec<(&str, &str)>> = vec![
        vec![],
        vec![("a", "1")],
        vec![("a", "1"), ("b", "two words")],
        vec![("text", "Buy milk & eggs")],
        vec![("q", "é ✓ 😀")],
        vec![("safe", "AZaz09*-._"), ("unsafe", "~!'()+=/?#[]@$,;:%\"<>\\^`{|}")],
        vec![("empty", ""), ("", "noname")],
        vec![("line", "a\nb\tc\r\n")],
    ];
    let encoded: Vec<Value> = pair_sets
        .iter()
        .map(|pairs| {
            let owned: Vec<(String, String)> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            json!({ "pairs": pairs.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(), "text": route::form_encode(&owned) })
        })
        .collect();

    type Args = Vec<(&'static str, Option<&'static str>)>;
    let url_cases: Vec<(&str, Vec<(&str, &str)>, Option<(&str, Args)>)> = vec![
        ("/", vec![], None),
        ("/todos", vec![], None),
        ("/todos/", vec![("show", "open")], None),
        ("/todos", vec![("show", "open"), ("__client", "web"), ("__only", "x")], None),
        ("/blog/a%20b", vec![("from", "home page")], None),
        ("/search", vec![], Some(("results", vec![("q", Some("")), ("page", None), ("kind", Some("post"))]))),
        ("/search", vec![("q", "old"), ("page", "9"), ("keep", "1")], Some(("results", vec![("q", Some("rust & go")), ("page", None), ("kind", Some("post"))]))),
        ("/", vec![("a", "1")], Some(("feed", vec![]))),
    ];
    let data_urls: Vec<Value> = url_cases
        .iter()
        .map(|(path, query, source)| {
            let q: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            let args: Option<(&str, Vec<(String, Option<String>)>)> = source.as_ref().map(|(name, args)| (*name, args.iter().map(|(k, v)| (k.to_string(), v.map(str::to_owned))).collect()));
            let url = route::data_url(path, &q, args.as_ref().map(|(n, a)| (*n, a.as_slice())));
            json!({
                "path": path,
                "query": query.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
                "source": source.as_ref().map(|(name, args)| json!({ "name": name, "args": args.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>() })),
                "url": url,
            })
        })
        .collect();

    let routes_json = |rs: &[Route]| rs.iter().map(|r| json!({ "path": r.path, "params": r.params, "optional": r.optional })).collect::<Vec<_>>();
    check("routes.json", &json!({ "v": 1, "routes": routes_json(&no_rest), "routes_with_rest": routes_json(&routes), "targets": targets, "queries": queries, "encoded": encoded, "data_urls": data_urls }));
}

#[test]
fn grouped_screen_retains_matchers_and_plain_parameter_names() {
    let screens = compile("grouped", &[
        ("(staff)/reports/[[year=int]].native.perk".into(),
         "<Screen><Text>{year}</Text></Screen>".into()),
    ]);
    let screen = &screens["screens"][0];
    assert_eq!(screen["path"], "/reports/{year=int}");
    assert_eq!(screen["params"], json!(["year"]));
    assert_eq!(screen["optional"], json!(["year"]));
}

#[test]
fn webview() {
    let receive = "label:string,position:number,changed:boolean";
    let instance = "nonce";
    let valid = json!({"version":1,"instance":instance,"type":"label","value":"Hello 🌐"});
    let mut cases = vec![];
    let mut add = |name: &str, raw: String, expected: bool| {
        let accepted = perk_native_spec::webview::accepts(receive, instance, &raw);
        assert_eq!(accepted, expected, "{name}");
        cases.push(json!({ "name":name, "receive":receive, "instance":instance, "raw":raw, "accepted":accepted }));
    };
    add("string", valid.to_string(), true);
    add("invalid JSON", "{".into(), false);
    for (name, changes, expected) in [
        ("number", json!({"type":"position","value":0.125}), true),
        ("boolean", json!({"type":"changed","value":false}), true),
        ("wrong instance", json!({"instance":"old"}), false),
        ("wrong version", json!({"version":2}), false),
        ("string version", json!({"version":"1"}), false),
        ("unknown key", json!({"extra":"x"}), false),
        ("not declared", json!({"type":"other"}), false),
        ("null", json!({"value":null}), false),
        ("nested data", json!({"value":{"name":"x"}}), false),
        ("numeric boolean", json!({"type":"changed","value":1}), false),
        ("boolean number", json!({"type":"position","value":true}), false),
        ("quoted number", json!({"type":"position","value":"1"}), false),
    ] {
        let mut message = valid.clone();
        message.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        add(name, message.to_string(), expected);
    }
    check("webview.json", &json!(cases));
}

#[test]
fn preferences() {
    use perk_native_spec::preference::Record;
    let cases = [
        ("coalesce and ignore late acknowledgements", true, vec![
            ("edit","a","first"), ("begin","",""), ("edit","b","second"), ("edit","c","third"),
            ("begin","",""), ("ack","a",""), ("begin","",""), ("ack","a",""), ("ack","c",""),
        ]),
        ("retry newest value after restart", true, vec![
            ("edit","a","first"), ("begin","",""), ("fail","a",""), ("restart","",""),
            ("begin","",""), ("edit","b",""), ("restart","",""), ("begin","",""), ("ack","b",""),
        ]),
        ("do not replay ordinary operations", false, vec![
            ("edit","a","first"), ("begin","",""), ("fail","a",""), ("begin","",""),
            ("edit","b","second"), ("begin","",""), ("restart","",""), ("begin","",""),
        ]),
    ];
    let vectors: Vec<_> = cases.into_iter().map(|(name, retryable, events)| {
        let mut record = Record::default();
        let steps: Vec<_> = events.into_iter().map(|(op,id,value)| {
            match op {
                "edit" => record.edit(id,value),
                "begin" => { record.begin(); }
                "ack" | "fail" => { record.finish(id, op == "ack", retryable); }
                "restart" => record.restart(retryable),
                _ => unreachable!(),
            }
            let mut step = json!({"op":op, "local":record.local, "pending":record.pending, "active":record.active});
            if !id.is_empty() { step["id"] = json!(id); }
            if op == "edit" { step["value"] = json!(value); }
            step
        }).collect();
        json!({"name":name,"retryable":retryable,"steps":steps})
    }).collect();
    check("preferences.json", &json!(vectors));
}

#[test]
fn uploads() {
    use perk_native_spec::upload::Selection;
    let cases = [
        ("cancel without sending", vec![("cancel", 0)]),
        ("reject over limit", vec![("pick", 9)]),
        ("retry at limit", vec![("pick", 8), ("fail", 0), ("retry", 0), ("success", 0)]),
        ("cancel replacement", vec![("pick", 7), ("fail", 0), ("cancel", 0), ("retry", 0), ("success", 0)]),
        ("oversize replacement", vec![("pick", 6), ("fail", 0), ("pick", 10)]),
    ];
    let vectors: Vec<_> = cases.into_iter().map(|(name, events)| {
        let mut selection = Selection::default();
        let steps: Vec<_> = events.into_iter().map(|(op,bytes)| {
            match op {
                "pick" => selection.pick(bytes, 8),
                "retry" => selection.retry(),
                "cancel" => selection.cancel(),
                "success" | "fail" => selection.finish(op == "success"),
                _ => unreachable!(),
            }
            let mut step = json!({"op":op, "status":selection.status, "retained":selection.retained});
            if op == "pick" { step["bytes"] = json!(bytes); }
            step
        }).collect();
        json!({"name":name,"maxBytes":8,"steps":steps})
    }).collect();
    check("uploads.json", &json!(vectors));
}

#[test]
fn delivery() {
    let hosts = ["example.com"];
    let callback = "https://auth.example.com/callback";
    let cases: Vec<_> = [
        ("https://example.com/", "link"),
        ("https://example.com/post/abc?q=test#p2", "link"),
        ("https://auth.example.com/callback?code=abc&state=xyz", "callback"),
        ("https://auth.example.com/callback#x", "reject"),
        ("https://auth.example.com/other", "reject"),
        ("https://auth.example.com/callback/extra", "reject"),
        ("https://example.com", "reject"),
        ("https://EXAMPLE.com/path", "reject"),
        ("http://example.com/path", "reject"),
        ("https://example.com.evil.invalid/path", "reject"),
        ("https://user@example.com/path", "reject"),
        ("https://example.com:443/path", "reject"),
        ("https://example.com//other", "reject"),
        ("https://example.com/a//b", "reject"),
        ("https://example.com/%00other", "reject"),
        ("https://example.com/post%20title", "link"),
        ("https://example.com/a/../other", "reject"),
        ("https://example.com/%2e%2E/other", "reject"),
        ("https://example.com/%2Fother", "reject"),
        ("https://example.com/%5cother", "reject"),
        ("https://example.com/\\other", "reject"),
        ("https://example.com/line\nbreak", "reject"),
    ].into_iter().map(|(url, expected)| {
        let kind = perk_native_spec::delivery::classify(url, &hosts, callback);
        assert_eq!(kind, expected, "{url}");
        json!({"link_hosts":hosts,"auth_callback":callback,"url":url,"kind":kind})
    }).collect();
    check("delivery.json", &json!(cases));
}

#[test]
fn grants() {
    use perk_native_spec::webview::accepts_grant;
    let src = "https://embed.example.org/document";
    let exchange = "https://embed.example.org/launch";
    let sample = "abcDEF12345678_-";
    let mut cases = vec![];
    let mut add = |name: &str, policy: &str, src: &str, exchange: &str, grant: &str, expected: bool| {
        let accepted = accepts_grant(policy, src, exchange, grant);
        assert_eq!(accepted, expected, "{name}");
        cases.push(json!({ "name":name, "policy":policy, "src":src, "exchange":exchange, "grant":grant, "accepted":accepted }));
    };
    add("minimum", "trusted", src, exchange, sample, true);
    add("maximum", "trusted", src, exchange, &"A".repeat(512), true);
    add("short", "trusted", src, exchange, &"a".repeat(15), false);
    add("oversized", "trusted", src, exchange, &"a".repeat(513), false);
    add("non-ASCII", "trusted", src, exchange, "abcDEF12345678_é", false);
    add("padding", "trusted", src, exchange, "abcDEF12345678_=", false);
    add("line break", "trusted", src, exchange, "abcDEF12345678_-\n", false);
    add("restricted", "restricted", src, exchange, sample, false);
    add("local", "local", src, exchange, sample, false);
    for (name, endpoint, expected) in [
        ("default port", "https://embed.example.org:443/launch", true),
        ("foreign host", "https://embed.example.org.fake/launch", false),
        ("foreign port", "https://embed.example.org:444/launch", false),
        ("userinfo", "https://user@embed.example.org/launch", false),
        ("insecure", "http://embed.example.org/launch", false),
        ("query", "https://embed.example.org/launch?x=1", false),
        ("fragment", "https://embed.example.org/launch#part", false),
        ("missing path", "https://embed.example.org", false),
    ] {
        add(name, "trusted", src, endpoint, sample, expected);
    }
    check("grants.json", &json!(cases));
}

#[test]
fn grant_is_resolved_from_the_server_only() {
    let src = r#"
        <script>import { launch } from "$sources";</script>
        <Screen>
            <DataSource source={launch} load="server" let:data>
                <WebView id="panel" policy="trusted" src="https://embed.example.org/document"
                    exchange="https://embed.example.org/launch" grant={data.grant} />
            </DataSource>
        </Screen>"#;
    let bundle = compile("grant", &[("index.native.perk".into(), src.into())]);
    let doc = document(&bundle, "/");
    let grant = "abcDEF12345678_-";
    assert!(!bundle.to_string().contains(grant));
    let node = &doc["tree"][0]["children"][0]["children"][0];
    assert_eq!(node["attrs"]["grant"], json!({"path":["data","grant"]}));
    let mut screen = Screen::open(doc, &BTreeMap::new()).unwrap();
    assert!(!screen.resolve(&[]).to_json().to_string().contains("WebView"));
    let view = screen.resolve(&[loaded("launch", &[], json!({"grant":grant}))]);
    let attrs = &view.tree[0]["children"][0]["attrs"];
    assert_eq!(attrs["grant"], grant);
    assert_eq!(attrs["exchange"], "https://embed.example.org/launch");
    assert_eq!(attrs["src"], "https://embed.example.org/document");
}

fn editor_screens() -> Value {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-controls/src");
    compile("two-editors", &["editors", "../lib/Editor"].map(|name| {
        let file = format!("{name}.native.perk");
        let src = std::fs::read_to_string(dir.join("routes").join(&file)).unwrap();
        (file, src)
    }))
}

#[test]
fn two_editors() {
    let screens = editor_screens();
    let doc = document(&screens, "/editors");
    let mut screen = Screen::open(doc, &BTreeMap::new()).unwrap();
    let mut r = screen.resolve(&[]);
    assert_eq!(r.sources.len(), 4);
    for (index, text) in [(0,"first"), (1,"second"), (6,"local B")] {
        let id = widget_id(&r.tree, &[0,0,index,1]);
        assert!(screen.dispatch(&r, &id, "input", Some(text)));
        r = screen.resolve(&[]);
    }
    let drafts = |r: &perk_native_spec::Resolved| {
        r.tree[0]["children"][0]["children"].as_array().unwrap().iter()
            .filter(|n| n["widget"] == "Stack")
            .map(|n| n["children"][1]["attrs"]["value"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(drafts(&r), ["first","second","","local B"]);
    let mut prepended = screen.clone();
    prepended.state.insert("rows".into(), from_json(&json!(["C", "A", "B"])));
    assert_eq!(drafts(&prepended.resolve(&[])), ["first", "second", "", "", "local B"]);
    prepended.state.insert("rows".into(), from_json(&json!(["A", "A", ""])));
    let invalid = prepended.resolve(&[]);
    assert_eq!(invalid.sources.len(), 3);
    let rendered = invalid.to_json().to_string();
    assert!(rendered.contains("Duplicate row key: A") && rendered.contains("Missing row key"));
    for (button, expected) in [(2,vec!["first","second","local B",""]), (3,vec!["first","second",""]), (4,vec!["first","second","",""])] {
        let id = widget_id(&r.tree, &[0,0,button]);
        assert!(screen.dispatch(&r, &id, "click", None));
        r = screen.resolve(&[]);
        assert_eq!(drafts(&r), expected);
    }
}
