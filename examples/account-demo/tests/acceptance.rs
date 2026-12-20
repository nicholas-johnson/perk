//! The four acceptance properties from the design proposal, run against the
//! real router (no network, no browser). Browser behaviour is checked
//! separately; see the README.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

struct Res {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: String,
}

impl Res {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
    fn cookie(&self) -> Option<String> {
        let c = self.headers.get(header::SET_COOKIE)?.to_str().unwrap();
        Some(c.split(';').next().unwrap().to_owned())
    }
    fn csrf(&self) -> String {
        let marker = "name=\"_csrf\" value=\"";
        let start = self.body.find(marker).expect("page has a CSRF field") + marker.len();
        self.body[start..start + 64].to_owned()
    }
}

async fn send(router: &Router, req: Request<Body>) -> Res {
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Res { status, headers, body }
}

fn get(path: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::get(path).header(header::HOST, "localhost");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}

fn post(path: &str, cookie: Option<&str>, form: &str) -> Request<Body> {
    let mut b = Request::post(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::from(form.to_owned())).unwrap()
}

/// Builds the app and keeps a handle on the upstream call counters.
async fn setup() -> (Router, Arc<account_demo::AppState>) {
    let app = account_demo::app(Duration::ZERO, false);
    let state = app.state();
    (app.into_router().await.unwrap(), state)
}

async fn sign_in(router: &Router, user: &str) -> String {
    let login = send(router, get("/login", None)).await;
    let anon = login.cookie().expect("login page starts a session for its CSRF token");
    let res = send(router, post("/login", Some(&anon), &format!("user={user}&_csrf={}", login.csrf()))).await;
    assert_eq!(res.status, StatusCode::SEE_OTHER);
    let cookie = res.cookie().expect("sign-in issues a new session cookie");
    assert_ne!(cookie, anon, "session id rotates at sign-in");
    cookie
}

// 1. The article builds to a static file and ships zero JavaScript when it has
//    no interactions.
#[tokio::test]
async fn article_builds_to_static_html_without_javascript() {
    let app = account_demo::app(Duration::ZERO, true);
    let article = app.routes().iter().find(|r| r.path == "/article").unwrap();
    assert!(article.prerender);
    assert_eq!(article.js_bytes, 0);

    let dir = std::env::temp_dir().join(format!("perk-build-{}", std::process::id()));
    let report = app.build(&dir).await.unwrap();
    assert!(report.files.contains(&"article/index.html".to_owned()));
    let html = std::fs::read_to_string(dir.join("article/index.html")).unwrap();
    assert!(strip_scope(&html).contains("<h1>Why render on the server?</h1>"));
    assert!(!html.contains("<script"), "static article must not load scripts");
    assert!(html.contains("rel=\"stylesheet\""));
    std::fs::remove_dir_all(&dir).ok();

    let (router, _) = setup().await;
    let res = send(&router, get("/article", None)).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.header("cache-control"), "public, max-age=300");
    assert!(!res.body.contains("<script"));
}

