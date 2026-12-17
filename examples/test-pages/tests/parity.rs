//! Rust and the browser must render the same HTML.
//!
//! For each interactive page, these tests take the HTML Rust sent, find every
//! block (`<!--perk:bN-->…<!--/perk:bN-->`), then load the page's real browser
//! module and the real runtime in Node and ask each block's render function
//! for its HTML with the same state and the same handoff payload. The two must
//! match, apart from block and handler ids, which differ by design.
//!
//! Needs `node` on PATH. Without it the tests are skipped locally and fail in CI.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use axum::Router;
use common::*;
use serde_json::{Value, json};

fn node() -> Option<&'static str> {
    let ok = Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !ok && std::env::var_os("CI").is_some() {
        panic!("node is required for the parity tests in CI");
    }
    if !ok {
        eprintln!("skipping parity test: node not found");
    }
    ok.then_some("node")
}

const STUB: &str = r#"export { state } from "./runtime.mjs";
export function start($s, page) { globalThis.__perk = { $s, page }; }
"#;

const HARNESS: &str = r#"import { readFileSync } from "node:fs";
const input = JSON.parse(readFileSync(process.argv[2], "utf8"));
const { esc, attr } = await import("./runtime.mjs");

globalThis.document = { getElementById() { return { textContent: JSON.stringify(input.payload) }; } };
await import("./page.mjs");
const { $s, page } = globalThis.__perk;
const LOADING = page.loading ? (await import("./loading.mjs")).LOADING : undefined;
Object.assign($s, input.overrides ?? {});
const P = input.payload ?? { s: {} };
let seq = 0;
const r = {
  esc,
  attr,
  csrf: () => P.csrf ?? "",
  on: (type) => `${type}:#${seq++}`,
  block(key, c) {
    const id = "i" + seq++;
    return `<!--perk:${id}-->${render(key, c)}<!--/perk:${id}-->`;
  },
};
function render(key, c) {
  const def = page.blocks[key];
  if (!def) throw new Error("no block " + key);
  if (!def.source) return def.render(c, r);
  const data = input.sources?.[def.source];
  return data === undefined ? LOADING : def.render({ ...c, [def.bind]: data }, r);
}
const blocks = {};
for (const id of input.blocks) {
  const [key] = id.split("@");
  const marker = { previousSibling: { data: input.rows[id] } };
  blocks[id] = render(key, page.ssr[key]?.(P, marker) ?? {});
}
// Every server-rendered handler must build into a function from the payload scope.
for (const [key, make] of Object.entries(page.handlers)) {
  if (!page.ssr[key]) continue;
  const fn = make(page.ssr[key](P));
  if (typeof fn !== "function") throw new Error(`handler ${key} did not produce a function`);
}
process.stdout.write(JSON.stringify({ blocks, state: { ...$s } }));
"#;

/// Every block occurrence in server HTML, outermost first: (key, inner HTML).
fn ssr_blocks(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while let Some(off) = html[i..].find("<!--") {
        let at = i + off;
        let end = at + html[at..].find("-->").unwrap() + 3;
        let inner = &html[at + 4..end - 3];
        if let Some(key) = inner.strip_prefix("perk:") {
            stack.push((key.to_owned(), end));
        } else if let Some(key) = inner.strip_prefix("/perk:") {
            let (open, start) = stack.pop().expect("balanced markers");
            assert_eq!(open, key, "markers nest properly");
            let marker = start - format!("<!--perk:{key}-->").len();
            let id = if row_data(html, marker).is_some() { format!("{open}@{marker}") } else { open };
            out.push((id, html[start..at].to_owned()));
        }
        i = end;
    }
    assert!(stack.is_empty(), "unclosed block marker");
    out.reverse();
    out
}

fn row_data(html: &str, marker: usize) -> Option<&str> {
    let before = html[..marker].strip_suffix("-->")?;
    let (_, data) = before.rsplit_once("<!--")?;
    data.starts_with('{').then_some(data)
}

