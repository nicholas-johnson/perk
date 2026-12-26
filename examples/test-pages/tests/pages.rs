//! What the server sends for each small page.

mod common;

use axum::http::StatusCode;
use common::*;

#[tokio::test]
async fn every_route_renders() {
    let app = test_pages::app(false);
    let paths: Vec<&str> = app.routes().iter().map(|r| r.path).collect();
    assert_eq!(paths.len(), 41, "{paths:?}");
    let router = app.into_router().await.unwrap();
    for path in paths {
        let url = located(path);
        let res = send(&router, get(&url, None)).await;
        assert_eq!(res.status, StatusCode::OK, "{path} ({url})");
        assert_eq!(res.header("content-type"), "text/html; charset=utf-8", "{path}");
        assert!(res.body.starts_with("<!doctype html>"), "{path}");
        assert!(res.body.contains("<title>"), "{path}");
    }
}

#[tokio::test]
async fn reactive_row_comments_expose_only_the_read_fields() {
    let html = send(&router().await, get("/reactivity", None)).await.body;
    let rows: Vec<_> = html.split("<!--").filter(|s| s.starts_with('{')).map(|s| {
        serde_json::from_str::<serde_json::Value>(s.split_once("-->").unwrap().0).unwrap()
    }).collect();
    assert_eq!(rows.len(), 12);
    for (index, group) in rows.chunks_exact(4).enumerate() {
        for row in group {
            assert_eq!(row["i"], index);
            assert_eq!(row["item"].as_object().unwrap().len(), 1);
            assert!(row["item"]["name"].is_string());
        }
    }
}

#[tokio::test]
async fn pages_without_state_ship_no_javascript() {
    let app = test_pages::app(false);
    for r in app.routes() {
        let interactive = !matches!(r.path, "/" | "/receipt" | "/static" | "/title" | "/list-server" | "/blog" | "/blog/{slug}/gated" | "/blog/{slug}/comments" | "/components" | "/snapshot" | "/head/{slug}");
        assert_eq!(r.js_bytes > 0, interactive, "{}: js_bytes = {}", r.path, r.js_bytes);
    }
    let router = app.into_router().await.unwrap();
    for path in ["/", "/receipt", "/static", "/title", "/list-server", "/blog", "/blog/hello/gated", "/components"] {
        let res = send(&router, get(path, None)).await;
        assert!(!res.body.contains("<script"), "{path} must not load scripts");
    }
    for path in ["/", "/static", "/blog"] {
        let res = send(&router, get(path, None)).await;
        assert_eq!(res.header("cache-control"), "public, max-age=300", "{path} is prerendered");
    }
}

#[tokio::test]
async fn title_is_hoisted_into_the_head() {
    let res = send(&router().await, get("/title", None)).await;
    assert!(res.body.contains("<title>Hoisted title</title>"));
    assert_eq!(res.body.matches("<title>").count(), 1);
}

#[tokio::test]
async fn head_blocks_merge_layout_and_page() {
    let res = send(&router().await, get("/head/notes", None)).await;
    let head = &res.body[..res.body.find("</head>").unwrap()];
    // The page's title, wrapped in the layout's template, escaped once.
    assert!(head.contains("<title>Notes &amp; drafts · Head test</title>"), "{head}");
    assert_eq!(res.body.matches("<title>").count(), 1);
    // The page's description replaces the layout's.
    assert!(head.contains("<meta name=\"description\" content=\"A &lt;tag&gt; &amp; more\">"), "{head}");
    assert!(!head.contains("From the layout"), "{head}");
    assert!(head.contains("<link rel=\"canonical\" href=\"https://example.com/head/notes\">"), "{head}");
    assert!(head.contains("<link rel=\"icon\" href=\"/favicon.svg\">"), "{head}");
    // The inline script runs before the stylesheets.
    let script = head.find("dataset.theme").unwrap();
    assert!(head.find("rel=\"stylesheet\"").is_none_or(|css| script < css), "{head}");
    // The page sets `lang`; the layout's body class stays.
    assert!(res.body.contains("<html lang=\"fr\">"), "{}", &res.body[..200]);
    assert!(res.body.contains("<body class=\"head-test\">"));
    // `{@html}` writes the body unescaped; `{…}` escapes it.
    assert_eq!(res.inner("raw"), "A <tag> & more");
    assert_eq!(res.inner("head-title"), "Notes &amp; drafts");
}