// 2. An authenticated request returns the correct greeting in raw HTML.
//    Connecting the browser handlers causes no second account read.
#[tokio::test]
async fn account_greeting_is_in_raw_html_and_read_once() {
    let (router, state) = setup().await;
    let cookie = sign_in(&router, "alice").await;
    let svc = &state.accounts_service;
    let before = svc.account_reads.load(Ordering::SeqCst);

    let res = send(&router, get("/account", Some(&cookie))).await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(strip_scope(&res.body).contains("<h1>Hello, Alice Liddell</h1>"), "{}", res.body);
    assert_eq!(svc.account_reads.load(Ordering::SeqCst) - before, 1, "one upstream read per page");

    // The editor's initial value travels in the page; only the field it needs.
    let payload = res.body.split("id=\"perk-payload\">").nth(1).unwrap().split("</script>").next().unwrap();
    let json: serde_json::Value = serde_json::from_str(payload).unwrap();
    assert_eq!(json["s"]["account"], serde_json::json!({ "displayName": "Alice Liddell" }));
    assert!(!res.body.contains("alice@example.com"), "upstream-only fields stay on the server");

    // The browser module never asks for the account: it is server-loaded, so
    // it arrives in the payload, and the module only names client sources.
    let js_url = res.body.split("<script type=\"module\" src=\"").nth(1).unwrap().split('"').next().unwrap();
    let js = send(&router, get(js_url, None)).await.body;
    assert!(!js.contains("source: \"account\""), "the module never loads the account");
    assert!(js.contains("source: \"activity\""));
    assert_eq!(svc.account_reads.load(Ordering::SeqCst) - before, 1);
    // `/_perk/source/{name}` is gone; page data lives under the page.
    let old = send(&router, get("/_perk/source/account", Some(&cookie))).await;
    assert_eq!(old.status, StatusCode::NOT_FOUND);

    // `__data.json` returns what the HTML was rendered from, projected the same way.
    let data = send(&router, get("/account/__data.json", Some(&cookie))).await;
    assert_eq!(data.status, StatusCode::OK);
    assert_eq!(data.header("content-type"), "application/json");
    let json: serde_json::Value = serde_json::from_str(&data.body).unwrap();
    assert_eq!(json, serde_json::json!({ "s": { "account": { "displayName": "Alice Liddell" } } }));
    assert!(!data.body.contains("alice@example.com"), "unread view fields never leave the server");
    assert_eq!(data.header("cache-control"), "private, no-store");
    assert_eq!(data.header("vary"), "Cookie");
    assert!(data.header("server-timing").starts_with("sources;dur="));
    assert_eq!(svc.account_reads.load(Ordering::SeqCst) - before, 2);

    // Personalised responses stay out of shared caches.
    assert_eq!(res.header("cache-control"), "private, no-store");
    assert_eq!(res.header("vary"), "Cookie");
    assert!(res.header("server-timing").starts_with("sources;dur="));
}

#[tokio::test]
async fn signed_out_visitors_are_sent_to_sign_in() {
    let (router, _) = setup().await;
    let res = send(&router, get("/account", None)).await;
    assert_eq!(res.status, StatusCode::SEE_OTHER);
    assert_eq!(res.header("location"), "/login?next=/account");
}

// 3. Opening activity issues one same-origin request. Two signed-in users
//    receive only their own data through both the HTML and API paths.
#[tokio::test]
async fn users_only_see_their_own_data() {
    let (router, state) = setup().await;
    let alice = sign_in(&router, "alice").await;
    let bob = sign_in(&router, "bob").await;

    let a_html = send(&router, get("/account", Some(&alice))).await.body;
    let b_html = send(&router, get("/account", Some(&bob))).await.body;
    assert!(a_html.contains("Hello, Alice Liddell") && !a_html.contains("Bob"));
    assert!(b_html.contains("Hello, Bob Marley") && !b_html.contains("Alice"));

    // What the browser fetches when "Show recent activity" is clicked.
    const ACTIVITY: &str = "/account/__data.json?__only=activity";
    let before = state.accounts_service.activity_reads.load(Ordering::SeqCst);
    let account_before = state.accounts_service.account_reads.load(Ordering::SeqCst);
    let a_api = send(&router, get(ACTIVITY, Some(&alice))).await;
    let b_api = send(&router, get(ACTIVITY, Some(&bob))).await;
    assert_eq!(state.accounts_service.activity_reads.load(Ordering::SeqCst) - before, 2);
    assert_eq!(state.accounts_service.account_reads.load(Ordering::SeqCst), account_before, "`__only` runs only the named source");
    assert_eq!(a_api.status, StatusCode::OK);
    assert_eq!(a_api.header("cache-control"), "private, no-store");
    assert_eq!(a_api.header("vary"), "Cookie");
    let a: serde_json::Value = serde_json::from_str(&a_api.body).unwrap();
    let b: serde_json::Value = serde_json::from_str(&b_api.body).unwrap();
    assert_eq!(a["s"].as_object().unwrap().len(), 1, "only the named source: {a}");
    assert_eq!(a["s"]["activity"]["items"].as_array().unwrap().len(), 3);
    assert_eq!(b["s"]["activity"]["items"].as_array().unwrap().len(), 2);
    assert!(!a_api.body.contains("payment method") && !b_api.body.contains("invoice"));
    assert!(!a_api.body.contains("accountId") && !a_api.body.contains("account_id"), "unread view fields are not serialised");

    // No session: JSON 401, not a redirect.
    let anon = send(&router, get(ACTIVITY, None)).await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anon.header("content-type"), "application/json");
    assert_eq!(anon.body, r#"{"error":"Please sign in."}"#);
    // A source the page does not load is a JSON 400.
    let other = send(&router, get("/account/__data.json?__only=nope", Some(&alice))).await;
    assert_eq!(other.status, StatusCode::BAD_REQUEST);
    assert!(other.body.contains("no source `nope`"), "{}", other.body);
    // A page without sources has no data endpoint.
    assert_eq!(send(&router, get("/article/__data.json", None)).await.status, StatusCode::NOT_FOUND);
    // A cross-site request is refused even with a cookie.
    let cross = Request::get(ACTIVITY)
        .header(header::COOKIE, &alice)
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&router, cross).await.status, StatusCode::FORBIDDEN);
}