/// Block and handler ids differ between server (`b3`, `h0`) and browser
/// (`i7`, `#2`) by design; everything else must be identical.
fn normalize(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    // Server loop handlers carry their initial scope in data-perk-row.
    // The corresponding browser handlers close over live objects instead.
    let mut markup = html.to_owned();
    while let Some(start) = markup.find(" data-perk-row=\"") {
        let body = start + " data-perk-row=\"".len();
        let end = body + markup[body..].find('"').unwrap() + 1;
        markup.replace_range(start..end, "");
    }
    let mut rest = markup.as_str();
    loop {
        let next_marker = rest.find("<!--");
        let next_on = rest.find("data-perk-on=\"");
        match (next_marker, next_on) {
            (Some(m), on) if on.is_none_or(|o| m < o) => {
                let end = m + rest[m..].find("-->").unwrap() + 3;
                out.push_str(&rest[..m]);
                let c = &rest[m + 4..end - 3];
                out.push_str(if c.starts_with("perk:") {
                    "<!--perk-->"
                } else if c.starts_with('{') {
                    ""
                } else if c.starts_with("/perk:") {
                    "<!--/perk-->"
                } else {
                    &rest[m..end]
                });
                rest = &rest[end..];
            }
            (_, Some(o)) => {
                let start = o + "data-perk-on=\"".len();
                let end = start + rest[start..].find('"').unwrap();
                out.push_str(&rest[..start]);
                let events: Vec<&str> = rest[start..end].split(' ').map(|p| p.split(':').next().unwrap()).collect();
                out.push_str(&events.join(" "));
                rest = &rest[end..];
            }
            _ => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

struct Page {
    html: Res,
    dir: PathBuf,
}

/// Fetches a page and its browser module, and lays out a Node working directory.
async fn load(router: &Router, path: &str) -> Page {
    let html = send(router, get(path, None)).await;
    let module_url = html.module_url().unwrap_or_else(|| panic!("{path} has no browser module"));
    let module = send(router, get(&module_url, None)).await.body;
    let runtime_name = module.split("from \"./").nth(1).unwrap().split('"').next().unwrap().to_owned();
    let runtime = send(router, get(&format!("/_perk/assets/{runtime_name}"), None)).await.body;

    // Tests run in parallel and may load the same page; give each load its own directory.
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("perk-parity-{}-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), path.trim_matches('/').replace('/', "_")));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("runtime.mjs"), runtime).unwrap();
    std::fs::write(dir.join("stub.mjs"), STUB).unwrap();
    let mut entry = module.replace(&format!("./{runtime_name}"), "./stub.mjs");
    for name in module.split("from \"./").skip(2).map(|part| part.split('"').next().unwrap()) {
        let asset = send(router, get(&format!("/_perk/assets/{name}"), None)).await;
        let local = format!("{}.mjs", name.split('.').next().unwrap());
        std::fs::write(dir.join(&local), asset.body).unwrap();
        entry = entry.replace(&format!("./{name}"), &format!("./{local}"));
    }
    std::fs::write(dir.join("page.mjs"), entry).unwrap();
    std::fs::write(dir.join("harness.mjs"), HARNESS).unwrap();
    Page { html, dir }
}

/// Renders `blocks` in Node with optional state overrides and source data.
fn run(node: &str, page: &Page, blocks: &[String], overrides: Value, sources: Value) -> BTreeMap<String, String> {
    let rows = blocks.iter().filter_map(|id| {
        let (_, marker) = id.split_once('@')?;
        Some((id, row_data(&page.html.body, marker.parse().unwrap()).unwrap()))
    }).collect::<BTreeMap<_, _>>();
    let input = json!({
        "rows": rows,
        "blocks": blocks,
        "overrides": overrides,
        "sources": sources,
        "payload": page.html.payload(),
    });
    let input_path = page.dir.join(format!("input-{}.json", blocks.join("-")));
    std::fs::write(&input_path, input.to_string()).unwrap();
    let out = Command::new(node).arg(page.dir.join("harness.mjs")).arg(&input_path).output().unwrap();
    assert!(out.status.success(), "node failed:\n{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["blocks"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned())).collect()
}

fn keys(blocks: &[(String, String)]) -> Vec<String> {
    let mut k: Vec<String> = blocks.iter().map(|(k, _)| k.clone()).collect();
    k.sort();
    k.dedup();
    k
}

#[tokio::test]
async fn every_block_renders_the_same_in_rust_and_the_browser() {
    let Some(node) = node() else { return };
    let app = test_pages::app(false);
    let paths: Vec<&str> = app.routes().iter().filter(|r| r.js_bytes > 0).map(|r| r.path).collect();
    assert!(paths.contains(&"/nan"), "the float edge cases are covered");
    let router = app.into_router().await.unwrap();

    let mut checked = 0;
    let mut mismatches = Vec::new();
    for path in &paths {
        let url = located(path);
        let page = load(&router, &url).await;
        let ssr = ssr_blocks(&page.html.body);
        let js = run(node, &page, &keys(&ssr), json!({}), json!({}));
        for (key, rust_html) in &ssr {
            let (r, b) = (normalize(rust_html), normalize(&js[key]));
            if r != b {
                mismatches.push(format!("{path} {key}\n  rust:    {r:?}\n  browser: {b:?}"));
            }
            checked += 1;
        }
        std::fs::remove_dir_all(&page.dir).ok();
    }
    assert!(mismatches.is_empty(), "{} of {checked} blocks differ:\n{}", mismatches.len(), mismatches.join("\n"));
    assert!(checked >= 15, "expected to compare many blocks, compared {checked}");
}

/// Re-rendering a block for new state in the browser must give what Rust
/// would have rendered had the page started in that state.
#[tokio::test]
async fn state_changes_render_what_rust_would_have_rendered() {
    let Some(node) = node() else { return };
    let router = router().await;
    for (from, overrides, reference) in [
        ("/branches-0", json!({ "n": 2 }), "/branches-2"),
        ("/branches-0", json!({ "n": 5 }), "/branches-5"),
        ("/branches-5", json!({ "n": 0 }), "/branches-0"),
        ("/branches-2", json!({ "n": 5 }), "/branches-5"),
        ("/blog/hello", json!({ "open": true }), "/blog/hello/open"),
        ("/ticks", json!({ "ticks": 2 }), "/ticks-2"),
        ("/ticks-2", json!({ "ticks": 0 }), "/ticks"),
        ("/scoped", json!({ "on": true }), "/scoped-on"),
        ("/scoped-on", json!({ "on": false }), "/scoped"),
    ] {
        let page = load(&router, from).await;
        let want = ssr_blocks(&send(&router, get(reference, None)).await.body);
        let got = run(node, &page, &keys(&want), overrides.clone(), json!({}));
        for (key, rust_html) in &want {
            assert_eq!(normalize(&got[key]), normalize(rust_html), "{from} with {overrides} vs {reference}, block {key}");
        }
        std::fs::remove_dir_all(&page.dir).ok();
    }
}

/// The same markup, loaded on the server in one page and in the browser in
/// the other, must produce the same HTML.
#[tokio::test]
async fn client_loaded_data_renders_like_server_loaded_data() {
    let Some(node) = node() else { return };
    let router = router().await;
    let server = send(&router, get("/list-server", None)).await;
    let page = load(&router, "/list-client").await;
    let data: Value = serde_json::from_str::<Value>(&send(&router, get("/list-client/__data.json?__only=items_live", None)).await.body).unwrap()["s"]["items_live"].clone();
    let blocks = ssr_blocks(&page.html.body);
    assert_eq!(blocks.len(), 1, "one client source block");
    let got = run(node, &page, &keys(&blocks), json!({}), json!({ "items_live": data }));
    let browser_list = inner_html(&got[&blocks[0].0], "list").expect("browser rendered the list");
    assert_eq!(browser_list, server.inner("list"));
    std::fs::remove_dir_all(&page.dir).ok();

    let server = send(&router, get("/blog/notes", None)).await;
    let page = load(&router, "/blog/notes/live").await;
    let data: Value = serde_json::from_str::<Value>(&send(&router, get("/blog/notes/live/__data.json?__only=post_live", None)).await.body).unwrap()["s"]["post_live"].clone();
    let blocks = ssr_blocks(&page.html.body);
    let post = blocks.iter().find(|(_, h)| h.contains("id=\"post\"") || h.contains("perk-loading")).expect("client post block");
    let got = run(node, &page, &[post.0.clone()], json!({}), json!({ "post_live": data }));
    let browser_post = inner_html(&got[&post.0], "post").expect("browser rendered the post");
    assert_eq!(browser_post, server.inner("post"));
    std::fs::remove_dir_all(&page.dir).ok();
}

#[tokio::test]
async fn nested_and_attribute_blocks_follow_state() {
    let Some(node) = node() else { return };
    let router = router().await;

    let page = load(&router, "/nested").await;
    let ssr = ssr_blocks(&page.html.body);
    let outer = ssr.iter().find(|(_, h)| h.contains("id=\"outer\"")).unwrap().0.clone();
    let got = run(node, &page, &[outer.clone()], json!({ "inner": true, "n": 7 }), json!({}));
    let html = &got[&outer];
    assert!(html.contains("Outer block, n = <!--perk:"), "n is its own block inside the outer block: {html}");
    assert!(html.contains("id=\"inner\""), "{html}");
    assert!(html.contains("&lt;b&gt;not bold&lt;/b&gt;"), "state strings are escaped: {html}");
    assert!(!html.contains("inner-off"));
    std::fs::remove_dir_all(&page.dir).ok();

    let page = load(&router, "/counter").await;
    let ssr = ssr_blocks(&page.html.body);
    let all = keys(&ssr);
    let got = run(node, &page, &all, json!({ "count": 3 }), json!({}));
    let dec = got.values().find(|h| h.contains("id=\"dec\"")).unwrap();
    assert!(!dec.contains("disabled"), "count 3 enables the decrement button: {dec}");
    assert!(got.values().any(|h| h.contains("That is <!--perk:")), "message block shows at 3");
    std::fs::remove_dir_all(&page.dir).ok();
}

/// Exercise the emitted loader, including lifecycle behaviour the block
/// renderer above intentionally stubs out.
#[tokio::test]
async fn client_loader_fetches_once_retries_and_disposes() {
    let Some(node) = node() else { return };
    let router = test_pages::app(false).into_router().await.unwrap();
    let page = load(&router, "/list-client").await;
    let result = Command::new(node)
        .current_dir(&page.dir)
        .args(["--input-type=module", "-e", include_str!("loading.mjs")])
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}

#[tokio::test]
async fn quantity_updates_through_the_emitted_bindings() {
    let Some(node) = node() else { return };
    let r = router().await;
    let page = load(&r, "/quantity").await;
    let result = Command::new(node).current_dir(&page.dir)
        .args(["--input-type=module", "-e", include_str!("quantity.mjs")])
        .output().unwrap();
    assert!(result.status.success(), "{}",String::from_utf8_lossy(&result.stderr));
    std::fs::remove_dir_all(&page.dir).ok();
}

#[tokio::test]
async fn shipping_limits_and_membership_follow_edits() {
    let Some(node) = node() else { return };
    let page = load(&router().await, "/shipping").await;
    let blocks = ssr_blocks(&page.html.body);
    let quantity = &blocks.iter().find(|(_, text)| text == "7").unwrap().0;
    let method = &blocks.iter().find(|(_, text)| text == "Available").unwrap().0;
    let changed = run(node, &page, &keys(&blocks), json!({"requested": -1, "method": "express"}), json!({}));
    assert_eq!(changed[quantity], "1");
    assert_eq!(changed[method], "Choose pickup or post");
    std::fs::remove_dir_all(&page.dir).ok();
}
