use super::*;

const OPTS: Options = Options { state_type: "crate::AppState", sources_module: "crate::sources" };

/// The account page exactly as written in the design proposal.
const PROPOSAL_PAGE: &str = r#"<script>
  import { account, activity } from "$sources";
  let editing = $state(false);
  let showActivity = $state(false);
</script>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <button onclick={() => editing = !editing}>Edit profile</button>

  {#if editing}
    <form method="post" action="/account/profile">
      <label>Display name <input name="name" value={data.displayName} /></label>
      <button>Save</button>
    </form>
  {/if}
</DataSource>

<button onclick={() => showActivity = true}>Show recent activity</button>
{#if showActivity}
  <DataSource source={activity} load="client" let:data>
    {#each data.items as item}
      <p>{item.description}</p>
    {/each}
  </DataSource>
{/if}

<style>
  h1 { margin-block-end: 1rem; }
</style>
"#;

#[test]
fn proposal_page_compiles() {
    let p = compile_page(PROPOSAL_PAGE, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("account.perk", PROPOSAL_PAGE)));
    assert_eq!(p.server_sources, ["account"]);
    assert_eq!(p.client_sources, ["activity"]);
    let js = p.js.expect("interactive page has a module");
    // Handlers assign through the reactive store.
    assert!(js.contains("$s.editing = !$s.editing"), "{js}");
    // The editor's block is rebuilt from the payload, not by reading the account again.
    assert!(js.contains("data: P.s[\"account\"]"), "{js}");
    assert!(!js.contains("source: \"account\""));
    // Only the field the browser needs crosses into the page.
    assert!(p.rust.contains("static BROWSER_account: ::perk::Shape = ::perk::Shape::Fields(&[(\"displayName\", \"display_name\", ::perk::Shape::Whole)]);"), "{}", p.rust);
    assert!(p.rust.contains("::perk::project(&to_value(&src_account)?, &BROWSER_account)"), "{}", p.rust);
    // `__data.json` sends what any template reads: here the same field, and
    // each activity item's description.
    assert!(p.rust.contains("static DATA_activity: ::perk::Shape = ::perk::Shape::Fields(&[(\"items\", \"items\", ::perk::Shape::Fields(&[(\"description\", \"description\", ::perk::Shape::Whole)]))]);"), "{}", p.rust);
    assert!(p.rust.contains("pub async fn data("), "{}", p.rust);
    // The form posted from a browser-rendered region still carries a CSRF token.
    assert!(js.contains("r.csrf()"));
    assert!(p.css.unwrap().contains("margin-block-end"));
}

#[test]
fn static_page_ships_no_javascript() {
    let src = "<script context=\"module\">export const prerender = true;</script>\n<title>Notes</title><article><h1>Static</h1><p>Text.</p></article>";
    let p = compile_page(src, &OPTS).unwrap();
    assert!(p.js.is_none());
    assert!(p.prerender);
}

#[test]
fn formatter_in_initial_render_is_diagnosed() {
    let src = "<script>import { account } from \"$sources\";</script>\n<DataSource source={account} load=\"server\" let:data>\n  <h1>Joined {formatDate(data.joined)}</h1>\n</DataSource>";
    let d = compile_page(src, &OPTS).err().expect("must fail");
    let msg = d.render("account.perk", src);
    assert!(msg.contains("account.perk:3:15"), "{msg}");
    assert!(msg.contains("`formatDate(…)` cannot be rendered by the Rust server renderer"), "{msg}");
    assert!(msg.contains("resolver"), "{msg}");
}

#[test]
fn server_source_inside_browser_region_is_diagnosed() {
    let src = "<script>\nimport { account } from \"$sources\";\nlet open = $state(false);\n</script>\n{#if open}<DataSource source={account} load=\"server\"><p>{data.displayName}</p></DataSource>{/if}";
    let d = compile_page(src, &OPTS).err().expect("must fail");
    assert!(d.msg.contains("cannot appear inside a region the browser renders"), "{}", d.msg);
}

#[test]
fn a_handler_in_a_server_loop_reads_its_row() {
    let src = "<script>import { activity } from \"$sources\";</script>\n<DataSource source={activity} load=\"server\">{#each data.items as item, i}<button onclick={() => alert(item.id + i)}>x</button>{/each}</DataSource>";
    let page = compile_page(src, &OPTS).expect("a handler can read its row");
    assert!(page.rust.contains("data-perk-row"), "{}", page.rust);
    assert!(page.rust.contains("row_fields"), "{}", page.rust);
    assert!(page.rust.contains("&[\"id\"]"), "{}", page.rust);
    assert!(page.rust.contains("json!(v_i)"), "{}", page.rust);
    let js = page.js.expect("the handler is browser code");
    assert!(js.contains("item"), "{js}");

    let state = "<script>let rows = $state([{ id: \"a\" }]);</script>\n{#each rows as item}<button onclick={() => alert(item.id)}>x</button>{/each}";
    let page = compile_page(state, &OPTS).expect("a state list's server HTML carries the row");
    assert!(page.rust.contains("json_val"), "{}", page.rust);

    let bare = "<script>import { activity } from \"$sources\";</script>\n<DataSource source={activity} load=\"server\">{#each data.items as item}<button onclick={() => alert(item)}>x</button>{/each}</DataSource>";
    let page = compile_page(bare, &OPTS).expect("a bare item is the whole value");
    assert!(page.rust.contains("row_fields") && page.rust.contains("&[]"), "{}", page.rust);
}

#[test]
fn a_block_reading_a_server_loop_item_captures_its_projection() {
    let src = "<script>import { activity } from \"$sources\";\nlet open = $state(false);</script>\n<DataSource source={activity} load=\"server\">{#each data.items as item}{#if open}<p>{item.id}</p>{/if}{/each}</DataSource>";
    let page = compile_page(src, &OPTS).unwrap();
    assert!(page.rust.contains("row_comment") && page.rust.contains("perk::project"));
    assert!(page.js.unwrap().contains("JSON.parse(n.previousSibling.data)"));

    let nested = src.replace("{ activity }", "{ activity, details }").replace(
        "<p>{item.id}</p>",
        r#"<DataSource source={details} load="client"><p>{data.note} {item.id}</p></DataSource>"#,
    );
    let page = compile_page(&nested, &OPTS).unwrap();
    assert!(!page.rust.contains("to_value(v_details)"));
}

#[test]
fn unknown_names_and_missing_imports_are_diagnosed() {
    let d = compile_page("<p>{nope}</p>", &OPTS).err().unwrap();
    assert!(d.msg.contains("`nope` is not defined"));
    let d = compile_page("<DataSource source={account} load=\"server\"></DataSource>", &OPTS).err().unwrap();
    assert!(d.msg.contains("not imported"));
}

#[test]
fn production_runtime_leaves_out_dev_hooks() {
    let prod = crate::runtime_js(false);
    let dev = crate::runtime_js(true);
    assert!(!prod.contains("__rkDev") && !prod.contains("dev:"));
    assert!(dev.contains("__rkDev") && dev.contains("dev.attach(") && !dev.contains("// dev:start"));
    // Every hook line is in a marked region.
    assert_eq!(crate::RUNTIME_JS.matches("// dev:start").count(), crate::RUNTIME_JS.matches("// dev:end").count());
}

/// A stand-in Tailwind CLI: records its arguments and stdin, prints CSS.
#[cfg(unix)]
fn fake_tailwind(dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let cli = dir.join("fake-tailwindcss");
    std::fs::write(&cli, "#!/bin/sh\necho \"$@\" > args.txt\ncat > stdin.txt\nprintf '.p-4{padding:1rem}'\n").unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    cli
}

#[cfg(unix)]
#[test]
fn tailwind_stylesheet_is_linked_before_page_css() {
    let dir = std::env::temp_dir().join(format!("perk-tailwind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/routes")).unwrap();
    std::fs::write(dir.join("src/routes/index.perk"), "<p class=\"p-4\">Hi</p>\n<style>p { color: red; }</style>\n").unwrap();
    std::fs::write(dir.join("src/routes/plain.perk"), "<p class=\"p-4\">Hi</p>\n").unwrap();
    let cfg = Config {
        routes_dir: dir.join("src/routes"),
        out_dir: dir.join("out"),
        state_type: "crate::AppState".into(),
        sources_module: "crate::sources".into(),
        crate_dir: dir.clone(),
        tailwind: Some(Tailwind { cli: Some(fake_tailwind(&dir)), input: None, minify: true }),
        dev: false,
        css_scope: true,
        static_output: false,
        render_markdown: None,
    };
    let summaries = compile(&cfg).unwrap();

    // Ran once in the crate dir, reading the default input from stdin.
    assert_eq!(std::fs::read_to_string(dir.join("args.txt")).unwrap().trim(), "--input - --minify");
    assert!(std::fs::read_to_string(dir.join("stdin.txt")).unwrap().contains("@source \"./src/routes\""));

    let css = ".p-4{padding:1rem}";
    let name = format!("tailwind.{}.css", hash(css));
    assert_eq!(std::fs::read_to_string(dir.join("out/perk_assets").join(&name)).unwrap(), css);
    let generated = std::fs::read_to_string(dir.join("out/perk_generated.rs")).unwrap();
    let tw_url = format!("/_perk/assets/{name}");
    // A page with its own <style> links Tailwind first; a page without one links only Tailwind.
    assert!(generated.contains(&format!("const CSS: &[&str] = &[\"{tw_url}\", \"/_perk/assets/index.")));
    assert!(generated.contains(&format!("const CSS: &[&str] = &[\"{tw_url}\"];")));
    let plain = summaries.iter().find(|s| s.path == "/plain").unwrap();
    assert_eq!(plain.css_bytes, css.len());

    // A user stylesheet at src/tailwind.css is passed as a file instead.
    std::fs::write(dir.join("src/tailwind.css"), "@import \"tailwindcss\";\n").unwrap();
    compile(&cfg).unwrap();
    let args = std::fs::read_to_string(dir.join("args.txt")).unwrap();
    assert!(args.trim().ends_with("src/tailwind.css --minify"), "{args}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Debug)]
pub(crate) struct Tree {
    pub(crate) rust: String,
    pub(crate) js: String,
    pub(crate) css: String,
    /// `perk_native/screens.json`: what a phone app ships.
    pub(crate) screens: String,
}

/// `lib/…` files are written next to `routes/`, which is where `$lib` points.
pub(crate) fn compile_tree(label: &str, files: &[(&str, &str)]) -> Result<Tree, String> {
    compile_files(label, files, true, None)
}

fn compile_files(label: &str, files: &[(&str, &str)], css_scope: bool, config: Option<&str>) -> Result<Tree, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("perk-route-{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, src) in files {
        let path = if let Some(rest) = rel.strip_prefix("lib/") {
            dir.join("lib").join(rest)
        } else if rel.starts_with("src/") || rel.starts_with("public/") {
            dir.join(rel)
        } else {
            dir.join("routes").join(rel)
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, src).unwrap();
    }
    if let Some(text) = config {
        std::fs::write(dir.join("perk.toml"), text).unwrap();
    }
    let css_scope = match config {
        Some(_) => super::load_file_config(&dir).unwrap().build.css_scope,
        None => css_scope,
    };
    let cfg = Config { routes_dir: dir.join("routes"), out_dir: dir.join("out"), crate_dir: dir.clone(), state_type: "crate::AppState".into(), sources_module: "crate::sources".into(), dev: false, tailwind: None, css_scope, static_output: config.is_some_and(|c| c.contains("output = \"static\"")), render_markdown: None };
    let result = compile(&cfg).map(|_| {
        let rust = std::fs::read_to_string(dir.join("out/perk_generated.rs")).unwrap();
        let mut js = String::new();
        let mut css = String::new();
        if let Ok(entries) = std::fs::read_dir(dir.join("out/perk_assets")) {
            // Directory order differs between file systems; read in name order.
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(e.path()).unwrap_or_default();
                if name.ends_with(".js") {
                    js.push_str(&text);
                } else if name.ends_with(".css") {
                    css.push_str(&text);
                }
            }
        }
        let screens = std::fs::read_to_string(dir.join("out").join(super::NATIVE_SCREENS)).unwrap();
        Tree { rust, js, css, screens }
    });
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[test]
fn layouts_wrap_pages_and_are_not_routes() {
    let generated = compile_tree(
        "layouts",
        &[
            ("layout.perk", "<header id=\"site\">Site</header>\n<slot />\n<style>\nbody { margin: 0; }\n</style>\n"),
            ("blog/layout.perk", "<nav id=\"blog\">Blog</nav>\n<slot />\n<title>From layout</title>\n"),
            ("blog/index.perk", "<title>Blog</title>\n<h1>Posts</h1>\n"),
            ("index.perk", "<title>Home</title>\n<p>Hello</p>\n"),
        ],
    )
    .unwrap();
    let generated = generated.rust;
    assert!(generated.contains("path: \"/blog\""), "{generated}");
    assert!(generated.contains("path: \"/\""));
    assert!(!generated.contains("path: \"/layout\""));
    assert!(!generated.contains("path: \"/blog/layout\""));
    let blog = generated.split("pub mod page_blog").nth(1).unwrap();
    let site = blog.find("Site").unwrap();
    let nav = blog.find("Blog").unwrap();
    let posts = blog.find("Posts").unwrap();
    assert!(site < nav && nav < posts, "outer layout, then inner, then the page");
    // Both titles reach the head; the page's has the higher layer and wins at run time.
    assert!(blog.contains("out.push_str(\"From layout\");\n__head.title(1, None, out);"), "{blog}");
    assert!(blog.contains("out.push_str(\"Blog\");\n__head.title(2, None, out);"), "{blog}");
    // The pages have no <style> of their own; both link the root layout's one sheet.
    let sheet = generated.split("\"/_perk/assets/layout.").nth(1).unwrap().split('"').next().unwrap();
    assert!(generated.contains(&format!("const CSS: &[&str] = &[\"/_perk/assets/layout.{sheet}\"];")), "{generated}");
    assert_eq!(generated.matches(&format!("const CSS: &[&str] = &[\"/_perk/assets/layout.{sheet}\"];")).count(), 2, "{generated}");
    assert_eq!(generated.matches(&format!("path: \"/_perk/assets/layout.{sheet}\"")).count(), 1, "one asset: {generated}");
    let home = generated.split("pub mod page_index").nth(1).unwrap();
    assert!(home.contains("Site"));
    assert!(!home.contains("id=\\\"blog\\\""));
}

#[test]
fn a_dynamic_segment_is_part_of_the_page_type() {
    let generated = compile_tree(
        "param",
        &[("blog/[slug].perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" let:data>\n<p>{slug} {data.title}</p>\n</DataSource>\n"), ("items/[type]/index.perk", "<p>{type}</p>\n")],
    )
    .unwrap();
    let generated = generated.rust;
    assert!(generated.contains("path: \"/blog/{slug}\", params: &[\"slug\"]"), "{generated}");
    assert!(generated.contains("pub struct Params"));
    assert!(generated.contains("pub slug: ::std::string::String"));
    assert!(generated.contains("let params = Params { slug: __input.param(\"slug\").to_owned() };"));
    // The resolver gets the parameter as an argument, with the query string.
    assert!(generated.contains("::perk::resolve(crate::sources::post, \"post\", ctx, args_post(__input, &params))"), "{generated}");
    assert!(generated.contains("path: \"/items/{type}\""));
    assert!(generated.contains("params.r#type"));
    // A page without sources has no data endpoint.
    assert!(generated.contains("path: \"/items/{type}\", params: &[\"type\"], prerender: false, render: page_items__type__index::render_boxed, data: None"), "{generated}");
}

#[test]
fn one_source_serves_fixed_and_dynamic_routes() {
    // Arguments arrive by name, so a source no longer has to sit on one
    // `[param]` everywhere it is imported.
    let tree = compile_tree(
        "mixed",
        &[
            ("index.perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" args={{ slug: \"home\" }} let:data><p>{data.title}</p></DataSource>\n"),
            ("blog/[slug].perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" let:data><p>{data.title}</p></DataSource>\n"),
            ("users/[id].perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" args={{ slug: id }} let:data><p>{data.title}</p></DataSource>\n"),
        ],
    )
    .unwrap();
    let home = tree.rust.split("pub mod page_index").nth(1).unwrap();
    assert!(home.contains("a.set(\"slug\", ::perk::arg_value(&::perk::js::Val::str(\"home\")));"), "{home}");
    let user = tree.rust.split("pub mod page_users").nth(1).unwrap();
    assert!(user.contains("a.set(\"slug\", ::perk::arg_value(&::perk::js::ToJs::to_js(&params.id)));"), "{user}");
}

#[test]
fn source_args_are_checked() {
    let state_on_server = "<script>\nimport { posts } from \"$sources\";\nlet page = $state(1);\n</script>\n<DataSource source={posts} load=\"server\" args={{ page }} let:data><p>{data.title}</p></DataSource>\n";
    let msg = compile_page(state_on_server, &OPTS).err().unwrap().render("p.perk", state_on_server);
    assert!(msg.contains("`page` is `$state`, and a `load=\"server\"` source is loaded once"), "{msg}");

    let from_data = "<script>\nimport { a, b } from \"$sources\";\n</script>\n<DataSource source={a} load=\"server\" let:x><DataSource source={b} load=\"server\" args={{ id: x.id }} let:data><p>{data.title}</p></DataSource></DataSource>\n";
    let msg = compile_page(from_data, &OPTS).err().unwrap().render("p.perk", from_data);
    assert!(msg.contains("`x` cannot be a source argument"), "{msg}");

    let twice = "<script>\nimport { a } from \"$sources\";\n</script>\n<DataSource source={a} load=\"server\" args={{ n: 1 }}><p>{data.t}</p></DataSource><DataSource source={a} load=\"server\" args={{ n: 2 }}><p>{data.t}</p></DataSource>\n";
    let msg = compile_page(twice, &OPTS).err().unwrap().render("p.perk", twice);
    assert!(msg.contains("`a` is loaded twice on this page with different `args`"), "{msg}");

    let same = "<script>\nimport { a } from \"$sources\";\n</script>\n<DataSource source={a} load=\"server\" args={{ n: 1 }}><p>{data.t}</p></DataSource><DataSource source={a} load=\"server\" args={{n:1}}><p>{data.u}</p></DataSource>\n";
    assert!(compile_page(same, &OPTS).is_ok());

    for (bad, want) in [("args={{ __only: 1 }}", "not an argument name"), ("args={{ n: 1, n: 2 }}", "given twice"), ("args=\"x\"", "`args` takes an object")] {
        let src = format!("<script>\nimport {{ a }} from \"$sources\";\n</script>\n<DataSource source={{a}} load=\"server\" {bad}><p>{{data.t}}</p></DataSource>\n");
        let msg = compile_page(&src, &OPTS).err().unwrap().render("p.perk", &src);
        assert!(msg.contains(want), "{bad}: {msg}");
    }
    let on_element = "<p title={{ a: 1 }}>x</p>";
    let msg = compile_page(on_element, &OPTS).err().unwrap().render("p.perk", on_element);
    assert!(msg.contains("only `<DataSource args>` takes one"), "{msg}");
}

#[test]
fn state_args_reload_a_client_source() {
    let src = "<script>\nimport { numbers } from \"$sources\";\nlet page = $state(1);\n</script>\n<button onclick={() => page = page + 1}>Next</button>\n<DataSource source={numbers} load=\"client\" args={{ page, size: 3 }} let:data><p>{data.total}</p></DataSource>\n";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("p.perk", src)));
    let js = p.js.unwrap();
    // The block depends on `page` and sends it; the fixed `size` stays on the server.
    assert!(js.contains("deps: [\"page\"], source: \"numbers\", bind: \"data\", args: (c) => { return { \"page\": $s.page }; }"), "{js}");
    assert!(!js.contains("size"), "{js}");
    assert!(p.rust.contains("a.set_default(\"page\", ::perk::arg_value(&::perk::js::Val::Num(1.0)));"), "{}", p.rust);
    assert!(p.rust.contains("a.set(\"size\", ::perk::arg_value(&::perk::js::Val::Num(3.0)));"), "{}", p.rust);
}

#[test]
fn projection_follows_loops_layouts_and_length() {
    let src = "<script>\nimport { feed } from \"$sources\";\n</script>\n<DataSource source={feed} load=\"server\" let:data>\n<h1>{data.ownerName}</h1>{#each data.posts as post}<p>{post.title} {post.tags.length}</p>{#each post.comments as c}<i>{c.authorName}</i>{/each}{/each}<b>{data.drafts.length}</b>{#each data.pins as pin}<hr>{/each}\n</DataSource>\n";
    let p = compile_page(src, &OPTS).unwrap();
    let data = p.rust.lines().find(|l| l.starts_with("static DATA_feed")).unwrap();
    assert_eq!(
        data,
        "static DATA_feed: ::perk::Shape = ::perk::Shape::Fields(&[\
         (\"drafts\", \"drafts\", ::perk::Shape::Fields(&[(\"length\", \"length\", ::perk::Shape::Whole)])), \
         (\"ownerName\", \"owner_name\", ::perk::Shape::Whole), \
         (\"pins\", \"pins\", ::perk::Shape::Fields(&[])), \
         (\"posts\", \"posts\", ::perk::Shape::Fields(&[\
         (\"comments\", \"comments\", ::perk::Shape::Fields(&[(\"authorName\", \"author_name\", ::perk::Shape::Whole)])), \
         (\"tags\", \"tags\", ::perk::Shape::Fields(&[(\"length\", \"length\", ::perk::Shape::Whole)])), \
         (\"title\", \"title\", ::perk::Shape::Whole)]))]);"
    );
    // Nothing here runs in the browser, so nothing is handed off inline.
    assert!(!p.rust.contains("static BROWSER_feed"));
}

#[test]
fn several_dynamic_segments_rest_and_optional_are_routes() {
    let tree = compile_tree(
        "many",
        &[
            ("work/[slug]/chapter/[id].perk", "<p>{slug} {id}</p>\n"),
            ("docs/[...path].perk", "<p>{path}</p>\n"),
            ("blog/[[slug]].perk", "<p>{slug}</p>\n"),
            ("index.perk", "<p>Home</p>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    assert!(r.contains("path: \"/work/{slug}/chapter/{id}\", params: &[\"slug\", \"id\"]"), "{r}");
    assert!(r.contains("pub slug: ::std::string::String"), "{r}");
    assert!(r.contains("pub id: ::std::string::String"), "{r}");
    assert!(r.contains("path: \"/docs/{*path}\", params: &[\"path\"]"), "{r}");
    assert!(r.contains("path: \"/blog/{slug}\", params: &[\"slug\"]"), "{r}");
    assert!(r.contains("optional: &[\"slug\"]"), "{r}");
}

#[test]
fn route_files_that_are_not_parameters_are_rejected() {
    let cases = [
        ("blog/[...slug]/edit.perk", "rest parameter has to be the last"),
        ("blog/[slug]/[slug].perk", "already a parameter"),
        ("blog/[slug-name].perk", "not a valid parameter name"),
        ("blog/[self].perk", "not a valid parameter name"),
        ("layout.perk", "`layout.perk` needs a `<slot>`"),
    ];
    for (file, needle) in cases {
        let err = compile_tree("bad", &[(file, "<p>No</p>\n"), ("index.perk", "<p>Home</p>\n")]).unwrap_err();
        assert!(err.contains(needle), "{file}: {err}");
    }

    let err = compile_tree("two-slots", &[("layout.perk", "<slot />\n<slot />\n")]).unwrap_err();
    assert!(err.contains("only one `<slot>`"), "{err}");

    let err = compile_tree("page-slot", &[("index.perk", "<slot />\n")]).unwrap_err();
    assert!(err.contains("`<slot>` belongs in `layout.perk` or a component"), "{err}");

    let err = compile_tree("dup", &[("blog/[slug].perk", "<p>A</p>\n"), ("blog/[slug]/index.perk", "<p>B</p>\n")]).unwrap_err();
    assert!(err.contains("both serve `/blog/{slug}`"), "{err}");

}

#[test]
fn prerender_is_inherited_from_layouts_and_dynamic_routes_take_it() {
    let module = |v: &str| format!("<script context=\"module\">\nexport const prerender = {v};\n</script>\n");
    let tree = compile_tree(
        "pre-inherit",
        &[
            ("docs/layout.perk", &format!("{}<slot />\n", module("true"))),
            ("docs/[slug].perk", "<p>{slug}</p>\n"),
            ("docs/live.perk", &format!("{}<p>Live</p>\n", module("false"))),
            ("index.perk", "<p>Home</p>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    assert!(r.contains("path: \"/docs/{slug}\", params: &[\"slug\"], prerender: true"), "{r}");
    assert!(r.contains("path: \"/docs/live\", params: &[], prerender: false"), "{r}");
    assert!(r.contains("path: \"/\", params: &[], prerender: false"), "{r}");
    // Each page's `Params` names its route, for `App::entries`.
    assert!(r.contains("const PATTERN: &'static str = \"/docs/{slug}\";"), "{r}");
    assert!(r.contains("vec![(\"slug\".into(), self.slug.clone())]"), "{r}");

    let err = compile_tree("pre-bad", &[("index.perk", &format!("{}<p>x</p>\n", module("yes")))]).unwrap_err();
    assert!(err.contains("`prerender` must be `true` or `false`"), "{err}");
}

#[test]
fn not_found_page_is_prerendered_and_not_a_route() {
    let tree = compile_tree("404", &[("layout.perk", "<header>Site</header>\n<slot />\n"), ("404.perk", "<title>Not found</title>\n<h1>Not found</h1>\n"), ("index.perk", "<p>Home</p>\n")]).unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    assert!(r.contains("not_found: Some(page_404::render_boxed)"), "{r}");
    assert!(!r.contains("path: \"/404\""), "{r}");
    let page = r.split("pub mod page_404").nth(1).unwrap();
    assert!(page.contains("Site") && page.contains("Not found"), "wrapped in the root layout: {page}");

    let err = compile_tree("404-nested", &[("docs/404.perk", "<p>x</p>\n")]).unwrap_err();
    assert!(err.contains("`404.perk` goes directly in `src/routes`"), "{err}");
    let err = compile_tree("404-dynamic", &[("404.perk", "<script context=\"module\">export const prerender = false;</script>\n<p>x</p>\n")]).unwrap_err();
    assert!(err.contains("always prerendered"), "{err}");
}

#[test]
fn error_page_is_not_a_route_and_reads_status_and_message() {
    let tree = compile_tree("err", &[("layout.perk", "<header>Site</header>\n<slot />\n"), ("error.perk", "<title>Error</title>\n<h1>{status}</h1>\n<p>{message}</p>\n"), ("index.perk", "<p>Home</p>\n")]).unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    assert!(r.contains("error_page: Some(page_error::render_boxed)"), "{r}");
    assert!(!r.contains("path: \"/error\""), "{r}");
    let page = r.split("pub mod page_error").nth(1).unwrap();
    assert!(page.contains("Site") && page.contains("__input.param(\"status\")") && page.contains("__input.param(\"message\")"), "{page}");

    let nested = compile_tree("err-nested", &[("docs/error.perk", "<p>{message}</p>"), ("docs/index.perk", "Page")]).unwrap();
    assert!(nested.rust.contains("error_pages: vec![page_docs_error::render_boxed]"));
    assert!(!nested.rust.contains("path: \"/docs/error\""));
    let err = compile_tree("err-pre", &[("error.perk", "<script context=\"module\">export const prerender = true;</script>\n<p>{status}</p>\n")]).unwrap_err();
    assert!(err.contains("rendered when an error happens"), "{err}");
}

#[test]
fn static_output_prerenders_everything_and_refuses_what_needs_a_server() {
    let cfg = "[build]\noutput = \"static\"\n";
    let tree = compile_files("static-ok", &[("index.perk", "<p>Home</p>\n"), ("blog/[slug].perk", "<p>{slug}</p>\n")], true, Some(cfg)).unwrap_or_else(|e| panic!("{e}"));
    assert!(tree.rust.contains("static_output: true"), "{}", tree.rust);
    assert!(!tree.rust.contains("prerender: false"), "{}", tree.rust);

    let err = compile_files(
        "static-bad",
        &[
            ("off.perk", "<script context=\"module\">export const prerender = false;</script>\n<p>x</p>\n"),
            ("client.perk", "<script>import { feed } from \"$sources\";</script>\n<DataSource source={feed} load=\"client\" let:data><p>{data.x}</p></DataSource>\n"),
            ("form.perk", "<form method=\"post\" action=\"/x\"><button>Go</button></form>\n"),
        ],
        true,
        Some(cfg),
    )
    .unwrap_err();
    assert!(err.contains("src/routes/off.perk: `prerender = false`"), "{err}");
    assert!(err.contains("src/routes/client.perk: `feed` loads with `load=\"client\"`"), "{err}");
    assert!(err.contains("src/routes/form.perk: a `<form method=\"post\">` needs a server"), "{err}");

    let err = compile_tree("prerender-form", &[("index.perk", "<script context=\"module\">export const prerender = true;</script>\n<form method=\"post\" action=\"/save\"><button>Save</button></form>\n")]).unwrap_err();
    assert!(err.contains("CSRF token that will not validate"), "{err}");
    assert!(err.contains("remove `prerender`, or remove the form"), "{err}");
    let err = compile_tree("404-form", &[("404.perk", "<form method=\"post\"><button>Save</button></form>\n")]).unwrap_err();
    assert!(err.contains("`404.perk` is always prerendered; remove the form"), "{err}");
    let err = compile_tree(
        "layout-prerender-form",
        &[("layout.perk", "<script context=\"module\">export const prerender = true;</script>\n<slot />\n"), ("index.perk", "<form method=\"post\"><button>Save</button></form>\n")],
    )
    .unwrap_err();
    assert!(err.contains("src/routes/index.perk") && err.contains("CSRF token that will not validate"), "{err}");
    let ok = compile_tree("request-form", &[("index.perk", "<form method=\"post\" action=\"/save\"><button>Save</button></form>\n")]).unwrap_or_else(|e| panic!("{e}"));
    assert!(ok.rust.contains("csrf_token"), "{}", ok.rust);
}

#[test]
fn public_files_are_embedded_and_must_not_clash() {
    let tree = compile_tree("public", &[("index.perk", "<p>Home</p>\n"), ("public/favicon.svg", "<svg/>"), ("public/.nojekyll", ""), ("public/img/a.png", "png"), ("public/.DS_Store", "x")]).unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    assert!(r.contains("::perk::PublicFile { path: \"/favicon.svg\", content_type: \"image/svg+xml\", body: include_bytes!("), "{r}");
    assert!(r.contains("path: \"/.nojekyll\""), "{r}");
    assert!(r.contains("path: \"/img/a.png\", content_type: \"image/png\""), "{r}");
    assert!(!r.contains("DS_Store"), "{r}");

    let err = compile_tree("public-clash", &[("about.perk", "<p>About</p>\n"), ("public/about", "x"), ("public/_perk/x.js", "x")]).unwrap_err();
    assert!(err.contains("public/about: the page `/about` has the same path"), "{err}");
    assert!(err.contains("public/_perk/x.js: `/_perk/` belongs to Perk"), "{err}");
}

#[test]
fn components_are_inlined_into_pages_and_layouts() {
    let built = compile_tree(
        "components",
        &[
            ("lib/Badge.perk", "<span class=\"badge\">{text}</span>\n"),
            (
                "lib/Card.perk",
                "<script>\nimport Badge from \"./Badge.perk\";\n</script>\n<section id={id} class=\"card\"><h2>{title}</h2><Badge text=\"new\" /><slot /></section>\n<style>\n.card { border: 1px solid #ccc; }\n</style>\n",
            ),
            (
                "lib/Header.perk",
                "<header id=\"app-header\">{label}</header>\n<style>\n#app-header { font-weight: 600; }\n</style>\n",
            ),
            (
                "lib/Ticks.perk",
                "<script>\nlet ticks = $state(0);\n</script>\n<button id=\"tick\" onclick={() => ticks = ticks + 1}>Tick</button>\n<output id=\"ticks\">{ticks}</output>\n{#if ticks >= 2}<p id=\"tick-msg\">ticked {ticks}</p>{/if}\n",
            ),
            (
                "layout.perk",
                "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header label=\"Site\" />\n<slot />\n",
            ),
            (
                "index.perk",
                "<script>\nimport Card from \"$lib/Card.perk\";\nimport Ticks from \"$lib/Ticks.perk\";\n</script>\n<title>Home</title>\n<Card id=\"intro\" title=\"Hello\"><p id=\"inside\">Body</p></Card>\n<Ticks />\n<style>\nh2 { color: rebeccapurple; }\n</style>\n",
            ),
        ],
    )
    .unwrap();
    let generated = &built.rust;
    assert!(generated.contains("path: \"/\""), "{generated}");
    assert!(!generated.contains("path: \"/header\"") && !generated.contains("path: \"/card\""), "components are not routes");
    let home = generated.split("pub mod page_index").nth(1).unwrap();
    let header = home.find("id=\\\"app-header\\\"").expect("layout component");
    let card = home.find("class=\\\"card\\\"").expect("page component");
    let inside = home.find("Body").unwrap();
    assert!(header < card && card < inside, "layout component, then the page's component, then its children");
    assert!(home.contains("new"), "a component can import another component");
    assert!(built.css.contains("#app-header") && built.css.contains(".card") && built.css.contains("rebeccapurple"), "component css, then the page's: {}", built.css);
    // The layout's component lives in the layout's sheet, linked first; within
    // the page's sheet, the component's rules come before the page's.
    let css_line = home.lines().find(|l| l.starts_with("const CSS")).unwrap();
    let layout_at = css_line.find("/_perk/assets/layout.").expect("layout sheet");
    let page_at = css_line.find("/_perk/assets/index.").expect("page sheet");
    assert!(layout_at < page_at, "the layout's sheet is linked first: {css_line}");
    let card_css = built.css.find(".card").unwrap();
    let page_css = built.css.find("rebeccapurple").unwrap();
    assert!(card_css < page_css, "page rules come last");
    assert!(built.js.contains("ticks") && built.js.contains("$s.ticks"), "component state is the page's state: {}", built.js);
    // Two uses share one declaration.
    let twice = compile_tree("twice", &[("lib/Ticks.perk", "<script>\nlet ticks = $state(0);\n</script>\n<output>{ticks}</output>\n"), ("index.perk", "<script>\nimport Ticks from \"$lib/Ticks.perk\";\n</script>\n<Ticks /><Ticks />\n")]).unwrap();
    assert!(twice.js.contains("\"ticks\":") && twice.js.contains("\"__ticks_1\":"), "each use has its own $state: {}", twice.js);
}

#[test]
fn component_mistakes_are_diagnosed() {
    let missing = compile_tree("missing", &[("index.perk", "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header />\n")]).unwrap_err();
    assert!(missing.contains("cannot read component"), "{missing}");

    let unknown = compile_tree("unknown", &[("index.perk", "<Card />\n")]).unwrap_err();
    assert!(unknown.contains("unknown component `<Card>`"), "{unknown}");

    let no_prop = compile_tree("no-prop", &[("lib/Header.perk", "<header>{label}</header>\n"), ("index.perk", "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header />\n")]).unwrap_err();
    assert!(no_prop.contains("needs a `label` prop"), "{no_prop}");

    let extra = compile_tree("extra", &[("lib/Header.perk", "<header>{label}</header>\n"), ("index.perk", "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header label=\"Hi\" extra=\"no\" />\n")]).unwrap_err();
    assert!(extra.contains("has no prop `extra`"), "{extra}");

    let children = compile_tree("children", &[("lib/Header.perk", "<header>{label}</header>\n"), ("index.perk", "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header label=\"Hi\"><p>No</p></Header>\n")]).unwrap_err();
    assert!(children.contains("has no `<slot>`"), "{children}");

    let cycle = compile_tree(
        "cycle",
        &[("lib/A.perk", "<script>\nimport B from \"./B.perk\";\n</script>\n<B />\n"), ("lib/B.perk", "<script>\nimport A from \"./A.perk\";\n</script>\n<A />\n"), ("index.perk", "<script>\nimport A from \"$lib/A.perk\";\n</script>\n<A />\n")],
    )
    .unwrap_err();
    assert!(cycle.contains("component cycle"), "{cycle}");

    let clash = compile_tree("clash", &[("lib/Ticks.perk", "<script>\nlet ticks = $state(0);\n</script>\n<p>{ticks}</p>\n"), ("index.perk", "<script>\nimport Ticks from \"$lib/Ticks.perk\";\nlet ticks = $state(1);\n</script>\n<Ticks />\n")])
        .unwrap_err();
    assert!(clash.contains("already declared"), "{clash}");

    let two_slots = compile_tree("two-comp-slots", &[("lib/Card.perk", "<slot />\n<slot />\n"), ("index.perk", "<script>\nimport Card from \"$lib/Card.perk\";\n</script>\n<Card />\n")]).unwrap_err();
    assert!(two_slots.contains("only one `<slot>`"), "{two_slots}");

    let twice_in_one = compile_tree("twice-import", &[("lib/Badge.perk", "<span>{text}</span>\n"), ("index.perk", "<script>\nimport Badge from \"$lib/Badge.perk\";\nimport Badge from \"$lib/Badge.perk\";\n</script>\n<Badge text=\"a\" />\n")]).unwrap_err();
    assert!(twice_in_one.contains("`Badge` is already imported"), "{twice_in_one}");

    let fields = compile_tree(
        "prop-fields",
        &[
            ("lib/Who.perk", "<p>{user.name}</p>\n<button onclick={() => save(user.name)}>Save</button>\n"),
            ("index.perk", "<script>\nimport { account } from \"$sources\";\nimport Who from \"$lib/Who.perk\";\n</script>\n<DataSource source={account} load=\"server\" let:data><Who user={data.author} /></DataSource>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(fields.rust.contains("author") && fields.rust.contains("name"), "{}" , fields.rust);
    let literal = compile_tree("prop-literal-field", &[("lib/Who.perk", "<p>{user.name}</p>\n"), ("index.perk", "<script>\nimport Who from \"$lib/Who.perk\";\n</script>\n<Who user=\"Ada\" />\n")]).unwrap_err();
    assert!(literal.contains("prop `user` has no fields"), "{literal}");
}

#[test]
fn a_layout_and_a_page_can_import_the_same_component() {
    let tree = compile_tree(
        "shared-import",
        &[
            ("lib/Badge.perk", "<script>\nlet n = $state(0);\n</script>\n<span>{text}{n}</span>\n"),
            ("layout.perk", "<script>\nimport Badge from \"$lib/Badge.perk\";\n</script>\n<Badge text=\"layout\" />\n<slot />\n"),
            ("index.perk", "<script>\nimport Badge from \"$lib/Badge.perk\";\nlet ready = $state(true);\n</script>\n<Badge text=\"page\" />\n<p>{ready}</p>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let home = tree.rust.split("pub mod page_index").nth(1).unwrap();
    assert!(home.contains("layout") && home.contains("page"), "{home}");
    assert!(tree.js.contains("\"n\":") && tree.js.contains("\"__n_1\":") && tree.js.contains("\"ready\":"), "each use keeps its own state: {}", tree.js);
}

#[test]
fn named_slots_place_children_and_layouts_stay_unnamed() {
    let tree = compile_tree(
        "named-slots",
        &[
            ("lib/Badge.perk", "<em>{text}</em>\n"),
            ("lib/Card.perk", "<section><h2><slot name=\"title\" /></h2><slot /></section>\n"),
            (
                "index.perk",
                "<script>\nimport Card from \"$lib/Card.perk\";\nimport Badge from \"$lib/Badge.perk\";\n</script>\n<Card><Badge slot=\"title\" text=\"Today\" /><p>Body</p></Card>\n",
            ),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let home = tree.rust.split("pub mod page_index").nth(1).unwrap();
    let h2 = home.find("h2").expect("heading");
    let title = home.find("Today").expect("title");
    let body = home.find("Body").expect("body");
    assert!(h2 < title && title < body, "{home}");
    assert!(!home.contains("slot="), "the slot attribute is not part of the html: {home}");

    let only = compile_tree(
        "named-only",
        &[("lib/Banner.perk", "<header><slot name=\"title\" /></header>\n"), ("index.perk", "<script>\nimport Banner from \"$lib/Banner.perk\";\n</script>\n<Banner><em slot=\"title\">Hi</em></Banner>\n")],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(only.rust.contains("Hi"), "{}", only.rust);

    let extra = compile_tree(
        "named-extra",
        &[("lib/Banner.perk", "<header><slot name=\"title\" /></header>\n"), ("index.perk", "<script>\nimport Banner from \"$lib/Banner.perk\";\n</script>\n<Banner><em slot=\"title\">Hi</em><p>No</p></Banner>\n")],
    )
    .unwrap_err();
    assert!(extra.contains("has no `<slot>` for its contents"), "{extra}");

    let missing = compile_tree(
        "named-missing",
        &[("lib/Banner.perk", "<header><slot name=\"title\" /></header>\n"), ("index.perk", "<script>\nimport Banner from \"$lib/Banner.perk\";\n</script>\n<Banner><em slot=\"missing\">Hi</em></Banner>\n")],
    )
    .unwrap_err();
    assert!(missing.contains("no `<slot name=\"missing\">`"), "{missing}");

    let dup = compile_tree("dup-slot", &[("lib/Card.perk", "<slot name=\"title\" />\n<slot name=\"title\" />\n"), ("index.perk", "<script>\nimport Card from \"$lib/Card.perk\";\n</script>\n<Card />\n")]).unwrap_err();
    assert!(dup.contains("already in this component"), "{dup}");

    let layout = compile_tree("layout-named", &[("layout.perk", "<slot name=\"title\" />\n")]).unwrap_err();
    assert!(layout.contains("named slots are for components"), "{layout}");
}

#[test]
fn a_component_source_reads_the_route_of_the_page_that_uses_it() {
    let generated = compile_tree(
        "comp-param",
        &[
            ("lib/PostTitle.perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" let:data><h1>{data.title}</h1></DataSource>\n"),
            ("index.perk", "<script>\nimport PostTitle from \"$lib/PostTitle.perk\";\n</script>\n<PostTitle />\n"),
            ("blog/[slug].perk", "<script>\nimport PostTitle from \"$lib/PostTitle.perk\";\n</script>\n<PostTitle />\n"),
        ],
    )
    .unwrap();
    let blog = generated.rust.split("pub mod page_blog").nth(1).unwrap();
    assert!(blog.contains("::perk::resolve(crate::sources::post, \"post\", ctx, args_post(__input, &params))"), "{blog}");
    assert!(blog.contains("static DATA_post: ::perk::Shape = ::perk::Shape::Fields(&[(\"title\", \"title\", ::perk::Shape::Whole)]);"), "a component's reads count: {blog}");

    // A prop can feed a component's source arguments.
    let generated = compile_tree(
        "comp-prop-arg",
        &[
            ("lib/Post.perk", "<script>\nimport { post } from \"$sources\";\n</script>\n<DataSource source={post} load=\"server\" args={{ slug: which }} let:data><h1>{data.title}</h1></DataSource>\n"),
            ("index.perk", "<script>\nimport Post from \"$lib/Post.perk\";\n</script>\n<Post which=\"intro\" />\n"),
        ],
    )
    .unwrap();
    assert!(generated.rust.contains("a.set(\"slug\", ::perk::arg_value(&::perk::js::Val::str(\"intro\")));"), "{}", generated.rust);
}

fn scope_ids(rust: &str) -> Vec<String> {
    let needle = "data-perk=\\\"";
    let mut out = Vec::new();
    let mut rest = rust;
    while let Some(at) = rest.find(needle) {
        let start = at + needle.len();
        let end = rest[start..].find('\\').unwrap();
        out.push(rest[start..start + end].to_owned());
        rest = &rest[start + end..];
    }
    out
}

#[test]
fn scoped_selectors_stay_on_their_file_and_globals_do_not() {
    let built = compile_tree(
        "scoped",
        &[
            ("lib/Chip.perk", "<span id={id} class=\"copy\">Chip</span>\n<span class=\"banner\">Wide</span>\n<style>\n.copy { color: #063; }\n</style>\n"),
            (
                "index.perk",
                "<script>\nimport Chip from \"$lib/Chip.perk\";\n</script>\n<p id=\"page-copy\" class=\"copy\">Page</p>\n<p id=\"page-banner\" class=\"banner\">Banner</p>\n<Chip id=\"outer\" />\n<style>\n.copy { color: #036; }\n:global(.banner) { font-weight: 700; }\n</style>\n",
            ),
        ],
    )
    .unwrap();
    let ids = scope_ids(&built.rust);
    assert!(ids.len() >= 2, "page and chip are both marked: {ids:?}\n{}", built.rust);
    let page = ids[0].clone();
    let chip = ids.iter().find(|id| *id != &page).expect("chip has its own scope").clone();
    assert!(built.css.contains(&format!(".copy[data-perk=\"{page}\"]")), "{}", built.css);
    assert!(built.css.contains(&format!(".copy[data-perk=\"{chip}\"]")), "{}", built.css);
    assert!(built.css.contains(".banner { font-weight: 700; }"), "global rule: {}", built.css);
    assert!(!built.css.contains(".banner[data-perk"), "{}", built.css);
    // The page's banner element is marked with the page scope, so only the
    // unscoped rule can style it and the chip's banner together.
    assert!(built.rust.contains(&format!("data-perk=\\\"{page}\\\"")), "{}", built.rust);
    assert!(built.rust.contains(&format!("data-perk=\\\"{chip}\\\"")), "{}", built.rust);
    assert_ne!(page, chip);
}

#[test]
fn a_global_style_block_is_not_scoped() {
    let built = compile_tree(
        "global-block",
        &[
            ("lib/Chip.perk", "<span class=\"copy\">Chip</span>\n<style>\n.copy { color: #063; }\n</style>\n"),
            ("index.perk", "<script>\nimport Chip from \"$lib/Chip.perk\";\n</script>\n<h1 class=\"copy\">Hi</h1>\n<Chip />\n<style global>\nh1 { color: red; }\n</style>\n"),
        ],
    )
    .unwrap();
    assert!(built.css.contains("h1 { color: red; }"), "{}", built.css);
    assert!(!built.css.contains("h1[data-perk"), "{}", built.css);
    assert!(built.css.contains(".copy[data-perk=\""), "the component stays scoped: {}", built.css);
    assert!(built.rust.contains("<h1 class=\\\"copy\\\">"), "the page element is unmarked: {}", built.rust);
    assert!(!built.rust.contains("<h1 data-perk"), "{}", built.rust);
    assert!(built.rust.contains("data-perk=\\\""), "the chip element is marked: {}", built.rust);
}

#[test]
fn perk_toml_turns_scoping_off() {
    let files = [("index.perk", "<p class=\"copy\">Hi</p>\n<style>\n.copy { color: red; }\n</style>\n")];
    let on = compile_tree("scope-on", &files).unwrap();
    assert!(on.css.contains(".copy[data-perk=\""), "{}", on.css);
    assert!(!scope_ids(&on.rust).is_empty(), "{}", on.rust);

    let off = compile_files("scope-off", &files, true, Some("css_scope = false\n")).unwrap();
    assert!(off.css.contains(".copy { color: red; }"), "{}", off.css);
    assert!(!off.css.contains("data-perk"), "{}", off.css);
    assert!(scope_ids(&off.rust).is_empty(), "no scope attribute: {}", off.rust);

    let off = compile_files("scope-off-build", &files, true, Some("[build]\ncss_scope = false\n")).unwrap();
    assert!(!off.css.contains("data-perk"), "{}", off.css);
}

#[test]
fn tailwind_without_a_cli_explains_how_to_install_it() {
    let dir = std::env::temp_dir().join(format!("perk-tailwind-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tw = Tailwind { cli: Some(dir.join("no-such-tailwindcss")), input: None, minify: true };
    let err = tw.run(&dir).unwrap_err();
    assert!(err.contains("running"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn html_block_writes_server_data_unescaped() {
    let src = "<script>import { post } from \"$sources\";</script>\n<DataSource source={post} load=\"server\" let:data>\n<article>{@html data.body}</article>\n{#each data.notes as n}{@html n.html}{/each}\n</DataSource>";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("post.perk", src)));
    assert!(p.rust.contains("::perk::js::raw(&mut out, &::perk::js::ToJs::to_js(&v_data.body))"), "{}", p.rust);
    assert!(p.rust.contains("::perk::js::raw(&mut out, &::perk::js::ToJs::to_js(&v_n.html))"), "{}", p.rust);
    assert!(p.js.is_none());
}

#[test]
fn html_block_rejects_what_the_server_does_not_own() {
    let cases = [
        ("<script>let x = $state(\"<b>\");</script>\n{@html x}", "cannot write `$state`"),
        ("<script>import { post } from \"$sources\";</script>\n<DataSource source={post} load=\"client\" let:data>{@html data.body}</DataSource>", "region the browser renders"),
        ("<script>import { post } from \"$sources\";\nlet open = $state(false);</script>\n<DataSource source={post} load=\"server\" let:data>{#if open}{@html data.body}{/if}</DataSource>", "region the browser renders"),
        ("{@html \"<b>\"}", "takes a field"),
        ("{@html}", "needs a value"),
        ("{@html nope}", "`nope` is not defined here"),
    ];
    for (src, want) in cases {
        let d = compile_page(src, &OPTS).err().unwrap_or_else(|| panic!("must fail: {src}"));
        let msg = d.render("p.perk", src);
        assert!(msg.contains(want), "{src}\n{msg}");
    }
}

#[test]
fn html_block_rejects_a_route_parameter() {
    let err = compile_tree("raw-param", &[("blog/[slug].perk", "<p>{@html slug}</p>\n")]).err().expect("must fail");
    assert!(err.contains("cannot write the route parameter `slug`"), "{err}");
}

#[test]
fn title_reads_data_inside_a_data_source() {
    let src = "<script>import { post } from \"$sources\";</script>\n<title>Fallback</title>\n<DataSource source={post} load=\"server\" let:data>\n<title>Post: {data.title}</title>\n<h1>{data.title}</h1>\n</DataSource>";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("post.perk", src)));
    // Neither title lands in the body, and the expression is kept.
    assert!(!p.rust.contains("<title"), "{}", p.rust);
    assert!(p.rust.contains("out.push_str(\"Post: \");\n::perk::js::text(&mut out, &::perk::js::ToJs::to_js(&v_data.title));\n__head.title(0, None, out);"), "{}", p.rust);
    assert!(p.rust.contains("document_with(&__head"), "{}", p.rust);
}

#[test]
fn head_blocks_are_keyed_and_unscoped() {
    let src = "<head>\n  <meta name=\"description\" content={data.summary}>\n  <link rel=\"canonical\" href=\"/x\">\n  <link rel=\"preconnect\" href=\"https://a\">\n  <meta key=\"og\" property=\"og:title\" content=\"X\">\n  <script>window.x = {a: 1}</script>\n</head>\n<html lang=\"fr\" />\n<body class=\"docs\" />\n<p>Hi</p>\n";
    let src = format!("<script>import {{ post }} from \"$sources\";</script>\n<DataSource source={{post}} load=\"server\" let:data>{src}</DataSource>\n<style>p {{ color: red; }}</style>");
    let p = compile_page(&src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("p.perk", &src)));
    let r = &p.rust;
    assert!(r.contains("__head.push(0, Some(\"meta:name:description\"), out);"), "{r}");
    assert!(r.contains("__head.push(0, Some(\"link:canonical\"), out);"), "{r}");
    assert!(r.contains("__head.push(0, None, out);"), "{r}");
    assert!(r.contains("__head.push(0, Some(\"key:og\"), out);"), "{r}");
    // The script is passed through: braces are text, not an expression.
    assert!(r.contains("window.x = {a: 1}"), "{r}");
    assert!(r.contains("__head.html_attr(0, \"lang\", out);"), "{r}");
    assert!(r.contains("__head.body_attr(0, \"class\", out);"), "{r}");
    // Head elements get no scope attribute; the paragraph does.
    let head_part = &r[..r.find("<p").unwrap()];
    assert!(!head_part.contains("data-perk"), "{r}");
    assert!(!r.contains("key=\\\"og\\\""), "the key attribute is not written: {r}");
}

#[test]
fn svg_title_stays_in_the_drawing() {
    let src = "<svg viewBox=\"0 0 1 1\"><title>Logo</title></svg>";
    let p = compile_page(src, &OPTS).unwrap();
    assert!(p.rust.contains("<title>Logo</title>"), "{}", p.rust);
    assert!(!p.rust.contains("__head.title"), "{}", p.rust);
}

#[test]
fn head_mistakes_are_diagnosed() {
    let cases = [
        ("<title><b>Bold</b></title>", "`<title>` holds text and `{…}` only"),
        ("<head><div>x</div></head>", "`<div>` cannot go in `<head>`"),
        ("<head>text</head>", "holds elements, not text"),
        ("<head><style>p{}</style></head>", "`<style>` cannot go in `<head>`"),
        ("<head><head></head></head>", "cannot go inside another `<head>`"),
        ("<html lang=\"en\"><p>x</p></html>", "takes attributes only"),
        ("<script>let open = $state(false);</script>\n{#if open}<title>Open</title>{/if}", "cannot appear inside a region the browser renders"),
        ("<script>let t = $state(\"a\");</script>\n<title>{t}</title>", "written once, by the server"),
        ("<title template=\"Site\">Home</title>", "holds `%s`"),
    ];
    for (src, want) in cases {
        let d = compile_page(src, &OPTS).err().unwrap_or_else(|| panic!("must fail: {src}"));
        let msg = d.render("p.perk", src);
        assert!(msg.contains(want), "{src}\n{msg}");
    }
}

#[test]
fn a_component_can_add_head_tags() {
    let generated = compile_tree(
        "head-component",
        &[
            ("layout.perk", "<script>\nimport Seo from \"$lib/Seo.perk\";\n</script>\n<title template=\"%s · Site\">Site</title>\n<slot />\n<Seo text=\"layout\" />\n"),
            ("index.perk", "<title>Home</title>\n<p>Home</p>\n"),
            ("lib/Seo.perk", "<head><meta name=\"description\" content={text}></head>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let home = generated.rust.split("pub mod page_index").nth(1).unwrap();
    assert!(home.contains("__head.title(0, Some(\"%s · Site\"), out);"), "{home}");
    assert!(home.contains("__head.title(1, None, out);"), "{home}");
    assert!(home.contains("__head.push(0, Some(\"meta:name:description\"), out);"), "{home}");
}

#[test]
fn stylesheets_link_app_then_layouts_then_page() {
    let tree = compile_tree(
        "sheets",
        &[
            ("src/app.css", "body { margin: 0; }\n"),
            ("layout.perk", "<script>\nimport Nav from \"$lib/Nav.perk\";\n</script>\n<Nav />\n<slot />\n<style>header { color: red; }</style>\n"),
            ("docs/layout.perk", "<aside>Docs</aside>\n<slot />\n<style>aside { float: left; }</style>\n"),
            ("docs/a.perk", "<p>A</p>\n<style>p { color: blue; }</style>\n"),
            ("docs/b.perk", "<p>B</p>\n"),
            ("lib/Nav.perk", "<nav>Nav</nav>\n<style>nav { display: flex; }</style>\n"),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let r = &tree.rust;
    let a = r.split("pub mod page_docs_a").nth(1).unwrap();
    let css_line = a.lines().find(|l| l.starts_with("const CSS")).unwrap();
    let order: Vec<&str> = css_line.split("/_perk/assets/").skip(1).map(|u| u.split('.').next().unwrap()).collect();
    assert_eq!(order, ["app", "layout", "docs_layout", "docs_a"], "{css_line}");
    let b = r.split("pub mod page_docs_b").nth(1).unwrap();
    let b_line = b.lines().find(|l| l.starts_with("const CSS")).unwrap();
    assert!(css_line.starts_with(b_line.trim_end_matches("];")), "b shares a's first three sheets: {b_line}");
    // The layout's sheet holds the component it imports; the page's does not.
    assert!(tree.css.contains("nav[data-perk="), "{}", tree.css);
    assert_eq!(tree.css.matches("display: flex").count(), 1, "{}", tree.css);
    // app.css is not scoped.
    assert!(tree.css.contains("body { margin: 0; }"), "{}", tree.css);
}

#[test]
fn a_route_can_have_a_web_view_and_a_native_screen() {
    let tree = compile_tree(
        "clients",
        &[
            (
                "work.perk",
                "<script>\nimport { work } from \"$sources\";\n</script>\n<DataSource source={work} load=\"server\" let:data>\n<h1>{data.title}</h1><p>{data.critique}</p>\n</DataSource>\n<a href=\"/queue\">queue</a>\n",
            ),
            (
                "work.native.perk",
                "<script>\nimport { work } from \"$sources\";\nlet sort = $state(\"new\");\n</script>\n<Screen>\n<DataSource source={work} load=\"server\" let:data><Text>{data.title}</Text></DataSource>\n<Button onclick={() => sort = \"title\"}>Sort</Button>\n</Screen>\n<style>\nScreen { padding: 16; }\n</style>\n",
            ),
            ("queue.perk", "<p>Queue</p>\n<a href=\"/work\">work</a>\n"),
            ("reader.native.perk", "<Screen><Text>Reader</Text></Screen>\n"),
            (
                "shelf.native.perk",
                "<script>\nimport { chapters } from \"$sources\";\nlet sort = $state(\"new\");\n</script>\n<Screen>\n<DataSource source={chapters} load=\"client\" args={{ sort }} let:data>\n{#each data.items as chapter}<Text>{chapter.title}</Text>{/each}\n</DataSource>\n</Screen>\n",
            ),
        ],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let rust = &tree.rust;
    let web = rust.split("pub mod page_work").nth(1).expect("web module");
    let native = rust.split("pub mod native_work").nth(1).unwrap().split("pub mod").next().unwrap();
    assert!(web.contains("(\"title\", \"title\", ::perk::Shape::Whole)"), "{web}");
    assert!(web.contains("(\"critique\", \"critique\", ::perk::Shape::Whole)"), "{web}");
    assert!(native.contains("(\"title\", \"title\", ::perk::Shape::Whole)"), "{native}");
    assert!(!native.contains("critique"), "the phone projection is the fields that screen reads:\n{native}");
    assert!(native.contains("pub const DOCUMENT: &str"), "{native}");
    assert!(native.contains("pub struct State"), "{native}");
    assert!(native.contains("::perk::js::Val::str(\"new\")"), "{native}");
    assert!(native.contains(r#"\"widget\":\"Screen\""#), "{native}");
    assert!(native.contains(r#"{\"v\":1,\"state\":{\"sort\":{\"lit\":\"new\"}},\"style\":[{\"widget\":\"Screen\",\"class\":null,\"decls\":{\"padding\":[16,16,16,16]}}]"#), "{native}");
    assert!(rust.contains("path: \"/work\"") && rust.contains("native_data: Some(native_work::data_boxed)"), "{rust}");
    assert!(rust.contains("path: \"/queue\"") && rust.contains("native_data: None"), "{rust}");
    assert!(!rust.contains("::perk::Route { path: \"/reader\""), "a native-only screen is not an HTML route:\n{rust}");
    assert!(!rust.contains("pub mod page_reader"), "{rust}");
    assert!(rust.contains("::perk::Screen { path: \"/reader\""));
    assert!(rust.contains("::perk::Screen { path: \"/work\""));
    assert!(rust.contains("::perk::NativeData { path: \"/shelf\""));
    assert!(!rust.contains("::perk::NativeData { path: \"/work\""));
    let shelf = rust.split("pub mod native_shelf").nth(1).unwrap().split("pub mod").next().unwrap();
    assert!(shelf.contains("const SOURCES: &[&str] = &[\"chapters\"]"), "{shelf}");
    assert!(shelf.contains("const SERVER_SOURCES: &[&str] = &[]"), "{shelf}");
    // The web module still ships HTML. The native module does not.
    assert!(web.contains("pub async fn render"));
    assert!(!native.contains("fn render"));
}

#[test]
fn native_views_reject_what_the_phone_cannot_run() {
    let cases = [
        ("<script>\nlet n = $state(1);\nfunction go() { window.alert(n); }\n</script>\n<Screen><Text>{n}</Text></Screen>\n", "can only assign"),
        (r#"<Screen><Button refresh="typo">Reload</Button></Screen>"#, "no DataSource named typo"),
        (r#"<Screen><Button command="/save" result="missing">Save</Button></Screen>"#, "writable $state"),
        (r#"<Screen><Button command="https://other.test/save">Save</Button></Screen>"#, "literal local path"),
        (r#"<Screen><TextField initial="test" record="1" /></Screen>"#, "bind:value"),
        (r#"<Screen><DataSource source={books} poll="0" load="client" let:data></DataSource></Screen>"#, "poll must"),
        ("<Screen><h1>No</h1></Screen>\n", "not a native widget"),
        ("<script>\nlet sort = $state(\"new\");\n</script>\n<Button onclick={() => formatDate(sort)}>x</Button>\n", "can only assign `$state`"),
    ];
    for (i, (src, want)) in cases.iter().enumerate() {
        let err = compile_tree(&format!("native-bad-{i}"), &[("index.native.perk", *src)]).unwrap_err();
        assert!(err.contains(want), "{src}\n{err}");
    }
    let web_widget = compile_tree("web-widget", &[("index.perk", "<Screen>Hi</Screen>\n")]).unwrap_err();
    assert!(web_widget.contains("unknown component"), "{web_widget}");
    let web_import = compile_tree("web-import", &[("index.perk", "<script>\nimport Row from \"$lib/Row.native.perk\";\n</script>\n<p>Hi</p>\n"), ("lib/Row.native.perk", "<Row><slot /></Row>\n")]).unwrap_err();
    assert!(web_import.contains("native component"), "{web_import}");
    let native_import = compile_tree("native-import", &[("index.native.perk", "<script>\nimport Header from \"$lib/Header.perk\";\n</script>\n<Header />\n"), ("lib/Header.perk", "<p>Hi</p>\n")]).unwrap_err();
    assert!(native_import.contains("web component"), "{native_import}");

    let web_only = compile_tree("link-to-web", &[("queue.perk", "<p>Queue</p>\n"), ("reader.native.perk", "<Screen><Row href=\"/queue\"><Text>Queue</Text></Row></Screen>\n")]).unwrap_err();
    assert!(web_only.contains("web page and has no native screen"), "{web_only}");
    let native_only = compile_tree("link-to-native", &[("work.perk", "<a href=\"/reader\">Reader</a>\n"), ("reader.native.perk", "<Screen><Text>Reader</Text></Screen>\n")]).unwrap_err();
    assert!(native_only.contains("native screen and has no web page"), "{native_only}");
    // A route that exists on both clients can be linked from either.
    compile_tree("link-both", &[("work.perk", "<a href=\"/work\">Work</a>\n"), ("work.native.perk", "<Screen><Row href=\"/work\"><Text>Work</Text></Row></Screen>\n")]).unwrap();
}

#[test]
fn state_lists_objects_keys_and_component_instances() {
    let src = "<script>\nlet items = $state([{ id: \"a\", name: \"Ada\" }]);\nlet user = $state({ name: \"Bea\" });\n</script>\n<p>{user.name}</p>\n{#each items as item (item.id)}<input name=\"n\" value={item.name} />{/each}\n<button onclick={() => reload(\"feed\")}>Refresh</button>\n";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("s.perk", src)));
    let js = p.js.expect("state and a handler produce a module");
    assert!(p.rust.contains("Val::List") && p.rust.contains("Val::Obj"), "{}", p.rust);
    assert!(p.rust.contains(".get(\"name\")"), "{}", p.rust);
    assert!(js.contains("data-perk-key"), "{js}");
    assert!(js.contains("__perkReload"), "{js}");

    let built = compile_tree(
        "inst",
        &[
            ("lib/Greet.perk", "<script>\nlet label = \"Hello\";\nlet n = $state(0);\n</script>\n<button onclick={() => n = n + 1}>{label}</button>\n"),
            ("index.perk", "<script>\nimport Greet from \"$lib/Greet.perk\";\nlet saved = $state(0);\n</script>\n<Greet /><Greet onclick={() => saved = saved + 1} />\n"),
        ],
    )
    .unwrap();
    assert!(built.rust.contains("Hello"), "a default prop fills an omitted attribute: {}", built.rust);
    assert!(built.js.contains("\"n\":") && built.js.contains("\"__n_1\":"), "the second tag has its own state: {}", built.js);
    assert!(built.rust.contains("data-perk-on"), "an event on the tag reaches the root element: {}", built.rust);
}

#[test]
fn navigate_loads_the_client_router_and_packages_need_a_bundle() {
    let src = "<script context=\"module\">export const navigate = true;</script>\n<main data-perk-outlet><a href=\"/next\">Next</a></main>\n";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("n.perk", src)));
    let js = p.js.expect("navigate ships a module");
    assert!(js.contains("startNav()"), "{js}");
    assert!(!crate::needs_browser_bundle(&js));
    assert!(crate::needs_browser_bundle("import { loadStripe } from \"@stripe/stripe-js\";\n"));
    assert!(crate::needs_browser_bundle("import { chart } from \"./chart.ts\";\n"));
    assert!(crate::needs_browser_bundle("import{fn}from'./helpers.ts'"));
    assert!(!crate::needs_browser_bundle("// import something from 'unused'"));
    assert!(!crate::needs_browser_bundle("import { state } from \"./runtime.js\";\n"));
}

#[test]
fn form_feedback_and_values_are_server_fields() {
    let src = "<form method=\"post\" action=\"/save\"><input name=\"name\" value={values.name} />{#if feedback.name}<p>{feedback.name}</p>{/if}</form>\n";
    let p = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.render("f.perk", src)));
    assert!(p.rust.contains("ctx.form_field(\"value\", \"name\")"), "{}", p.rust);
    assert!(p.rust.contains("ctx.form_field(\"error\", \"name\")"), "{}", p.rust);
}

#[test]
fn markdown_files_are_pages_wrapped_by_the_layout() {
    let tree = compile_tree(
        "md-page",
        &[
            ("docs/layout.perk", "<p id=\"shell\">{page.title}</p>\n<slot />\n"),
            ("docs/hello.md", "---\ntitle: Hello\ndescription: A page\norder: 2\n---\n\nA paragraph.\n\n## Section\n"),
            ("docs/earlier.md", "---\ntitle: Earlier\norder: 1\n---\n\nFirst.\n"),
            ("docs/index.perk", "<p>{pages.length}</p>\n"),
        ],
    )
    .unwrap();
    assert!(tree.rust.contains("path: \"/docs/hello\""), "{}", tree.rust);
    assert!(tree.rust.contains("path: \"/docs/earlier\""), "{}", tree.rust);
    assert!(tree.rust.contains("path: \"/docs\""), "{}", tree.rust);
    assert!(tree.rust.contains("<p>A paragraph.</p>"), "{}", tree.rust);
    assert!(tree.rust.contains("id=\\\"section\\\""), "{}", tree.rust);
    assert!(tree.rust.contains("title: \"Hello\""), "{}", tree.rust);
    assert!(tree.rust.contains("prev_title: \"Earlier\""), "{}", tree.rust);
    assert!(tree.rust.contains("url: \"/docs/hello/\""), "{}", tree.rust);
    assert!(tree.rust.contains("MARKDOWN_SAMPLES"), "{}", tree.rust);

    let missing = compile_tree("md-title", &[("note.md", "No front matter\n")]).unwrap_err();
    assert!(missing.contains("missing front matter"), "{missing}");
    let dynamic = compile_tree("md-param", &[("docs/[slug].md", "---\ntitle: X\n---\n\nHi\n")]).unwrap_err();
    assert!(dynamic.contains("static page"), "{dynamic}");
    let both = compile_tree("md-both", &[("guide.md", "---\ntitle: G\n---\n\nHi\n"), ("guide.perk", "<p>Hi</p>\n")]).unwrap_err();
    assert!(both.contains("both serve"), "{both}");
}

const NATIVE_TODOS: &str = r#"<script>
  import { list } from "$sources";
  let draft = $state("");
</script>

<Screen title="Todos">
  <DataSource source={list} load="server" let:data>
    <Row>
      <TextField value={draft} oninput={(text) => draft = text} placeholder="What needs doing?" kind="text" label="New task" />
      <Button action="/add" fields={{ text: draft, show: data.show }} disabled={draft === ""}>Add</Button>
    </Row>
    <List>
      {#each data.items as item (item.id)}
        <Row>
          <Button action="/toggle" fields={{ id: item.id }} label={item.toggleLabel}>✓</Button>
          <Text class={item.textClass}>{item.text}</Text>
        </Row>
      {/each}
    </List>
    <Text class="count">
      {data.leftLabel} &amp; counting
    </Text>
  </DataSource>
</Screen>

<style>
  /* One rule per widget, or per widget and class. */
  Screen { padding: 16 24; gap: 12; }
  Row { gap: 8; align: center; }
  Text.done { decoration: strikethrough; color: secondary; }
  Text.count { role: caption; color: accent; color: secondary; }
  TextField { grow: 1; }
</style>
"#;

#[test]
fn a_native_screen_takes_typing_and_posts_fields() {
    let tree = compile_tree("native-todos", &[("index.native.perk", NATIVE_TODOS)]).unwrap_or_else(|e| panic!("{e}"));
    let s = &tree.screens;
    // One file holds every screen, with the schema version first.
    assert!(s.starts_with(r#"{"v":1,"screens":[{"path":"/","params":[],"optional":[],"document":{"v":1,"state":{"draft":{"lit":""}}"#), "{s}");
    assert!(s.trim_end().ends_with(r#""not_found":null}"#), "{s}");
    // `(text) => draft = text`: the handler names the value the event passes.
    assert!(s.contains(r#""on":{"input":{"set":"draft","op":"=","expr":{"path":["text"]},"param":"text"}}"#), "{s}");
    // `fields` keep their written order, beside the action they are posted to.
    assert!(s.contains(r#""attrs":{"action":{"lit":"/add"},"disabled":{"op":"===","left":{"path":["draft"]},"right":{"lit":""}}},"on":{},"fields":[{"name":"text","value":{"path":["draft"]}},{"name":"show","value":{"path":["data","show"]}}]"#), "{s}");
    assert!(s.contains(r#""fields":[{"name":"id","value":{"path":["item","id"]}}]"#), "{s}");
    // A keyed loop carries its key, and a class can be computed.
    assert!(s.contains(r#"{"each":{"path":["data","items"]},"item":"item","index":null,"key":{"path":["item","id"]},"body":"#), "{s}");
    assert!(s.contains(r#"{"widget":"Text","attrs":{"class":{"path":["item","textClass"]}}"#), "{s}");
    // Styles are parsed: padding is four sides, and a property written twice keeps the last.
    assert!(s.contains(r#"{"widget":"Screen","class":null,"decls":{"padding":[16,24,16,24],"gap":12}}"#), "{s}");
    assert!(s.contains(r#"{"widget":"Text","class":"count","decls":{"role":"caption","color":"secondary"}}"#), "{s}");
    // Layout whitespace collapses and character references are resolved.
    assert!(s.contains(r#"{"text":" & counting "}"#), "{s}");
    assert!(!s.contains("\\n"), "{s}");
    // The server sends every field the screen reads or posts, and no other.
    let native = tree.rust.split("pub mod native_index").nth(1).unwrap();
    for field in ["show", "leftLabel", "items", "id", "text", "textClass", "toggleLabel"] {
        assert!(native.contains(&format!("(\"{field}\",")), "{field} is missing from the projection:\n{native}");
    }
    assert!(native.contains(r#"pub const DOCUMENT: &str = "{\"v\":1,"#), "{native}");

    // The not-found screen ships too.
    let with_404 = compile_tree("native-404", &[("index.native.perk", "<Screen><Text>Home</Text></Screen>\n"), ("404.native.perk", "<Screen title=\"Not found\"><Text>Nothing here.</Text></Screen>\n")]).unwrap_or_else(|e| panic!("{e}"));
    assert!(with_404.screens.contains(r#""not_found":{"v":1,"state":{},"style":[],"tree":[{"widget":"Screen","attrs":{"title":{"lit":"Not found"}}"#), "{}", with_404.screens);
    // A web-only app still writes the file, with no screens in it.
    let web = compile_tree("native-none", &[("index.perk", "<p>Hi</p>\n")]).unwrap();
    assert_eq!(web.screens.trim_end(), r#"{"v":1,"screens":[],"not_found":null}"#);
}

#[test]
fn native_actions_check_types_capture_results_and_defer_closed_reads() {
    let src = r#"<script>
      import { details } from "$sources"
      let open = $state(false)
      let draft = $state("")
      async function save(value: string) {
        const reply = await $command("/note", {value}, "id:string")
        if (reply.status === "success" && value === draft) open = false
      }
    </script>
    <Screen confirmLeave={open}>
      <Sheet title="Note" bind:open={open} confirmLeave={draft !== ""}>
        <DataSource source={details} load="server" let:d><Text>{d.title}</Text></DataSource>
        <TextField bind:value={draft} onsubmit={() => save(draft)} />
        <Button onclick={() => save(draft)}>Save</Button>
      </Sheet>
    </Screen>"#;
    let tree = compile_tree("native-action", &[("index.native.perk", src)]).unwrap();
    assert!(tree.screens.contains(r#""resultType":{"id":"string"}"#));
    assert_eq!(tree.screens.matches(r#""run":"save""#).count(), 2);
    assert!(tree.screens.contains(r#""load":"client""#));
    for (before, after, error) in [
        ("save(draft)", "save(false)", "expected string"),
        ("/note", "//elsewhere", "invalid native operation target"),
        ("id:string", "id:unknown", "unknown NativeView type"),
        ("value: string", "value", "expected :"),
    ] {
        let bad = src.replace(before, after);
        let err = compile_tree("native-invalid-action", &[("index.native.perk", &bad)]).unwrap_err();
        assert!(err.contains(error), "{err}");
    }
}

#[test]
fn a_native_handler_can_read_a_loop_item() {
    // On the web a handler cannot see an item the server rendered. A phone
    // holds the screen's data, so it can.
    let src = "<script>\nimport { list } from \"$sources\";\nlet picked = $state(\"\");\n</script>\n<Screen>\n<DataSource source={list} load=\"server\" let:data>\n{#each data.items as item}<Button onclick={() => picked = item.id}>{item.text}</Button>{/each}\n{#each data.items as item}{#if picked === item.id}<Text>{item.text}</Text>{/if}{/each}\n</DataSource>\n</Screen>\n";
    let tree = compile_tree("native-loop-handler", &[("index.native.perk", src)]).unwrap_or_else(|e| panic!("{e}"));
    assert!(tree.screens.contains(r#""on":{"click":{"set":"picked","op":"=","expr":{"path":["item","id"]}}}"#), "{}", tree.screens);
}

#[test]
fn native_widgets_take_a_closed_set_of_attributes() {
    let state = "<script>\nlet n = $state(0);\nlet name = $state(\"\");\n</script>\n";
    let cases: &[(&str, &str)] = &[
        ("<Screen><Row id=\"x\"><Text>Hi</Text></Row></Screen>", "`<Row>` has no `id` attribute"),
        ("<Screen><Text style=\"color: red\">Hi</Text></Screen>", "`<Text>` has no `style` attribute"),
        ("<Screen><Text onclick={() => n += 1}>Hi</Text></Screen>", "`<Text>` has no `onclick` event"),
        ("<Screen><Button oninput={(text) => name = text}>Hi</Button></Screen>", "`<Button>` has no `oninput` event"),
        ("<Screen><Button onclick={(e) => n += 1}>Hi</Button></Screen>", "`onclick` passes no value"),
        ("<Screen><TextField value={name} oninput={(name) => name = name} /></Screen>", "has the same name as `$state` `name`"),
        ("<Screen><TextField value={name} oninput={(text) => name = other} /></Screen>", "`other` is not defined here"),
        ("<Screen><TextField value={name} kind=\"phone\" /></Screen>", "`kind` is `text`, `email`, `number`, `password` or `url`"),
        ("<Screen><TextField value={name}>hint</TextField></Screen>", "`<TextField>` takes no content"),
        ("<Screen><Image alt=\"Logo\" /></Screen>", "`<Image>` needs `src`"),
        ("<Screen><Image src=\"/a.png\" src=\"/b.png\" /></Screen>", "`src` is set twice on `<Image>`"),
        ("<Screen><Image src=\"/a.png\" fallback=\"/b.png\" /></Screen>", "`fallback` needs `zoom`"),
        ("<Screen><Image src=\"/a.png\" zoom collection=\"reports\" /></Screen>", "`zoom` cannot be used with `collection`"),
        ("<Screen><Button href=\"/\"><Image src=\"/a.png\" alt=\"Cover\" zoom /></Button></Screen>", "`<Image>` cannot go inside a `<Button>`"),
        ("<Screen><Text class=\"big title\">Hi</Text></Screen>", "`class` is one name"),
        ("<Screen><Text><Button>Hi</Button></Text></Screen>", "`<Text>` holds text, not `<Button>`"),
        ("<Screen><Stack><Screen><Text>Hi</Text></Screen></Stack></Screen>", "`<Screen>` is the whole screen"),
        ("<Screen><Button><TextField value={name} /></Button></Screen>", "`<TextField>` cannot go inside a `<Button>`"),
        ("<Screen><Button href=\"/\" onclick={() => n += 1}>Hi</Button></Screen>", "a `<Button>` does one thing"),
        ("<Screen><Button fields={{ n }}>Hi</Button></Screen>", "`fields` are sent with an `action`"),
        ("<Screen><Button action=\"/add\" fields=\"n\">Hi</Button></Screen>", "`fields` takes an object"),
        ("<Screen><Button action=\"https://example.com/add\">Hi</Button></Screen>", "is not a path on this server"),
        ("<Screen><Button action=\"/add\" fields={{ n: missing }}>Hi</Button></Screen>", "`missing` is not defined here"),
        ("<Screen><Button disabled=\"yes\">Hi</Button></Screen>", "`disabled` is written bare or as one expression"),
        ("<Screen><Row href><Text>Hi</Text></Row></Screen>", "`href` on `<Row>` needs a value"),
        ("<Screen><Stack fields={{ n }}><Text>Hi</Text></Stack></Screen>", "only native action fields and `<DataSource args>` take one"),
    ];
    for (i, (body, want)) in cases.iter().enumerate() {
        let src = format!("{state}{body}\n");
        let err = compile_tree(&format!("native-attrs-{i}"), &[("index.native.perk", src.as_str())]).unwrap_err();
        assert!(err.contains(want), "{body}\nwanted: {want}\n{err}");
    }
    // The unknown-attribute help lists what the widget does take.
    let err = compile_tree("native-attrs-help", &[("index.native.perk", "<Screen><Row id=\"x\"><Text>Hi</Text></Row></Screen>\n")]).unwrap_err();
    assert!(err.contains("`<Row>` takes `adaptive`, `class` and `href`"), "{err}");
}

#[test]
fn native_image_zoom_binds_scale_and_load_events() {
    let src = r#"<script>
let scale = $state(1);
let failed = $state(false);
let preview = $state(false);
let attempt = $state(0);
</script>
<Screen>
  <Image src="/cover.webp" alt="Cover" zoom fallback="/cover_md.webp" attempt={attempt} bind:scale={scale}
    onerror={() => failed = true} onfallback={() => preview = true} />
</Screen>
"#;
    compile_tree("native-image-zoom", &[("index.native.perk", src)]).unwrap();
    compile_tree(
        "native-image-in-button",
        &[(
            "index.native.perk",
            "<Screen><Button href=\"/cover\" label=\"Open cover\"><Image src=\"/cover.webp\" alt=\"Cover\" /></Button></Screen>\n",
        )],
    )
    .unwrap();
}

#[test]
fn native_styles_take_a_closed_vocabulary() {
    let cases: &[(&str, &str)] = &[
        ("Text { margin: 8; }", "`margin` is not a native style property"),
        ("Text { font-size: 20; }", "`font-size` is not a native style property"),
        ("Text { color: #ff0000; }", "`color` takes a named colour, not `#ff0000`"),
        ("Stack { background: white; }", "`background` takes a named colour, not `white`"),
        ("Text { role: h1; }", "`role: h1` is not a value `role` takes"),
        ("Stack { padding: 16px; }", "`padding: 16px` is not a number"),
        ("Stack { padding: 1 2 3; }", "`padding` takes one, two or four numbers"),
        ("Stack { gap: wide; }", "`gap: wide` is not a number"),
        ("Stack { opacity: 2; }", "`opacity` is a number from 0 to 1"),
        ("Stack { align: middle; }", "`align: middle` is not a value `align` takes"),
        ("Card { padding: 8; }", "a native style selector is a widget"),
        ("Text.a.b { role: title; }", "a native style selector is a widget"),
        ("Text { role: title }", "ends with `;`"),
    ];
    for (i, (style, want)) in cases.iter().enumerate() {
        let src = format!("<Screen><Text>Hi</Text></Screen>\n<style>\n{style}\n</style>\n");
        let err = compile_tree(&format!("native-style-{i}"), &[("index.native.perk", src.as_str())]).unwrap_err();
        assert!(err.contains(want), "{style}\nwanted: {want}\n{err}");
    }
    let err = compile_tree("native-style-help", &[("index.native.perk", "<Screen><Text>Hi</Text></Screen>\n<style>\nText { color: red; }\n</style>\n")]).unwrap_err();
    assert!(err.contains("`color` is `primary`, `secondary`, `accent`, `danger`, `success` or `inverse`"), "{err}");
    // The diagnostic points at the declaration, not at the top of the block.
    assert!(err.contains("Text { color: red; }"), "{err}");
}

#[test]
fn browser_modules_follow_the_route_features() {
    let nav = r#"<script context="module">export const navigate = true;</script>"#;
    let data = r#"<script>import { feed } from "$sources";</script>
<DataSource source={feed} load="client" let:data><p>{data.title}</p></DataSource>"#;
    for (label, source, core, load, navigate) in [
        ("counter", "<script>let n = $state(0)</script><button onclick={() => n++}>{n}</button>".into(), true, false, false),
        ("data", data.into(), true, true, false),
        ("navigation", format!("{nav}<main>Next</main>"), false, false, true),
        ("both", format!("{nav}{data}"), true, true, true),
    ] {
        let tree = compile_tree(label, &[("index.perk", &source)]).unwrap();
        for (name, expected) in [("runtime", core), ("loading", load), ("navigation", navigate)] {
            assert_eq!(tree.js.matches(&format!("from \"./{name}.")).count(), usize::from(expected), "{label} {name}");
        }
        assert_eq!(tree.js.contains("function startNav("), navigate);
        assert_eq!(tree.js.contains("export function loading("), load);
        assert!(!tree.js.contains("__rkDev"));
        assert!(tree.rust.contains(&format!("js_bytes: {},", tree.js.len())));
    }
}

#[test]
fn bundling_typescript_keeps_shared_modules_external() {
    if std::process::Command::new("esbuild").arg("--version").output().is_err() {
        return;
    }
    let page = r#"<script>
import { label } from "./src/label.ts";
import { feed } from "$sources";
let n = $state(0);
</script>
<button onclick={() => alert(label(n))}>{n}</button>
<DataSource source={feed} load="client" let:data><p>{data.title}</p></DataSource>"#;
    let tree = compile_tree("bundled", &[
        ("index.perk", page),
        ("src/label.ts", "export function label(n: number) { return 'Number ' + n }"),
    ]).unwrap();
    assert!(tree.js.contains("Number "));
    for name in ["runtime", "loading"] {
        assert_eq!(tree.js.matches(&format!("from \"./{name}.")).count(), 1, "missing shared {name} import");
    }
    assert_eq!(tree.js.matches("function loading(").count(), 1);
    assert!(tree.rust.contains(&format!("js_bytes: {},", tree.js.len())));
}

#[test]
fn lifecycle_imports_are_optional_and_respect_lexical_names() {
    let src = r#"<script>
      let n = $state(0);
      let input;
      $effect(() => { log(n); return () => clear() });
      onMount(() => input.focus());
      onDestroy(() => close());
    </script>
    {#key n}<input bind:this={input} use:observe={n}/>{/key}
    <button onclick={async () => { n++; await tick() }}>Reset</button>"#;
    let page = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}",d.render("test.perk", src)));
    let js = page.js.as_ref().unwrap();
    assert!(js.contains("const { $effect, onDestroy, onMount, tick }"), "{js}");
    assert!(js.contains("data-perk-reset") && js.contains("observe, $s.n"), "{js}");
    assert!(!js.contains("events: [\"@mount\""));
    assert!(page.browser_preview().unwrap().1.lifecycle > 0);
    assert!(!page.rust.contains("input.focus") && !page.rust.contains("observe"));
    let src = r#"<script>function tick() { return 42 }</script><button onclick={tick}>Go</button>"#;
    let page = compile_page(src, &OPTS).unwrap();
    assert_eq!(page.browser_preview().unwrap().1.lifecycle, 0);
    assert!(compile_page("{#key 1}missing", &OPTS).is_err());
    assert!(compile_page("<input bind:this={42}/>", &OPTS).is_err());
}

#[test]
fn lifecycle_actions_follow_keyed_rows_and_dispose_once() {
    use std::process::Command;
    if Command::new("node").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none());
        return;
    }
    let script = format!("{}\n{}", include_str!("lifecycle.js"), include_str!("../tests/lifecycle.mjs"));
    let output = Command::new("node").args(["--input-type=module", "-e", &script]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn enhance_only_links_forms_for_opted_in_post_forms() {
    let plain = compile_page(r#"<form method="post"><button>Save</button></form>"#, &OPTS).unwrap();
    assert!(plain.js.is_none());
    let bare = compile_page(r#"<form method="post" use:enhance><button>Save</button></form>"#, &OPTS).unwrap();
    assert!(bare.rust.contains("data-perk-enhance") && bare.rust.contains("_csrf"));
    let mut browser = browser::Browser::new(false);
    let (entry, sizes) = browser.link(&bare.js.unwrap(), None, &Default::default());
    assert!(entry.contains("./forms.") && sizes.forms > 0);
    assert_eq!(sizes.total(), sizes.page + sizes.forms);
    assert_eq!(browser.assets().count(), 1);

    let keyed = compile_page(r#"<script>let show = $state(false)</script>
        {#if show}<form method="POST" use:enhance="profile"></form>{/if}"#, &OPTS).unwrap();
    let js = keyed.js.unwrap();
    assert!(js.contains("__FORMS__") && js.contains("__LOADING__") && js.contains("data-perk-enhance"));
    assert!(!js.contains("__LIFECYCLE__"));

    for src in [
        r#"<form use:enhance></form>"#,
        r#"<button use:enhance>Submit</button>"#,
        r#"<form method="post" use:enhance={key}></form>"#,
        r#"<form method="post" use:enhance use:enhance></form>"#,
    ] {
        assert!(compile_page(src, &OPTS).is_err(), "{src}");
    }
}

#[test]
fn source_views_and_dependencies() {
    let src = r#"<script>
      import { news as feed, profile } from "$sources";
      let saved = $state(profile.title);
    </script>
    <DataSource source={profile} load="server" depends="owner">{saved}</DataSource>
    <DataSource source={feed} load="client" depends="owner posts" emptyWhen={data.items}>
      <template slot="pending"><i>Finding…</i></template>
      <template slot="empty">No posts</template>
      <template slot="failure">Offline</template>
      {#each data.items as item}<b>{item.title}</b>{/each}
    </DataSource>
    <button onclick={() => reload("owner")}>Refresh</button>"#;
    let p = compile_page(src, &OPTS).unwrap_or_else(|e| panic!("{}", e.msg));
    assert!(p.rust.contains("Finding…") && !p.rust.contains("No posts"));
    let js = p.js.unwrap();
    assert!(js.contains(r#"["owner", ["news", "profile"]]"#));
    assert!(js.contains(r#"["posts", ["news"]]"#));
    assert!(js.contains("No posts") && js.contains("Offline") && js.contains("Finding…"));
    for invalid in [
        src.replace("emptyWhen={data.items}", ""),
        src.replace("Offline", "{data.error}"),
        src.replace("slot=\"empty\"", "slot=\"failure\""),
        src.replace("load=\"client\"", "load=\"server\""),
    ] {
        assert!(compile_page(&invalid, &OPTS).is_err(), "{invalid}");
    }
    use std::process::Command;
    if Command::new("node").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none());
        return;
    }
    let page = js.lines().filter(|line| !line.starts_with("import ")).collect::<Vec<_>>().join("\n");
    let script = format!("{}\n{}\n{}", browser_source(include_str!("loading.js"), false), include_str!("../tests/source_views.mjs"), page);
    let output = Command::new("node").args(["--input-type=module", "-e", &script]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn browser_modules_follow_page_lifecycle_and_navigation_opt_in() {
    let script = r#"<script>useModule("./comments.js", { when: "[data-comments]" });</script>"#;
    let page = compile_page(script, &OPTS).unwrap();
    let js = page.js.as_ref().unwrap();
    assert!(js.contains("__MODULES__") && js.contains("__LIFECYCLE__") && !js.contains("__NAVIGATION__"));
    let (linked, sizes) = page.browser_preview().unwrap();
    assert!(linked.contains("./modules.") && sizes.lifecycle > 0 && sizes.navigation == 0);
    let managed = format!(r#"<script context="module">export const navigate = true;</script>{script}
        <button onclick={{() => goto("/next")}}>Next</button>"#);
    let js = compile_page(&managed, &OPTS).unwrap().js.unwrap();
    assert!(js.contains("goto: __perkNavigate") && js.contains("__perkModules(__life, __perkNavigate)"));
    crate::javascript::validate(&js, 0, false).unwrap();

    for src in [
        "<script>onMount(() => console.log(1));</script>",
        "<script>function useModule() {} useModule();</script>",
    ] {
        assert!(!compile_page(src, &OPTS).unwrap().js.unwrap().contains("__MODULES__"));
    }
}

#[test]
fn navigation_api_is_scoped_and_opt_in() {
    let src = r#"<script context="module">export const navigate = true;</script>
<script>
  beforeNavigate(({cancel}) => { if (window.blocked) cancel(); });
  afterNavigate(({to}) => console.log(to));
  $effect(() => console.log(page.url.pathname, navigating.to));
</script>
<button onclick={() => goto("/today")}>Visit</button>
<button onclick={() => preloadData("/today")}>Preload</button>"#;
    let result = compile_page(src, &OPTS).unwrap();
    assert!(result.rust.contains("perk-navigation"));
    let js = result.js.unwrap();
    assert!(js.contains("const { afterNavigate, beforeNavigate, goto, navigating, page, preloadData } = startNav(__life);"), "{js}");
    assert_eq!(js.matches("startNav(").count(), 1);
    assert!(!js.contains("__LOADING__"));
    crate::javascript::validate(&js, 0, false).unwrap();

    let paths = r#"<script context="module">export const navigate = true;</script>
<script>page.routes({ inbox: "/mail", thread: "/mail/[id]" });</script>"#;
    let js = compile_page(paths, &OPTS).unwrap().js.unwrap();
    assert!(js.contains("__HISTORY__") && js.contains("const { page } = startNav(undefined, __perkHistory);"), "{js}");

    let local = r#"<script context="module">export const navigate = true;</script>
<script>const page = 1; function goto(url) { console.log(url); }</script>
<button onclick={() => goto(page)}>Local</button>"#;
    let js = compile_page(local, &OPTS).unwrap().js.unwrap();
    assert!(!js.contains(" = startNav("));
    crate::javascript::validate(&js, 0, false).unwrap();

    assert!(!js.contains("__HISTORY__"));
    let region = r#"<script context="module">export const navigate = true;</script><header data-perk-persist="brand"></header>"#;
    let js = compile_page(region, &OPTS).unwrap().js.unwrap();
    assert!(js.contains("__HISTORY__") && !js.contains("__RUNTIME__"));
    assert!(!js.contains("__LAYOUT__"));
    let mounted = format!(r#"{region}<script>onLayoutMount("brand", ({{ signal }}) => console.log(signal));</script>"#);
    let js = compile_page(&mounted, &OPTS).unwrap().js.unwrap();
    assert!(js.contains("__LAYOUT__") && js.contains("__HISTORY__") && !js.contains("__LIFECYCLE__"), "{js}");
    crate::javascript::validate(&js, 0, false).unwrap();
    let local = format!(r#"{region}<script>function onLayoutMount() {{}} onLayoutMount();</script>"#);
    assert!(!compile_page(&local, &OPTS).unwrap().js.unwrap().contains("__LAYOUT__"));
    let plain_region = compile_page("<header data-perk-persist='brand'></header>", &OPTS).unwrap();
    assert!(plain_region.js.is_none());

    let plain = compile_page("<a href='/today'>Visit</a>", &OPTS).unwrap();
    assert!(plain.js.is_none() && !plain.rust.contains("perk-navigation"));
}

#[test]
fn grouped_routes_apply_resets_and_boundary_chains() {
    let tree = compile_tree("groups", &[
        ("layout.perk", "<p>Outer</p><slot />"),
        ("(dashboard)/layout.perk", r#"<script context="module">export const trailingSlash = 'always';</script><p>Desk</p><slot />"#),
        ("(dashboard)/error.perk", "<p>{status}</p>"),
        ("(dashboard)/books/layout.perk", "<p>Shelf</p><slot />"),
        ("(dashboard)/books/error.perk", "<p>{message}</p>"),
        ("(dashboard)/books/[id=int].perk", "<p>Book {id}</p>"),
        ("(dashboard)/books/about@(dashboard).perk", "<p>About</p>"),
        ("(dashboard)/books/print@.perk", "<p>Print</p>"),
    ]).unwrap_or_else(|e| panic!("{e}"));
    let module = |name: &str| tree.rust.split("pub mod page_").find(|chunk| chunk.starts_with(name)).unwrap();
    let normal = module("_dashboard__books__id_int_ ");
    assert!(tree.rust.lines().any(|l| l.contains("/books/{id=int}") && l.contains(r#"layouts: &["layout.perk", "(dashboard)/layout.perk", "(dashboard)/books/layout.perk"]"#)));
    assert!(tree.rust.lines().any(|l| l.contains("/books/print") && l.contains("layouts: &[]")));
    assert!(normal.contains("Shelf") && normal.contains("Desk") && normal.contains("Outer"));
    let reset = module("_dashboard__books_print_ ");
    assert!(!reset.contains("Shelf") && !reset.contains("Desk") && !reset.contains("Outer"));
    let named = module("_dashboard__books_about__dashboard_ ");
    assert!(named.contains("Desk") && named.contains("Outer") && !named.contains("Shelf"));
    let book = tree.rust.lines().find(|line| line.contains("path: \"/books/{id=int}\"")).unwrap();
    assert!(book.contains("trailing_slash: \"always\""));
    assert!(book.contains("vec![page__dashboard__books_error::render_boxed, page__dashboard__error::render_boxed]"));
    assert!(tree.rust.lines().any(|line| line.contains("path: \"/books/print\"") && line.contains("trailing_slash: \"never\"")));
}

#[test]
fn groups_and_matchers_report_conflicts_at_build_time() {
    let a = "(users)/[[id=int]].perk";
    let b = "(reports)/[key=int].perk";
    let conflict = compile_tree("colliding-groups", &[(a, "A"),(b,"B")]).unwrap_err();
    assert!(conflict.contains(a) && conflict.contains(b) && conflict.contains("both serve"), "{conflict}");
    for path in ["(empty)/page@(unknown).perk", "(bad/one.perk", "[value=other].perk", "[...parts=int].perk"] {
        assert!(route_info(std::path::Path::new(path)).is_err(), "{path}");
    }
    assert!(compile_page(r#"<script context="module">export const trailingSlash = "perhaps";</script>"#, &OPTS).is_err());
}

#[test]
fn route_options_come_only_from_literal_exports() {
    let page = parse::parse(r#"<script context="module">
        // export const trailingSlash = "never";
        const doc = "export const navigate = true";
        export const trailingSlash = 'ignore' // both spellings
        export const prerender = true;
    </script>"#).unwrap_or_else(|d| panic!("{}", d.msg));
    assert_eq!(page.trailing_slash, Some("ignore"));
    assert_eq!(page.navigate, None);
    assert_eq!(page.prerender, Some(true));
}

#[test]
fn pure_helpers_accept_only_supported_operands() {
    let page = compile_page("<p>{Math.max(1, Math.min(8, 3))}</p>", &OPTS).unwrap();
    assert!(page.js.is_none());
    for op in ["abs", "floor", "ceil", "round", "trunc"] {
        let static_page = compile_page(&format!("<p>{{Math.{op}(-1.5)}}</p>"), &OPTS).unwrap();
        assert!(static_page.js.is_none(), "{op}");
        let src = format!("<script>let n = $state(1.5)</script><button onclick={{() => n++}}>{{Math.{op}(n)}}</button>");
        let page = compile_page(&src, &OPTS).unwrap();
        assert!(page.js.unwrap().contains(&format!("globalThis.Math.{op}(")), "{op}");
    }
    for expr in ["Math.floor()", "Math.round(1, 2)", "Math.sin(n)", "Math.min(1)", "Math.max(1, 2, 3)", "Math.random()", "items.includes(1, 0)", "items.push(2)"] {
        let src = format!("<script>let items = $state([1])</script>{{{expr}}}");
        assert!(compile_page(&src, &OPTS).is_err(), "{expr}");
    }
    for expr in ["Math.abs(data)", "Math.min(n, data)", "items.includes(data)", "data.items.includes(n)", "data.includes(n)"] {
        for load in ["server", "client"] {
            let src = format!(r#"<script>import {{ cart }} from "$sources"; let n = $state(1); let items = $state([]);</script>
                <DataSource source={{cart}} load="{load}" let:data>{{{expr}}}</DataSource>"#);
            assert!(compile_page(&src, &OPTS).is_err(), "{src}");
        }
    }
}

#[test]
fn endpoint_conflicts_and_incompatible_outputs_are_build_errors() {
    let endpoint = ("api/status/+server.rs", "pub async fn get() {}");
    for other in [
        ("api/status.perk", "Status"),
        ("api/[slug].perk", "Status"),
        ("src/lib.rs", r#"fn app() { app.action("/api/status", save); }"#),
        ("public/api/status", "static file"),
    ] {
        let error = compile_tree("endpoint", &[("index.perk", "Home"), endpoint, other]).err().unwrap();
        assert!(error.contains("conflicts"), "{error}");
    }
    let error = compile_files("static-endpoint", &[("index.perk", "Home"), endpoint], true, Some("[build]\noutput = \"static\"")).err().unwrap();
    assert!(error.contains("require a server"), "{error}");
}

#[test]
fn service_worker_registration_is_opt_in_and_counted() {
    let files = [("index.perk", "<p>Home</p>")];
    let plain = compile_tree("no-worker", &files).unwrap();
    assert!(plain.js.is_empty() && !plain.rust.contains("perk-sw.js"));
    let cached = compile_files("worker", &files, true, Some("[build]\nservice_worker = true\nbase = \"/docs\"")).unwrap();
    assert!(cached.rust.contains("/perk-sw.js") && cached.rust.contains("/_perk/assets/register."));
    assert!(cached.js.contains("serviceWorker") && cached.js.contains("perk:update"));
    assert!(!cached.rust.contains("js_bytes: 0,"));
}

#[test]
fn ordered_and_parallel_streams_cannot_mix() {
    let src = r#"<script>import { a, b } from "$sources";</script>
<DataSource source={a} load="stream"><template slot="failure">Failed</template>A</DataSource>
<DataSource source={b} load="parallel"><template slot="failure">Failed</template>B</DataSource>"#;
    assert!(compile_page(src, &OPTS).err().unwrap().msg.contains("cannot mix"));
}

#[test]
fn patches_only_escaped_text_and_independently_owned_attributes() {
    let src = r#"<script>let n = $state(0);</script>
        <button aria-pressed={n > 0} disabled={n === 2} onclick={() => n++}>{n}</button>
        <input value={n} />
        <input bind:value={n} title={n} />
        <p title="prefix {n}">Mixed</p>
        {#if n}<span>Structural</span>{/if}"#;
    let js = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.msg)).js.unwrap();
    assert_eq!(js.matches("patch:").count(), 2, "{js}");
    assert!(js.contains("patch:\"text\"") && js.contains("r.esc($s.n)"), "{js}");
    assert!(js.contains("$a(\"disabled\"") && js.contains("$a(\"aria-pressed\""), "{js}");
    assert!(js.contains("r.attr(\"disabled\""), "{js}");
}

#[test]
fn patches_read_each_rows_without_shadowing_render_parameters() {
    let src = r#"<script>let rows = $state(["A", "B"]); let selected = $state(0);</script>
        {#each rows as r, c}
            <button title={selected === c ? r : null} onclick={() => selected = c}>{selected === c ? r : ""}</button>
        {/each}"#;
    let js = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.msg)).js.unwrap();
    for line in js.lines().filter(|line| line.contains("patch:")) {
        assert!(line.contains("c.r") && line.contains("c.c"), "{line}");
    }
    assert_eq!(js.matches("patch:").count(), 2, "{js}");
    let arena = oxc_allocator::Allocator::default();
    let module = oxc_parser::Parser::new(&arena, &js, oxc_span::SourceType::mjs()).parse();
    assert!(module.errors.is_empty(), "{:?}\n{js}", module.errors);
}

#[test]
fn native_widget_names_are_ordinary_web_imports() {
    let mut files = Vec::new();
    let mut script = String::from("<script>let count=$state(1);");
    let mut body = String::new();
    for &name in crate::native::WIDGETS {
        files.push((format!("lib/{name}.perk"), format!("<p>{name} web {{value}}</p>")));
        script.push_str(&format!("import {name} from '$lib/{name}.perk';"));
        body.push_str(&format!("<{name} value={{count}}/>"));
    }
    files.push(("index.perk".into(), format!("{script}</script><button onclick={{() => count++}}>Next</button>{body}")));
    files.push(("index.native.perk".into(), r#"<script>let choices=$state(["One","Two"]); let choice=$state("One");</script>
        <Screen><Picker label="Choose" options={choices} bind:value={choice}/><Button onclick={() => choice = "Two"}>Next</Button></Screen>"#.into()));
    let files: Vec<_> = files.iter().map(|(path, src)| (path.as_str(), src.as_str())).collect();
    let tree = compile_tree("paired-widget-names", &files).unwrap();
    for name in crate::native::WIDGETS {
        assert!(tree.rust.contains(&format!("{name} web")), "{name}");
    }
    assert!(tree.js.contains("count"));
    for tag in ["Screen","Picker","Button"] {
        assert!(tree.screens.contains(&format!(r#""widget":"{tag}""#)));
    }
}