// 4. Saving a profile works through an ordinary form action and the next page
//    response reflects the upstream change.
#[tokio::test]
async fn saving_the_profile_updates_upstream_and_the_next_page() {
    let (router, state) = setup().await;
    let cookie = sign_in(&router, "alice").await;
    let page = send(&router, get("/account", Some(&cookie))).await;
    let token = page.csrf();

    let res = send(&router, post("/account/profile", Some(&cookie), &format!("name=Alice+L.&_csrf={token}"))).await;
    assert_eq!(res.status, StatusCode::SEE_OTHER);
    assert_eq!(res.header("location"), "/account");

    let next = send(&router, get("/account", Some(&cookie))).await;
    assert!(strip_scope(&next.body).contains("<h1>Hello, Alice L.</h1>"));
    let rec = state.accounts_service.get("alice").await.unwrap();
    assert_eq!(rec.display_name, "Alice L.");
}

#[tokio::test]
async fn profile_save_refreshes_only_the_current_users_account() {
    let (router, state) = setup().await;
    let cookie = sign_in(&router, "alice").await;
    let page = send(&router, get("/account/profile", Some(&cookie))).await;
    let svc = &state.accounts_service;
    let reads = || (svc.account_reads.load(Ordering::SeqCst), svc.activity_reads.load(Ordering::SeqCst));
    assert_eq!(reads(), (1, 0));
    let activity = "/account/profile/__data.json?__only=activity";
    let account = "/account/profile/__data.json?__only=account";
    assert!(send(&router, get(activity, Some(&cookie))).await.body.contains("invoice"));
    for (i, name) in ["First", "Second"].iter().enumerate() {
        let mut req = post("/account/profile", Some(&cookie), &format!("name={name}&_csrf={}", page.csrf()));
        req.headers_mut().insert("perk-client", "enhanced".parse().unwrap());
        let result = send(&router, req).await;
        assert_eq!(result.status, StatusCode::OK);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&result.body).unwrap(), serde_json::json!({"type":"success"}));
        assert_eq!(reads(), (i + 1, 1), "the mutation itself reads neither source");
        let refreshed = send(&router, get(account, Some(&cookie))).await;
        assert_eq!(serde_json::from_str::<serde_json::Value>(&refreshed.body).unwrap(),
            serde_json::json!({"s":{"account":{"displayName":name}}}));
        assert_eq!(reads(), (i + 2, 1));
    }
    let logout = post("/logout", Some(&cookie), &format!("_csrf={}", page.csrf()));
    assert_eq!(send(&router, logout).await.status, StatusCode::SEE_OTHER);
    assert_eq!(send(&router, get(account, Some(&cookie))).await.status, StatusCode::UNAUTHORIZED);
    let bob = sign_in(&router, "bob").await;
    let next = send(&router, get(account, Some(&bob))).await;
    assert!(next.body.contains("Bob Marley") && !next.body.contains("Second"));
}

