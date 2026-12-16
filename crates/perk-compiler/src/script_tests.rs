//! The page `<script>` parser: layout freedom, renamed source imports, and
//! diagnostics anywhere in a multi-line script.

use crate::expr::Expr;
use crate::script;
use crate::tests::compile_tree;
use crate::{Options, compile_page};

const OPTS: Options = Options { state_type: "crate::AppState", sources_module: "crate::sources" };

/// Compiles a page and returns the rendered diagnostic.
fn error(src: &str) -> String {
    match compile_page(src, &OPTS) {
        Ok(_) => panic!("expected an error for:\n{src}"),
        Err(d) => d.render("page.perk", src),
    }
}

/// The 1-based `line:col` of `needle` in `src`.
fn loc(src: &str, needle: &str) -> String {
    let at = src.find(needle).unwrap_or_else(|| panic!("`{needle}` not in source"));
    let line = src[..at].matches('\n').count() + 1;
    let col = at - src[..at].rfind('\n').map_or(0, |i| i + 1) + 1;
    format!("page.perk:{line}:{col}")
}

#[test]
fn multi_line_imports_shared_lines_and_no_semicolons() {
    let src = r#"
  import {
    account,   // the signed-in user
    activity,
  } from "$sources"
  import Header from "$lib/Header.perk"; let open = $state(false); let count = $state(0)
  let name = $state("Ada"), ratio = $state(-2.5)
  let nothing = $state()
  function bump() { count = count + 1 }
"#;
    let s = script::parse(src, 100).unwrap();
    assert_eq!(s.sources, ["account", "activity"]);
    assert_eq!(s.components.len(), 1);
    assert_eq!(s.components[0].name, "Header");
    assert_eq!(s.components[0].pos, 100 + src.find("import Header").unwrap());
    let state: Vec<(&str, &Expr)> = s.state.iter().map(|(n, e)| (n.as_str(), e)).collect();
    assert_eq!(
        state,
        [("open", &Expr::Bool(false)), ("count", &Expr::Num(0.0)), ("name", &Expr::Str("Ada".into())), ("ratio", &Expr::Num(-2.5)), ("nothing", &Expr::Null)]
    );
    assert_eq!(s.rest.trim(), "function bump() { count = count + 1 }");
}

#[test]
fn look_alikes_in_comments_strings_templates_and_regexes_stay_in_the_script() {
    let src = r#"
import { account } from "$sources"
// import { secret } from "$sources"; let a = $state(1)
/* let b = $state(2);
   import X from "$lib/X.perk" */
const s = "import { y } from '$sources'; let c = $state(3)";
const t = `let d = $state(${s.length}) import Z from "$lib/Z.perk"`;
const re = /let e = \$state\(4\)|import/g;
const half = 10 / 2 / 1;
let open = $state(true)
"#;
    let s = script::parse(src, 0).unwrap();
    assert_eq!(s.sources, ["account"]);
    assert!(s.components.is_empty());
    assert_eq!(s.state.len(), 1);
    assert_eq!(s.state[0].0, "open");
    for kept in ["// import { secret }", "import X from", "let c = $state(3)", "`let d = $state(${s.length})", "/let e = \\$state\\(4\\)|import/g", "10 / 2 / 1"] {
        assert!(s.rest.contains(kept), "`{kept}` is kept in:\n{}", s.rest);
    }
    assert!(!s.rest.contains("from \"$sources\"\n"), "{}", s.rest);
    assert!(!s.rest.contains("let open"), "{}", s.rest);
}

#[test]
fn other_imports_stay_in_the_script() {
    let s = script::parse("import { format } from \"./format.js\"; import confetti from \"https://esm.sh/canvas-confetti\"\nimport \"./side-effect.js\"\nlet n = $state(1)", 0).unwrap();
    assert!(s.rest.contains("import { format } from \"./format.js\";"), "{}", s.rest);
    assert!(s.rest.contains("import confetti from"), "{}", s.rest);
    assert!(s.rest.contains("import \"./side-effect.js\""), "{}", s.rest);
    assert!(s.components.is_empty());
}

