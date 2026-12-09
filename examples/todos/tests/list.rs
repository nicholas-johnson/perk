//! Form posts against the real router. Nothing listens on a port.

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
    let body =
        String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Res {
        status,
        headers,
        body,
    }
}

fn get(path: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::get(path).header(header::HOST, "localhost");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}

fn post(path: &str, cookie: &str, form: &str) -> Request<Body> {
    Request::post(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, cookie)
        .body(Body::from(form.to_owned()))
        .unwrap()
}

fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn ids(html: &str) -> Vec<String> {
    let marker = "id=\"task-";
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(marker) {
        let start = i + marker.len();
        let end = rest[start..]
            .find('"')
            .unwrap_or_else(|| panic!("unclosed id in {html}"));
        out.push(rest[start..start + end].to_owned());
        rest = &rest[start + end..];
    }
    out
}

async fn boot() -> Router {
    todos::app(false).into_router().await.unwrap()
}

async fn open(router: &Router) -> (String, String, String) {
    let page = send(router, get("/", None)).await;
    assert_eq!(page.status, StatusCode::OK);
    let cookie = page.cookie().expect("the first visit opens a session");
    (cookie, page.csrf(), page.body)
}

#[tokio::test]
async fn the_empty_list_ships_no_page_script() {
    let router = boot().await;
    let page = send(&router, get("/", None)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body.contains("Nothing on the list yet."),
        "{}",
        page.body
    );
    assert!(page.body.contains("Nothing to do"), "{}", page.body);
    assert!(
        page.body.contains("private, no-store")
            || page.header("cache-control").contains("private, no-store"),
        "{}",
        page.header("cache-control")
    );
    assert!(page.cookie().unwrap().starts_with("perk_session="));
    assert!(
        !page.body.contains("type=\"module\""),
        "a list of forms needs no page module\n{}",
        page.body
    );

    let done = send(&router, get("/?show=done", None)).await;
    assert!(
        done.body.contains("Nothing completed yet."),
        "{}",
        done.body
    );
    let open = send(&router, get("/?show=open", None)).await;
    assert!(open.body.contains("Nothing left open."), "{}", open.body);
}

#[tokio::test]
async fn a_visitor_can_add_complete_filter_clear_and_delete() {
    let router = boot().await;
    let (cookie, mut token, _) = open(&router).await;

    let added = send(
        &router,
        post(
            "/add",
            &cookie,
            &format!("text=Buy+milk&show=all&_csrf={token}"),
        ),
    )
    .await;
    assert_eq!(added.status, StatusCode::SEE_OTHER, "{}", added.body);
    assert_eq!(added.header("location"), "/");

    let page = send(&router, get("/", Some(&cookie))).await;
    token = page.csrf();
    assert!(page.body.contains("Buy milk"), "{}", page.body);
    assert!(page.body.contains("1 left"), "{}", page.body);
    let milk = ids(&page.body);
    assert_eq!(milk.len(), 1, "{}", page.body);

    let added = send(
        &router,
        post(
            "/add",
            &cookie,
            &format!("text=Walk+the+dog&show=all&_csrf={token}"),
        ),
    )
    .await;
    assert_eq!(added.header("location"), "/");
    let page = send(&router, get("/", Some(&cookie))).await;
    token = page.csrf();
    assert!(page.body.contains("2 left"), "{}", page.body);
    let both = ids(&page.body);
    assert_eq!(both.len(), 2, "{}", page.body);
    let dog = both
        .iter()
        .find(|id| id.as_str() != milk[0].as_str())
        .unwrap()
        .clone();

    let toggled = send(
        &router,
        post(
            "/toggle",
            &cookie,
            &format!("id={}&show=all&_csrf={token}", milk[0]),
        ),
    )
    .await;
    assert_eq!(toggled.header("location"), "/");
    let page = send(&router, get("/", Some(&cookie))).await;
    token = page.csrf();
    assert!(page.body.contains("class=\"text done\""), "{}", page.body);
    assert!(page.body.contains("1 left"), "{}", page.body);
    assert!(page.body.contains("Clear completed"), "{}", page.body);

    let open_only = send(&router, get("/?show=open", Some(&cookie))).await;
    assert!(
        open_only.body.contains("Walk the dog"),
        "{}",
        open_only.body
    );
    assert!(!open_only.body.contains("Buy milk"), "{}", open_only.body);
    let done_only = send(&router, get("/?show=done", Some(&cookie))).await;
    assert!(done_only.body.contains("Buy milk"), "{}", done_only.body);
    assert!(
        !done_only.body.contains("Walk the dog"),
        "{}",
        done_only.body
    );

    let cleared = send(
        &router,
        post("/clear", &cookie, &format!("show=open&_csrf={token}")),
    )
    .await;
    assert_eq!(cleared.header("location"), "/?show=open");
    let open_only = send(&router, get("/?show=open", Some(&cookie))).await;
    assert!(
        open_only.body.contains("Walk the dog"),
        "{}",
        open_only.body
    );
    let done_only = send(&router, get("/?show=done", Some(&cookie))).await;
    assert!(
        done_only.body.contains("Nothing completed yet."),
        "{}",
        done_only.body
    );
    assert!(!done_only.body.contains("Buy milk"), "{}", done_only.body);

    token = open_only.csrf();
    let removed = send(
        &router,
        post(
            "/delete",
            &cookie,
            &format!("id={dog}&show=all&_csrf={token}"),
        ),
    )
    .await;
    assert_eq!(removed.header("location"), "/");
    let page = send(&router, get("/", Some(&cookie))).await;
    assert!(
        page.body.contains("Nothing on the list yet."),
        "{}",
        page.body
    );
    assert!(page.body.contains("Nothing to do"), "{}", page.body);
}