#[tokio::test]
async fn profile_action_rejects_forged_and_invalid_posts() {
    let (router, state) = setup().await;
    let cookie = sign_in(&router, "alice").await;
    let token = send(&router, get("/account", Some(&cookie))).await.csrf();

    let missing = send(&router, post("/account/profile", Some(&cookie), "name=Mallory")).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let mut forged = post("/account/profile", Some(&cookie), &format!("name=Mallory&_csrf={token}"));
    forged.headers_mut().insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&router, forged).await.status, StatusCode::FORBIDDEN);

    let empty = send(&router, post("/account/profile", Some(&cookie), &format!("name=++&_csrf={token}"))).await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);

    assert_eq!(state.accounts_service.get("alice").await.unwrap().display_name, "Alice Liddell");
}

/// A signed-in session written before the process stops is still the same
/// session afterwards: the account page, and a form posted with the old CSRF
/// token.
#[tokio::test]
async fn signed_in_session_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("perk-sessions-{}", perk::random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sessions.json");

    let (cookie, token) = {
        let app = account_demo::app(Duration::ZERO, false)
            .session_store(perk::SessionStore::persistent(&path));
        let router = app.into_router().await.unwrap();
        let cookie = sign_in(&router, "alice").await;
        let page = send(&router, get("/account", Some(&cookie))).await;
        assert_eq!(page.status, StatusCode::OK);
        assert!(strip_scope(&page.body).contains("<h1>Hello, Alice Liddell</h1>"), "{}", page.body);
        (cookie, page.csrf())
    };

    let app = account_demo::app(Duration::ZERO, false).session_store(perk::SessionStore::persistent(&path));
    let router = app.into_router().await.unwrap();
    let again = send(&router, get("/account", Some(&cookie))).await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(strip_scope(&again.body).contains("<h1>Hello, Alice Liddell</h1>"), "{}", again.body);
    assert_eq!(again.csrf(), token, "the CSRF token is the one issued before the restart");
    assert!(again.cookie().is_none(), "a restart does not rotate the session id");

    let saved = send(&router, post("/account/profile", Some(&cookie), &format!("name=Alice+L.&_csrf={token}"))).await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER);
    assert_eq!(saved.header("location"), "/account");
    let next = send(&router, get("/account", Some(&cookie))).await;
    assert!(strip_scope(&next.body).contains("<h1>Hello, Alice L.</h1>"), "{}", next.body);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn user_text_is_escaped_in_html_and_payload() {
    let (router, _) = setup().await;
    let cookie = sign_in(&router, "alice").await;
    let token = send(&router, get("/account", Some(&cookie))).await.csrf();
    let evil = "%3C%2Fscript%3E%3Cimg+src%3Dx+onerror%3Dalert(1)%3E";
    send(&router, post("/account/profile", Some(&cookie), &format!("name={evil}&_csrf={token}"))).await;

    let body = send(&router, get("/account", Some(&cookie))).await.body;
    assert!(body.contains("Hello, &lt;/script&gt;&lt;img src=x onerror=alert(1)&gt;"));
    assert!(!body.contains("<img"));
    assert_eq!(body.matches("</script>").count(), 2, "only the payload and module tags close");
}