#[test]
fn renamed_source_resolves_to_its_resolver() {
    let src = r#"<script>
  import { account as me, activity as feed } from "$sources";
  let showFeed = $state(false)
</script>
<DataSource source={me} load="server" let:data><h1>{data.displayName}</h1></DataSource>
<button onclick={() => showFeed = true}>Feed</button>
{#if showFeed}
  <DataSource source={feed} load="client" let:data>{#each data.items as item}<p>{item.description}</p>{/each}</DataSource>
{/if}
"#;
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("page.perk", src)));
    assert_eq!(p.server_sources, ["account"]);
    assert_eq!(p.client_sources, ["activity"]);
    assert!(p.rust.contains("::perk::resolve(crate::sources::account, \"account\""), "{}", p.rust);
    assert!(p.rust.contains("src_account"), "{}", p.rust);
    // `__data.json` and the payload name sources by resolver, never by the local name.
    assert!(p.rust.contains("static DATA_account:"), "{}", p.rust);
    assert!(p.rust.contains("static DATA_activity:"), "{}", p.rust);
    assert!(!p.rust.contains("DATA_me") && !p.rust.contains("DATA_feed"), "{}", p.rust);
    let js = p.js.unwrap();
    assert!(js.contains("source: \"activity\""), "{js}");
    assert!(!js.contains("\"feed\""), "{js}");

    // The original name is not in scope once it is renamed.
    let src = "<script>import { account as me } from \"$sources\"</script>\n<DataSource source={account} load=\"server\"><p>{data.displayName}</p></DataSource>";
    let msg = error(src);
    assert!(msg.contains("`account` is not imported from \"$sources\""), "{msg}");

    // One local name cannot mean two resolvers.
    let src = "<script>\nimport { account as me } from \"$sources\";\nimport { profile as me } from \"$sources\";\n</script>\n<p>x</p>";
    let msg = error(src);
    assert!(msg.contains("`me` is already imported as source `account`"), "{msg}");
    assert!(msg.contains(&loc(src, "profile as")), "{msg}");
}

#[test]
fn renamed_source_in_a_component() {
    let built = compile_tree(
        "renamed-comp",
        &[
            ("lib/Who.perk", "<script>import { account as me } from \"$sources\"; let shown = $state(true)</script>\n<DataSource source={me} load=\"server\" let:data><p>{data.displayName}</p></DataSource>\n<button onclick={() => shown = !shown}>t</button>\n"),
            ("index.perk", "<script>\nimport Who from \"$lib/Who.perk\"; import { account } from \"$sources\"\n</script>\n<Who />\n<DataSource source={account} load=\"server\" let:data><p>{data.email}</p></DataSource>\n"),
        ],
    )
    .unwrap();
    assert!(built.rust.contains("::perk::resolve(crate::sources::account, \"account\""), "{}", built.rust);
    // The component's `me` and the page's `account` are one source, with both pages' fields.
    let data = built.rust.lines().find(|l| l.starts_with("static DATA_account")).unwrap_or_else(|| panic!("{}", built.rust));
    assert!(data.contains("displayName") && data.contains("email"), "{data}");
    assert!(built.js.contains("shown"), "the component's state survives removing its import: {}", built.js);
}

#[test]
fn components_imported_on_one_line() {
    let built = compile_tree(
        "one-line",
        &[
            ("lib/A.perk", "<p id=\"a\">A</p>\n"),
            ("lib/B.perk", "<p id=\"b\">B</p>\n"),
            ("index.perk", "<script>import A from \"$lib/A.perk\"; import B from \"$lib/B.perk\"\n</script>\n<A /><B />\n"),
        ],
    )
    .unwrap();
    assert!(built.rust.contains("id=\\\"a\\\"") && built.rust.contains("id=\\\"b\\\""), "{}", built.rust);
}

#[test]
fn unsupported_state_is_diagnosed_where_it_is_written() {
    let cases: &[(&str, &str, &str, &str)] = &[
        ("let n = $state(start)", "start)", "initial state must be a literal string, number, boolean, null, array or object", "must mean the same thing in Rust and JavaScript"),
        ("let n = $state(1 + 2)", "1 + 2", "initial state must be a literal string, number, boolean, null, array or object", "Rust and JavaScript"),
        ("let n = $state(1, 2)", ", 2", "`$state` takes one initial value", ""),
        ("let s = $state(`hi`)", "`hi`", "initial state cannot be a template literal", "use a quoted string"),
        ("const n = $state(0)", "const", "`$state` is declared with `let`, not `const`", "write `let name = $state(value);`"),
        ("let n = $state(0), m = 2", "m = 2", "declare `$state` variables in a `let` of their own", "top level of the script"),
        ("let n = $state(0) + 1", "+ 1", "expected `$state(…)` to be the whole initialiser", ""),
        ("function f() { let n = $state(0) }", "$state(0)", "`$state(…)` can only initialise a top-level `let`", "outside any function or block"),
        ("let n = 1 + $state(0)", "$state", "`$state(…)` can only initialise a top-level `let`", ""),
        ("let n = $state(0) let m = $state(1)", "let m", "expected `;` or a new line after the declaration", ""),
        ("let n = $state(0); let n = $state(1)", "n = $state(1)", "`$state` `n` is declared twice", ""),
    ];
    for (line, at, msg, help) in cases {
        // Put the mistake on the fourth line of the file, after a multi-line import.
        let src = format!("<script>\nimport {{\n  account }} from \"$sources\"\n  {line}\n</script>\n<p>x</p>\n");
        let out = error(&src);
        let at_line = src.find(line).unwrap();
        let want = at_line + line.find(at).unwrap();
        let col = want - src[..want].rfind('\n').unwrap();
        assert!(out.contains(&format!("page.perk:4:{col}")), "`{line}` points at `{at}`:\n{out}");
        assert!(out.contains(msg), "`{line}`:\n{out}");
        assert!(out.contains(help), "`{line}`:\n{out}");
    }
}