#[tokio::test]
async fn text_is_escaped_and_numbers_format_like_javascript() {
    let res = send(&router().await, get("/text", None)).await;
    let cases = [
        ("markup", "&lt;script&gt;alert(&quot;hi&quot;) &amp; &#39;bye&#39;&lt;/script&gt;"),
        ("quotes", "She said &quot;yes&quot; &amp; he said &#39;no&#39;"),
        ("emoji", "café 🦀"),
        ("emoji-length", "7"),
        ("empty", "[]"),
        ("sum", "0.30000000000000004"),
        ("big", "1e+21"),
        ("tiny", "1.5e-7"),
        ("small", "0.000001"),
        ("neg-zero", "0"),
        ("half", "0.5"),
        ("count", "123456789"),
        ("negative", "-42"),
        ("bools", "true false"),
        ("nothing", "[]"),
        ("something", "here"),
        ("literals", "x &lt; y &amp; z 42 1.25 true []"),
    ];
    for (id, want) in cases {
        assert_eq!(res.inner(id), want, "#{id}");
    }
    assert!(!res.body.contains("<script>alert"), "raw markup must never reach the page");
}

#[tokio::test]
async fn floats_render_as_the_browser_will_receive_them() {
    let res = send(&router().await, get("/nan", None)).await;
    assert_eq!(res.inner("nan"), "[]", "NaN travels as null");
    assert_eq!(res.inner("inf"), "[]", "Infinity travels as null");
    assert_eq!(res.inner("nan-falsy"), "F");
    assert_eq!(res.inner("inf-null"), "true");
    let payload = res.payload().unwrap();
    assert_eq!(payload["s"]["samples"]["notANumber"], serde_json::Value::Null);
    let tenth = payload["s"]["samples"]["tenth"].to_string();
    assert_eq!(res.inner("tenth"), tenth, "an f32 renders as the f64 the payload carries");
}

