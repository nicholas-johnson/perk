//! Request helpers for testing one browser cookie and one native token against a single router.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;

pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let cookie = res
        .headers()
        .get("set-cookie")
        .map_or("", |c| c.to_str().unwrap())
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let status = res.status();
    let body = to_bytes(res.into_body(), 100_000).await.unwrap();
    (status, cookie, String::from_utf8(body.to_vec()).unwrap())
}

pub async fn web(app: &Router, cookie: &str) -> (String, String, String) {
    let (status, fresh, html) = send(
        app,
        Request::get("/")
            .header("host", "localhost")
            .header("cookie", cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csrf = html
        .split("name=\"_csrf\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    (
        if fresh.is_empty() {
            cookie.into()
        } else {
            fresh
        },
        csrf,
        html,
    )
}

pub fn post(path: &str, data: String, cookie: Option<&str>, token: Option<&str>) -> Request<Body> {
    let mut req = Request::post(path)
        .header("host", "localhost")
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        req = req
            .header("origin", "http://localhost")
            .header("cookie", cookie);
    } else {
        req = req.header("perk-client", "native");
        if let Some(token) = token {
            req = req.header("authorization", format!("Bearer {token}"));
        }
    }
    req.body(Body::from(data)).unwrap()
}
