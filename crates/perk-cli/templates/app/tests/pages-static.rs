//! What the server sends. Run with `cargo test`.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn get(path: &str) -> (StatusCode, String) {
    let router = {{crate}}::app(false).into_router().await.unwrap();
    let res = router.oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn every_route_renders() {
    for r in {{crate}}::app(false).routes() {
        let (status, body) = get(r.path).await;
        assert_eq!(status, StatusCode::OK, "{}", r.path);
        assert!(body.starts_with("<!doctype html>"), "{}", r.path);
        assert!(r.prerender, "{} is prerendered", r.path);
    }
}

#[tokio::test]
async fn the_home_page_ships_no_javascript() {
    let (_, body) = get("/").await;
    assert!(!body.contains("<script"));
    assert!(body.contains("output = \"static\"") || body.contains("static Perk site"));
}

#[tokio::test]
async fn about_is_prerendered_html() {
    let (_, body) = get("/about").await;
    assert!(body.contains("<h1>About</h1>"), "{body}");
    assert!(!body.contains("<script"));
}