#[test]
fn malformed_scripts_are_diagnosed() {
    let cases: &[(&str, &str, &str)] = &[
        ("const s = \"open\nlet n = $state(0)", "\"open", "unterminated string"),
        ("const t = `open ${1}", "`open", "unterminated template literal"),
        ("/* never closed", "/*", "unterminated comment"),
        ("function f() {", "{", "unclosed `{`"),
        ("import account from \"$sources\"", "import", "import sources by name"),
        ("import * as all from \"$sources\"", "import", "import sources by name"),
        ("import { account me } from \"$sources\"", "me", "expected `,` or `}` in the import list"),
        ("import { account }", "", "expected `from \"…\"`"),
        ("import { Header } from \"$lib/Header.perk\"", "import", "a component import names one component"),
        ("import header from \"$lib/Header.perk\"", "header", "`header` cannot be a component tag"),
        ("import Util from \"./util.js\"", "\"./util.js\"", "`./util.js` is not a component path"),
        ("import \"$sources\"", "import", "`import \"$sources\"` imports nothing"),
    ];
    for (body, at, msg) in cases {
        let src = format!("<script>\nlet ok = $state(1);\n\n{body}\n</script>\n<p>x</p>\n");
        let out = error(&src);
        assert!(out.contains(msg), "`{body}`:\n{out}");
        if !at.is_empty() {
            let want = src.find(body).unwrap() + body.find(at).unwrap();
            let line = src[..want].matches('\n').count() + 1;
            let col = want - src[..want].rfind('\n').unwrap();
            assert!(out.contains(&format!("page.perk:{line}:{col}")), "`{body}` points at `{at}`:\n{out}");
        }
    }
}

#[test]
fn without_components_keeps_state_and_sources() {
    let src = "import A from \"./A.perk\"; let n = $state(0)\nimport {\n  account\n} from \"$sources\"\nimport B from \"./B.perk\"\nconst x = 1\n";
    let kept = script::without_components(src);
    assert_eq!(kept, "let n = $state(0)\nimport {\n  account\n} from \"$sources\"\nconst x = 1\n");
}

#[test]
fn only_free_state_references_are_rewritten() {
    let rewrite = |src| script::rewrite_state(src, &["count".to_owned()]);
    for src in [
        "function f(count) { return count + 1 }",
        "const f = ({ count }) => ({ count })",
        "for (let count of rows) log(count)",
        "try {} catch (count) { log(count) }",
        "function f() { log(count); var count }",
        "const obj = { count() { return this.count } }",
        "const pattern = /count['\u{22}]/g",
    ] {
        assert_eq!(rewrite(src), src);
    }
    assert_eq!(rewrite("({count = 1} = row)"), "({count: $s.count = 1} = row)");
    assert_eq!(rewrite("({count: x}) => ({ count, x })"), "({count: x}) => ({ count: $s.count, x })");
    assert_eq!(rewrite("const f = (count) => count; count++"), "const f = (count) => count; $s.count++");
    assert_eq!(rewrite("() => `${rows.map(count => count)}: ${count}`"), "() => `${rows.map(count => count)}: ${$s.count}`");
    assert_eq!(script::rename_binding("let n = 0; const f = n => n; n++", "n", "other"), "let other = 0; const f = n => n; other++");
    assert_eq!(script::rename_free("reload => reload()", "reload", "other"), "reload => reload()");
}

#[test]
fn local_handler_bindings_never_expand_the_server_projection() {
    let src = r#"<script>import { account } from "$sources";</script>
<DataSource source={account} load="server" let:data>
<button onclick={() => rows.map(data => data.privateField).concat(data.displayName)}>Go</button>
</DataSource>"#;
    let page = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("index.perk", src)));
    assert!(!page.rust.contains("privateField"));
    assert!(page.rust.contains("displayName"));
}

#[test]
fn javascript_syntax_errors_point_into_the_original_file() {
    for src in ["<script>\n  let ok = $state(0);\n  const broken = ;\n</script>", "<button onclick={\n  () => (v + )}>go</button>"] {
        let msg = error(src);
        assert!(msg.contains("invalid JavaScript"), "{msg}");
        let needle = if src.starts_with("<script") { ";\n</script>" } else { ")}>" };
        assert!(msg.contains(&loc(src, needle)), "{msg}");
    }
}