#[tokio::test]
async fn visitors_do_not_share_lists() {
    let router = boot().await;
    let (alice, token, _) = open(&router).await;
    send(
        &router,
        post(
            "/add",
            &alice,
            &format!("text=Buy+milk&show=all&_csrf={token}"),
        ),
    )
    .await;
    let bob = send(&router, get("/", None)).await;
    assert!(!bob.body.contains("Buy milk"), "{}", bob.body);
    let alice_page = send(&router, get("/", Some(&alice))).await;
    assert!(alice_page.body.contains("Buy milk"), "{}", alice_page.body);
}

#[tokio::test]
async fn task_text_is_escaped() {
    let router = boot().await;
    let (cookie, token, _) = open(&router).await;
    let text = form_encode("A <script>alert(1)</script>");
    let added = send(
        &router,
        post(
            "/add",
            &cookie,
            &format!("text={text}&show=all&_csrf={token}"),
        ),
    )
    .await;
    assert_eq!(added.status, StatusCode::SEE_OTHER, "{}", added.body);
    let page = send(&router, get("/", Some(&cookie))).await;
    assert!(
        page.body
            .contains("A &lt;script&gt;alert(1)&lt;/script&gt;"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("<script>alert"), "{}", page.body);
}

#[tokio::test]
async fn an_empty_task_is_rejected() {
    let router = boot().await;
    let (cookie, token, _) = open(&router).await;
    let blank = send(
        &router,
        post("/add", &cookie, &format!("text=+++&show=all&_csrf={token}")),
    )
    .await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST, "{}", blank.body);
    assert!(
        blank.body.contains("A task needs 1 to 200 characters."),
        "{}",
        blank.body
    );
    let page = send(&router, get("/", Some(&cookie))).await;
    assert!(
        page.body.contains("Nothing on the list yet."),
        "{}",
        page.body
    );

    let long = "x".repeat(201);
    let too_long = send(
        &router,
        post(
            "/add",
            &cookie,
            &format!("text={long}&_csrf={}", page.csrf()),
        ),
    )
    .await;
    assert_eq!(
        too_long.status,
        StatusCode::BAD_REQUEST,
        "{}",
        too_long.body
    );
}