#[tokio::test]
async fn attributes_follow_the_boolean_and_escaping_rules() {
    let res = send(&router().await, get("/attributes", None)).await;
    assert_eq!(strip_scope(&res.tag("a-quoted")), r#"<input id="a-quoted" value="She said &quot;yes&quot; &amp; he said &#39;no&#39;">"#);
    assert_eq!(strip_scope(&res.tag("a-true")), r#"<input id="a-true" disabled>"#);
    assert_eq!(strip_scope(&res.tag("a-false")), r#"<input id="a-false">"#);
    assert_eq!(strip_scope(&res.tag("a-null")), r#"<input id="a-null">"#);
    assert_eq!(strip_scope(&res.tag("a-pressed")), r#"<button id="a-pressed" aria-pressed="true">"#);
    assert_eq!(strip_scope(&res.tag("a-unpressed")), r#"<button id="a-unpressed" aria-pressed="false">"#);
    assert_eq!(strip_scope(&res.tag("a-some")), r#"<input id="a-some" title="here">"#);
    assert_eq!(strip_scope(&res.tag("a-mixed")), r#"<p id="a-mixed" class="tag a tag-123456789">"#);
    assert_eq!(strip_scope(&res.tag("a-empty")), r#"<p id="a-empty" data-value="">"#);
    assert_eq!(strip_scope(&res.tag("a-number")), r#"<p id="a-number" data-value="0.30000000000000004">"#);
    assert_eq!(strip_scope(&res.tag("a-bare")), r#"<input id="a-bare" type="checkbox" checked>"#);
    assert_eq!(strip_scope(&res.tag("a-static")), r#"<p id="a-static" title="single &quot;quoted&quot;">"#);
}

#[tokio::test]
async fn truthiness_matches_javascript() {
    let res = send(&router().await, get("/conditionals", None)).await;
    // empty, "0", 0, -0, 123456789, 1.5e-7, true, false, None, Some, None number,
    // !empty, !!count, yes && some, yes && none, no || zero, no || tiny
    let want = "FTFFTTTFFTFTTTFFT";
    let got: String = (0..want.len()).map(|i| res.inner(&format!("t{i}")).chars().last().unwrap()).collect();
    assert_eq!(got, want);
    assert_eq!(res.inner("chain"), "chain: medium");
}

#[tokio::test]
async fn comparisons_match_javascript() {
    let res = send(&router().await, get("/comparisons", None)).await;
    let want = [
        true,  // "Z" < "a"
        true,  // "é" > "z"
        true,  // crab > "z"
        true,  // crab < U+FF61 in UTF-16, though not in UTF-8
        true,  // "10" > 9 compares as numbers
        true,  // "10" < "9" compares as strings
        false, // 0.1 + 0.2 === 0.3
        true,  // count >= 123456789
        true,  // None === null
        true,  // None number === null
        true,  // "" === ""
        false, // 0 === "0"
        true,  // -0 === 0
        true,  // 0.5 <= 0.5
        true,  // true !== false
        true,  // -42 < 0
        true,  // null < 1
        true,  // "abc" === "abc"
    ];
    for (i, w) in want.iter().enumerate() {
        let text = res.inner(&format!("c{i}"));
        assert!(text.ends_with(&format!(": {w}")), "c{i}: {text}");
    }
}

#[tokio::test]
async fn loops_render_items_indexes_and_empty_lists() {
    let res = send(&router().await, get("/loops", None)).await;
    assert_eq!(res.inner("total"), "3 items");
    let items = strip_scope(&res.inner("items"));
    let a = items.find("0: Wrench &lt;M8&gt;, 12.5 (2 tags), note: Fits &quot;most&quot; nuts").expect("first item");
    let b = items.find("1: Rope &amp; pulley, 0.30000000000000004 (0 tags)").expect("second item");
    let c = items.find("2: Crab 🦀 figurine, 1e+21 (1 tags)").expect("third item, empty note is falsy");
    assert!(a < b && b < c, "items keep their order");
    assert!(items.contains("<li>0=tools</li><li>1=metal</li>"));
    assert!(!items.contains("note: </li>"));
    assert_eq!(res.inner("empty"), "The second list is empty.");
    assert!(!res.body.contains("never shown"));
}

#[tokio::test]
async fn counter_renders_initial_state_and_blocks() {
    let res = send(&router().await, get("/counter", None)).await;
    assert!(res.tag("dec").contains(" disabled"), "count starts at 0");
    assert_eq!(strip_markers(&res.inner("value")), "0");
    assert!(!res.body.contains("id=\"msg\""));
    assert!(res.body.contains("data-perk-on=\"click:"));
    assert!(res.body.matches("<!--perk:").count() >= 3, "dec attribute, value text and message are blocks");
    assert!(res.payload().is_none(), "nothing from the server is needed in the browser");
}

#[tokio::test]
async fn only_fields_the_browser_reads_are_handed_off() {
    let res = send(&router().await, get("/toggle", None)).await;
    assert!(strip_scope(&res.body).contains("<h1>Toggle: café 🦀</h1>"));
    assert!(!res.body.contains("id=\"details\""));
    let payload = res.payload().expect("toggle has a payload");
    let fields: Vec<&String> = payload["s"]["samples"].as_object().unwrap().keys().collect();
    assert_eq!(fields, ["count", "quotes"]);
    assert!(!res.body.contains("&lt;script&gt;"), "unused fields such as markup stay on the server");
}

#[tokio::test]
async fn branches_pick_the_initial_state() {
    let r = router().await;
    for (path, want) in [("/branches-0", "<p>zero</p>"), ("/branches-2", "<p>small: 2</p>"), ("/branches-5", "<p>big: 5</p>")] {
        let res = send(&r, get(path, None)).await;
        assert!(strip_scope(&strip_markers(&res.inner("out"))).contains(want), "{path}");
    }
}

#[tokio::test]
async fn a_server_loop_handler_carries_its_row() {
    let res = send(&router().await, get("/row", None)).await;
    let at = res.body.find("data-perk-row=\"").expect("row attribute");
    let rest = &res.body[at..];
    let end = rest.find("\">").expect("attribute end");
    let attr = &rest[..end];
    assert!(attr.contains("&quot;name&quot;"), "{attr}");
    assert!(attr.contains("Wrench"), "{attr}");
    assert!(attr.contains("&quot;i&quot;"), "{attr}");
}

#[tokio::test]
async fn client_loaded_list_starts_as_a_loading_region() {
    let r = router().await;
    let server = send(&r, get("/list-server", None)).await;
    assert_eq!(strip_scope(&server.inner("list")).matches("<article>").count(), 3);

    let client = send(&r, get("/list-client", None)).await;
    assert!(!client.body.contains("<article>"));
    assert!(client.body.contains("class=\"perk-loading\""));

    // What the browser fetches for the client-loaded region.
    let api = send(&r, get("/list-client/__data.json?__only=items_live", None)).await;
    assert_eq!(api.status, StatusCode::OK);
    assert_eq!(api.header("cache-control"), "private, no-store");
    let json: serde_json::Value = serde_json::from_str(&api.body).unwrap();
    let items = json["s"]["items_live"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["name"], "Wrench <M8>");
    assert!(json["s"]["items_live"].get("none").is_none(), "an unread view field is not sent: {json}");

    // Without `__only` the endpoint returns the sources the HTML loads; this
    // page loads none on the server.
    let all = send(&r, get("/list-client/__data.json", None)).await;
    assert_eq!(all.body, r#"{"s":{}}"#);
    let server = send(&r, get("/list-server/__data.json", None)).await;
    let json: serde_json::Value = serde_json::from_str(&server.body).unwrap();
    assert_eq!(json["s"]["items"]["items"].as_array().unwrap().len(), 3);
    assert_eq!(send(&r, get("/_perk/source/items_live", None)).await.status, StatusCode::NOT_FOUND, "the old per-source endpoint is gone");
}

#[tokio::test]
async fn forms_post_with_csrf_and_show_the_result() {
    let r = router().await;
    let page = send(&r, get("/form", None)).await;
    assert_eq!(page.header("cache-control"), "private, no-store");
    let cookie = page.cookie().expect("the CSRF token starts a session");
    let token = page.csrf();
    assert_eq!(page.payload().unwrap()["csrf"], token.as_str(), "the browser-rendered form gets the same token");
    assert_eq!(page.inner("last"), "No message yet.");

    let missing = send(&r, post("/form/echo", Some(&cookie), "message=hi")).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let mut foreign = post("/form/echo", Some(&cookie), &format!("message=hi&_csrf={token}"));
    foreign.headers_mut().insert("origin", "https://elsewhere.example".parse().unwrap());
    assert_eq!(send(&r, foreign).await.status, StatusCode::FORBIDDEN);

    let empty = send(&r, post("/form/echo", Some(&cookie), &format!("message=+&_csrf={token}"))).await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);

    let ok = send(&r, post("/form/echo", Some(&cookie), &format!("message=%3Cb%3Ehi%3C%2Fb%3E&_csrf={token}"))).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER);
    assert_eq!(ok.header("location"), "/form");

    let after = send(&r, get("/form", Some(&cookie))).await;
    assert_eq!(after.inner("last"), "Last message: &lt;b&gt;hi&lt;/b&gt;");
}

#[tokio::test]
async fn layouts_nest_and_the_route_parameter_reaches_the_page() {
    let r = router().await;
    let index = send(&r, get("/blog", None)).await;
    assert!(index.body.contains("id=\"site-layout\""));
    assert!(index.body.contains("id=\"blog-layout\""));
    assert_eq!(index.inner("blog-title"), "Blog");
    assert!(!index.body.contains("id=\"post-layout\""), "the [slug] layout wraps only that directory");
    assert_eq!(index.header("cache-control"), "public, max-age=300");

    let home = send(&r, get("/", None)).await;
    assert!(home.body.contains("id=\"site-layout\""));
    assert!(!home.body.contains("id=\"blog-layout\""));

    let notes = send(&r, get("/blog/notes", None)).await;
    assert_eq!(notes.inner("post-layout-slug"), "notes");
    assert!(notes.inner("post").contains("Notes &amp; drafts"));
    assert_eq!(notes.inner("body"), "A &lt;tag&gt; &amp; more");
    assert!(!notes.body.contains("id=\"extra\""), "the closed page hides the extra paragraph");
    assert_eq!(notes.payload().unwrap()["params"]["slug"], "notes");
    assert_eq!(notes.payload().unwrap()["s"]["post"], serde_json::json!({ "title": "Notes & drafts" }), "the payload has only what browser code reads");
    assert!(!notes.body.contains("private: notes"));

    let hello = send(&r, get("/blog/hello/open", None)).await;
    assert_eq!(hello.inner("extra"), "hello — Hello");
    assert_eq!(hello.inner("body"), "The first post.");

    let other = send(&r, get("/blog/nope", None)).await;
    assert_eq!(other.inner("body"), "No post named nope.");

    // The route parameter comes from the path; the query cannot override it.
    let live = send(&r, get("/blog/notes/live/__data.json?__only=post_live&slug=hello", None)).await;
    assert_eq!(live.status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&live.body).unwrap();
    assert_eq!(json, serde_json::json!({ "s": { "post_live": { "title": "Notes & drafts", "body": "A <tag> & more" } } }));
    let encoded = send(&r, get("/blog/a%20b/live/__data.json?__only=post_live", None)).await;
    assert!(encoded.body.contains("Unknown a b"), "path params arrive decoded: {}", encoded.body);

    // A server-loaded page's data: every field its templates read, including
    // its layouts, and nothing else.
    let data = send(&r, get("/blog/notes/__data.json", None)).await;
    let json: serde_json::Value = serde_json::from_str(&data.body).unwrap();
    assert_eq!(json, serde_json::json!({ "s": { "post": { "title": "Notes & drafts", "body": "A <tag> & more" } } }));
    assert!(!data.body.contains("private"), "editor notes are never read, so never sent");

    let gated = send(&r, get("/blog/a%20b/gated", None)).await;
    assert_eq!(gated.status, StatusCode::SEE_OTHER);
    assert_eq!(gated.header("location"), "/login?next=/blog/a%20b/gated");
    let gated_data = send(&r, get("/blog/a%20b/gated/__data.json", None)).await;
    assert_eq!(gated_data.status, StatusCode::UNAUTHORIZED, "data endpoints answer 401, not a redirect");
    assert_eq!(gated_data.header("content-type"), "application/json");
}

#[tokio::test]
async fn source_args_come_from_the_route_the_query_and_the_page() {
    let r = router().await;
    // `slug` from the path, `per: 2` from the page, `page` defaults to 1.
    let first = send(&r, get("/blog/notes/comments", None)).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.inner("comments-title"), "Comments on notes, page 1 of 3");
    assert_eq!(strip_scope(&first.inner("comments")).trim(), "<li>Reader 1: Comment 1 on notes</li><li>Reader 2: Comment 2 on notes</li>");

    // `?page=2` from the query string.
    let second = send(&r, get("/blog/hello/comments?page=2", None)).await;
    assert_eq!(second.inner("comments-title"), "Comments on hello, page 2 of 3");
    assert!(second.inner("comments").contains("Reader 3: Comment 3 on hello"));
    assert!(!second.body.contains("reader3@example.com"), "unread fields stay on the server");

    // The page's own `args` win over the query; the path wins over both.
    let fixed = send(&r, get("/blog/hello/comments?per=5&slug=notes", None)).await;
    assert_eq!(fixed.inner("comments-title"), "Comments on hello, page 1 of 3");

    // `__data.json` takes the same arguments and returns the same fields.
    let data = send(&r, get("/blog/hello/comments/__data.json?page=3", None)).await;
    let json: serde_json::Value = serde_json::from_str(&data.body).unwrap();
    assert_eq!(json, serde_json::json!({ "s": { "comments": { "slug": "hello", "page": 3, "pageCount": 3, "comments": [{ "authorName": "Reader 5", "text": "Comment 5 on hello" }] } } }));

    // A malformed argument is a 400 that names the source: HTML for the page,
    // JSON for the data endpoint.
    let bad = send(&r, get("/blog/hello/comments?page=two", None)).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(bad.body.contains("invalid arguments for `comments`"), "{}", bad.body);
    let bad = send(&r, get("/blog/hello/comments/__data.json?page=-1", None)).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.header("content-type"), "application/json");
    let err: serde_json::Value = serde_json::from_str(&bad.body).unwrap();
    assert!(err["error"].as_str().unwrap().starts_with("invalid arguments for `comments`"), "{err}");
    // The resolver's own validation is a 400 too.
    let zero = send(&r, get("/blog/hello/comments/__data.json?page=0", None)).await;
    assert_eq!(zero.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn state_arguments_come_from_the_browser() {
    let r = router().await;
    let page = send(&r, get("/pager", None)).await;
    assert!(page.body.contains("perk-loading"), "the numbers load in the browser");
    // The browser sends `page` from its `$state`; `step` comes from the page's query.
    let p1 = send(&r, get("/pager/__data.json?__only=numbers&page=1", None)).await;
    assert_eq!(p1.body, r#"{"s":{"numbers":{"numbers":[0,1,2],"page":1}}}"#);
    let p2 = send(&r, get("/pager/__data.json?__only=numbers&page=2&step=10", None)).await;
    assert_eq!(p2.body, r#"{"s":{"numbers":{"numbers":[30,40,50],"page":2}}}"#);
    // Without it, the initial state applies.
    let initial = send(&r, get("/pager/__data.json?__only=numbers", None)).await;
    assert_eq!(initial.body, p1.body);
}

#[tokio::test]
async fn listed_entries_are_prerendered_and_others_render_per_request() {
    let r = router().await;
    let listed = send(&r, get("/head/notes", None)).await;
    assert_eq!(listed.header("cache-control"), "public, max-age=300", "prerendered");
    let other = send(&r, get("/head/other", None)).await;
    assert_eq!(other.status, StatusCode::OK);
    assert_eq!(other.header("cache-control"), "no-cache", "rendered on request");
    assert!(other.body.contains("Unknown other"));
}

#[tokio::test]
async fn not_found_uses_404_perk_and_trailing_slashes_redirect() {
    let r = router().await;
    let res = send(&r, get("/no/such/page", None)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.inner("not-found"), "Page not found");
    assert!(res.body.contains("id=\"site-layout\""), "wrapped in the root layout");
    assert!(res.body.contains("<title>Not found</title>"));

    let slash = send(&r, get("/static/?x=1", None)).await;
    assert_eq!(slash.status, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(slash.header("location"), "/static?x=1");
}

#[tokio::test]
async fn public_files_and_file_routes_are_served() {
    let r = router().await;
    let robots = send(&r, get("/robots.txt", None)).await;
    assert_eq!(robots.status, StatusCode::OK);
    assert_eq!(robots.body, "User-agent: *\nAllow: /\n");
    assert_eq!(robots.header("content-type"), "text/plain; charset=utf-8");
    assert_eq!(robots.header("cache-control"), "public, max-age=3600");
    let etag = robots.header("etag").to_owned();
    let mut again = get("/robots.txt", None);
    again.headers_mut().insert("if-none-match", etag.parse().unwrap());
    assert_eq!(send(&r, again).await.status, StatusCode::NOT_MODIFIED);

    let sitemap = send(&r, get("/sitemap.txt", None)).await;
    assert_eq!(sitemap.header("cache-control"), "public, max-age=300");
    let urls: Vec<&str> = sitemap.body.lines().collect();
    assert!(urls.contains(&"/head/notes") && urls.contains(&"/static") && urls.contains(&"/"), "{urls:?}");
    assert!(!urls.contains(&"/text"), "only prerendered pages: {urls:?}");

    let now = send(&r, get("/now.txt", None)).await;
    assert_eq!(now.body, "last message: ");
}

#[tokio::test]
async fn prerendered_pages_write_their_data() {
    let app = test_pages::app(false);
    let dir = std::env::temp_dir().join(format!("perk-test-pages-build-{}", std::process::id()));
    let report = app.build(&dir).await.unwrap();
    assert!(report.files.contains(&"snapshot/index.html".to_owned()));
    assert!(report.files.contains(&"snapshot/__data.json".to_owned()), "{:?}", report.files);
    assert!(!report.files.iter().any(|f| f == "static/__data.json"), "a page without sources has no data file");
    for f in ["head/notes/index.html", "head/notes/__data.json", "404.html", "robots.txt", "sitemap.txt"] {
        assert!(report.files.contains(&f.to_owned()), "{f} in {:?}", report.files);
    }
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    let file = std::fs::read_to_string(dir.join("snapshot/__data.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&file).unwrap();
    assert_eq!(json["s"]["items"]["items"][0], serde_json::json!({ "name": "Wrench <M8>" }), "projected to the names the page reads");
    std::fs::remove_dir_all(&dir).ok();

    let served = send(&router().await, get("/", None)).await;
    assert!(served.body.contains("href=\"/attributes\""), "perk serve keeps root paths");

    let prefixed = std::env::temp_dir().join(format!("perk-test-pages-base-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&prefixed);
    test_pages::app(false).base("/demo").build(&prefixed).await.unwrap();
    let home = std::fs::read_to_string(prefixed.join("index.html")).unwrap();
    assert!(home.contains("href=\"/demo/attributes\""), "{home}");
    assert!(home.contains("href=\"/demo/_perk/assets/"), "{home}");
    assert!(!home.contains("href=\"/attributes\""), "{home}");
    std::fs::remove_dir_all(&prefixed).ok();

    let relative = std::env::temp_dir().join(format!("perk-test-pages-rel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&relative);
    test_pages::app(false).base("").build(&relative).await.unwrap();
    let home = std::fs::read_to_string(relative.join("index.html")).unwrap();
    assert!(home.contains("href=\"attributes/\""), "{home}");
    assert!(home.contains("href=\"_perk/assets/"), "{home}");
    let nested = std::fs::read_to_string(relative.join("head/notes/index.html")).unwrap();
    assert!(nested.contains("href=\"../../favicon.svg\""), "{nested}");
    std::fs::remove_dir_all(&relative).ok();

    let r = router().await;
    let served = send(&r, get("/snapshot/__data.json", None)).await;
    assert_eq!(served.status, StatusCode::OK);
    assert_eq!(served.body, file);
    assert_eq!(served.header("cache-control"), "public, max-age=300");
}

#[tokio::test]
async fn components_render_on_the_server() {
    let r = router().await;
    let home = send(&r, get("/", None)).await;
    assert_eq!(home.inner("site-footer"), "Perk test pages", "a layout can import a component");
    assert!(!home.body.contains("<script"), "a static component adds no script");

    let page = send(&r, get("/components", None)).await;
    assert_eq!(page.inner("app-header"), "A &amp; B");
    assert!(strip_scope(&page.inner("intro")).contains("<h2>Hello</h2>"));
    assert_eq!(page.inner("inside"), "A card body.");
    assert!(page.body.contains("id=\"note-form\""));
    assert!(page.body.contains("action=\"/form/echo\""));
    assert!(page.body.contains("value=\"a&lt;b&gt;\""));
    assert!(page.body.contains("name=\"_csrf\""), "a form component gets the CSRF field");
    assert!(!page.body.contains("<script"), "these components are static");

    let zero = send(&r, get("/ticks", None)).await;
    assert_eq!(strip_markers(&zero.inner("ticks")), "0");
    assert!(!zero.body.contains("id=\"tick-msg\""));
    let two = send(&r, get("/ticks-2", None)).await;
    assert_eq!(strip_markers(&two.inner("ticks")), "2");
    assert_eq!(strip_markers(&two.inner("tick-msg")), "ticked 2");
}

fn attr_in_tag(html: &str, id: &str, attr: &str) -> String {
    let at = html.find(&format!("id=\"{id}\"")).unwrap_or_else(|| panic!("no element with id {id}"));
    let start = html[..at].rfind('<').unwrap();
    let end = at + html[at..].find('>').unwrap();
    let tag = &html[start..=end];
    let marker = format!("{attr}=\"");
    let s = tag.find(&marker).unwrap_or_else(|| panic!("{id} has no {attr}: {tag}")) + marker.len();
    tag[s..s + tag[s..].find('"').unwrap()].to_owned()
}

#[tokio::test]
async fn scoped_styles_stay_on_their_file_and_globals_cross_it() {
    let r = router().await;
    let page = send(&r, get("/scoped", None)).await;
    let page_id = attr_in_tag(&page.body, "page-copy", "data-perk");
    let chip_id = attr_in_tag(&page.body, "outer", "data-perk");
    let layout_id = attr_in_tag(&page.body, "site-layout", "data-perk");
    assert_ne!(page_id, chip_id, "a component does not wear the page's scope");
    assert_ne!(page_id, layout_id, "a layout does not wear the page's scope");
    assert_ne!(chip_id, layout_id);
    assert_eq!(attr_in_tag(&page.body, "page-banner", "data-perk"), page_id);
    assert!(!page.body.contains("id=\"inner\""));

    // The layout's sheet and the page's are separate files; read them all.
    let marker = "rel=\"stylesheet\" href=\"";
    let hrefs: Vec<&str> = page.body.split(marker).skip(1).map(|s| s.split('"').next().unwrap()).collect();
    assert_eq!(hrefs.len(), 2, "layout sheet, then the page's: {hrefs:?}");
    assert!(hrefs[0].starts_with("/_perk/assets/layout."), "{hrefs:?}");
    let mut css = String::new();
    for href in &hrefs {
        let res = send(&r, get(href, None)).await;
        assert_eq!(res.status, StatusCode::OK, "{href}");
        css.push_str(&res.body);
    }
    assert!(css.contains(&format!(".copy[data-perk=\"{page_id}\"]")), "{css}");
    assert!(css.contains(&format!(".copy[data-perk=\"{chip_id}\"]")), "{css}");
    assert!(css.contains(&format!("#site-layout[data-perk=\"{layout_id}\"]")), "{css}");
    assert!(css.contains(".banner { font-weight: 700; }"), "the global rule is not scoped: {css}");
    assert!(!css.contains(".banner[data-perk"), "{css}");

    let on = send(&r, get("/scoped-on", None)).await;
    assert!(on.body.contains("id=\"inner\""));
    assert_eq!(attr_in_tag(&on.body, "inner", "data-perk"), chip_id);
    assert_eq!(attr_in_tag(&on.body, "page-copy", "data-perk"), page_id, "the same style text keeps the same scope");
}

#[tokio::test]
async fn caching_depends_on_what_the_page_read() {
    let r = router().await;
    assert_eq!(send(&r, get("/text", None)).await.header("cache-control"), "no-cache");
    assert_eq!(send(&r, get("/form", None)).await.header("cache-control"), "private, no-store");
    assert!(send(&r, get("/text", None)).await.header("server-timing").starts_with("sources;dur="));
}

#[tokio::test]
async fn receipt_calculations_are_server_only() {
    let r = router().await;
    let res = send(&r, get("/receipt", None)).await;
    assert!(res.body.contains("Wrench &lt;M8&gt;: 25"), "{}", res.body);
    assert!(!res.body.contains("<script"));
    assert!(res.payload().is_none());
}

#[tokio::test]
async fn projected_drafts_share_one_resolver_and_exclude_internal_fields() {
    let app = test_pages::app(false);
    let state = app.state();
    let r = app.into_router().await.unwrap();
    let page = send(&r, get("/editor", None)).await;
    assert_eq!(state.revision.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert!(page.body.contains("value=\"Bravo 0\""));
    assert!(page.body.contains("<strong>Bravo 0</strong>"));
    assert!(!page.body.contains("server only"));
    let initial = page.payload().unwrap();
    assert_eq!(initial["s"]["records"]["items"][1], serde_json::json!({"id":2, "title":"Bravo 0"}));
    let reload = send(&r, get("/editor/__data.json?__only=records", None)).await;
    assert_eq!(reload.status, StatusCode::OK);
    let next: serde_json::Value = serde_json::from_str(&reload.body).unwrap();
    assert_eq!(next["s"]["records"]["items"][1], serde_json::json!({"id":2, "title":"Bravo 1"}));
    assert!(!reload.body.contains("server only"));
}

#[tokio::test]
async fn shipping_helpers_only_project_the_stock_count() {
    let router = router().await;
    let page = send(&router, get("/shipping", None)).await;
    let expected = serde_json::json!({"shipping": {"stock": 7}});
    assert_eq!(page.payload().unwrap()["s"], expected);
    for client in ["web", "native"] {
        let url = format!("/shipping/__data.json?__client={client}");
        let response = send(&router, get(&url, None)).await;
        assert_eq!(response.status, StatusCode::OK);
        let data: serde_json::Value = serde_json::from_str(&response.body).unwrap();
        assert_eq!(data["s"], expected);
    }
    assert!(!page.body.contains("1234"));
}

#[tokio::test]
async fn responsive_assets_are_immutable_and_follow_the_static_base() {
    use tower::ServiceExt;
    let router = router().await;
    let html = send(&router, get("/static", None)).await.body;
    for text in ["<picture", "image/avif", "image/webp", "width=\"8\"", "height=\"4\""] {
        assert!(html.contains(text), "{html}");
    }
    assert_eq!(html.matches("sizes=\"8px\"").count(), 3);
    assert!(!html.contains("<script"));
    let files = test_pages::generated::manifest().public.into_iter()
        .filter(|p| p.path.starts_with("/_perk/assets/file.")).collect::<Vec<_>>();
    assert!(files.len() >= 6);
    for file in &files {
        assert!(html.contains(file.path));
        let r = router.clone().oneshot(get(file.path, None)).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()["cache-control"], "public, max-age=31536000, immutable");
        assert_eq!(r.headers()["content-type"], file.content_type);
    }
    let dir = std::env::temp_dir().join(format!("perk-picture-{}", std::process::id()));
    for (base, prefix) in [("/demo", "/demo/"), ("", "../")] {
        test_pages::app(false).base(base).build(&dir).await.unwrap();
        let html = std::fs::read_to_string(dir.join("static/index.html")).unwrap();
        for file in &files {
            let name = file.path.trim_start_matches('/');
            assert!(html.contains(&format!("{prefix}{name}")), "{html}");
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), file.body);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