#[tokio::test]
async fn a_native_client_signs_in_with_a_bearer_token() {
    let (router, _) = setup().await;
    let req = Request::post("/login")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("perk-client", "native")
        .body(Body::from("user=alice"))
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.header("content-type"), "application/json");
    let json: serde_json::Value = serde_json::from_str(&res.body).unwrap();
    assert_eq!(json["redirect"], "/account");
    let token = json["token"].as_str().expect("the session id comes back in the body");
    assert!(!token.is_empty());

    let page = send(
        &router,
        Request::get("/account").header(header::HOST, "localhost").header(header::AUTHORIZATION, format!("Bearer {token}")).body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Alice Liddell"), "{}", page.body);

    // The phone's account screen reads the same source with the same token.
    let native = |token: Option<&str>| {
        let mut req = Request::get("/account/__data.json?__client=native").header(header::HOST, "localhost").header("perk-client", "native");
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        req.body(Body::empty()).unwrap()
    };
    let data = send(&router, native(Some(token))).await;
    assert_eq!(data.status, StatusCode::OK, "{}", data.body);
    let json: serde_json::Value = serde_json::from_str(&data.body).unwrap();
    assert_eq!(json["s"]["account"], serde_json::json!({ "displayName": "Alice Liddell" }), "only what the screen reads is sent");
    // Signed out, it is told so, and opens `[server] login_path`.
    let signed_out = send(&router, native(None)).await;
    assert_eq!(signed_out.status, StatusCode::UNAUTHORIZED);
    assert_eq!(signed_out.header("content-type"), "application/json");

    // The same profile action returns the native result shape to both apps.
    let profile = |fields: &'static str| Request::post("/account/profile")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("perk-client", "native")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(fields)).unwrap();
    let invalid = send(&router, profile("name=+")).await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    let failure: serde_json::Value = serde_json::from_str(&invalid.body).unwrap();
    assert_eq!(failure["values"]["name"], " ");
    assert!(failure["errors"]["name"].is_string());
    let saved = send(&router, profile("name=Alice+Mobile")).await;
    assert_eq!(saved.status, StatusCode::OK);
    let result: serde_json::Value = serde_json::from_str(&saved.body).unwrap();
    assert_eq!(result, serde_json::json!({"redirect":"/account", "token":token}));
    assert!(send(&router, native(Some(token))).await.body.contains("Alice Mobile"));

    // Signing out ends the session the token named.
    let out = Request::post("/logout")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("perk-client", "native")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let out = send(&router, out).await;
    assert_eq!(out.status, StatusCode::OK, "{}", out.body);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&out.body).unwrap()["redirect"], "/");
    assert_eq!(send(&router, native(Some(token))).await.status, StatusCode::UNAUTHORIZED);

    let unknown = send(&router, get("/account/__data.json?__client=phone", None)).await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert!(unknown.body.contains("unknown client"), "{}", unknown.body);

    // A browser form still needs a same-origin request and the CSRF token.
    let mut cross_site = post("/login", None, "user=alice");
    cross_site.headers_mut().insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&router, cross_site).await.status, StatusCode::FORBIDDEN);
    let expired = send(&router, post("/login", None, "user=alice")).await;
    assert_eq!(expired.status, StatusCode::BAD_REQUEST);
    assert!(!expired.body.contains("\"token\""));
}

/// Drops ` data-perk="…"` so an assertion about a tag can ignore scoping.
fn strip_scope(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    let needle = " data-perk=\"";
    while let Some(at) = rest.find(needle) {
        out.push_str(&rest[..at]);
        let value = at + needle.len();
        let end = value + rest[value..].find('"').unwrap() + 1;
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[tokio::test]
async fn operations_validate_inputs_and_isolate_queries_and_sessions() {
    use serde_json::{json, Value};
    let (router, _) = setup().await;
    let alice = sign_in(&router, "alice").await;
    let bob = sign_in(&router, "bob").await;
    let command = "/_perk/command/save_digest";
    let query = "/_perk/query";
    let req = |url: &str, cookie: &str, input: Value| {
        Request::post(url)
            .header(header::HOST, "localhost")
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, "http://localhost")
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .body(Body::from(input.to_string())).unwrap()
    };
    let responses = |r: Res| {
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_eq!(r.header("cache-control"), "no-store");
        serde_json::from_str::<Value>(&r.body).unwrap()
    };
    let anon = send(&router, req(command, "", json!({"days":2}))).await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
    let mut cross = req(command, &alice, json!({"days":4}));
    cross.headers_mut().insert(header::ORIGIN, "https://example.org".parse().unwrap());
    assert_eq!(send(&router, cross).await.status, StatusCode::FORBIDDEN);
    let mut plain = req(command, &alice, json!({"days":4}));
    plain.headers_mut().insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
    assert_eq!(send(&router, plain).await.status, StatusCode::BAD_REQUEST);
    for invalid in [json!([3]), json!({"days":"3"}), json!({"days":3,"id":"bob"}), json!({"days":-1}), json!({"days":8})] {
        assert_eq!(send(&router, req(command, &alice, invalid)).await.status, StatusCode::BAD_REQUEST);
    }
    let saved = send(&router, req(command, &alice, json!({"days":3}))).await;
    assert_eq!(responses(saved), json!({"days":3}));
    let batch = json!([["viewer",{}],["save_digest",{"days":5}],["digest",{}]]);
    for (cookie, name, days) in [(&alice, "Alice Liddell", 3), (&bob, "Bob Marley", 7)] {
        let result = responses(send(&router, req(query, cookie, batch.clone())).await);
        assert_eq!(result[0], json!({"value":{"name":name}}));
        assert_eq!(result[1]["status"], 400, "queries cannot invoke commands");
        assert_eq!(result[2], json!({"value":{"days":days}}));
    }
    let oversized = Value::Array(vec![json!(["viewer",{}]); 33]);
    assert_eq!(send(&router, req(query, &alice, oversized)).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn logout_revokes_other_tabs_and_rejects_stale_forms_after_an_identity_change() {
    let (router, _) = setup().await;
    let alice = sign_in(&router, "alice").await;
    let profile = send(&router, get("/account/profile", Some(&alice))).await;
    assert_eq!(profile.header("cache-control"), "private, no-store");
    let token = profile.csrf();
    let public = send(&router, get("/article", Some(&alice))).await;
    assert_eq!(public.header("cache-control"), "public, max-age=300");
    assert!(public.cookie().is_none());
    assert!(!public.body.contains(&token));
    let logout = send(&router, post("/logout", Some(&alice), &format!("_csrf={token}"))).await;
    assert_eq!(logout.status, StatusCode::SEE_OTHER);
    let data = "/account/__data.json?__only=account";
    assert_eq!(send(&router, get(data, Some(&alice))).await.status, StatusCode::UNAUTHORIZED);

    let bob = sign_in(&router, "bob").await;
    let stale = post("/account/profile", Some(&bob), &format!("_csrf={token}&name=Stale"));
    assert_eq!(send(&router, stale).await.status, StatusCode::BAD_REQUEST);
    let current = send(&router, get(data, Some(&bob))).await;
    assert_eq!(current.header("cache-control"), "private, no-store");
    assert!(current.body.contains("Bob Marley"));
    assert!(!current.body.contains("Alice"));
}

#[tokio::test]
async fn static_article_and_stylesheet_work_below_a_base_path() {
    let dir = std::env::temp_dir().join(format!("perk-subpath-{}", std::process::id()));
    let app = account_demo::app(Duration::ZERO, true).base("/preview");
    app.build(&dir).await.unwrap();
    let html = std::fs::read_to_string(dir.join("article/index.html")).unwrap();
    assert!(html.contains("href=\"/preview/"));
    for href in html.split("href=\"").skip(1).map(|part| part.split('"').next().unwrap()) {
        if href.starts_with('/') {
            assert!(href == "/preview" || href.starts_with("/preview/"), "{href}");
        }
    }
    let css = html.split("href=\"/preview/").skip(1)
        .map(|part| part.split('"').next().unwrap()).find(|path| path.ends_with(".css")).unwrap();
    assert!(dir.join(css).is_file());
    std::fs::remove_dir_all(dir).unwrap();
}
