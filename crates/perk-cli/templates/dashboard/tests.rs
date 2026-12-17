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
async fn requires_a_session() {
    let (status, body) = get("/dashboard").await;
    assert!(status.is_redirection());
    assert!(!body.contains("Wayfinding"));
    assert!(get("/").await.1.contains("Open demo dashboard"));
}

#[tokio::test]
async fn demo_session_renders_projects() {
    let router = {{crate}}::app(false).into_router().await.unwrap();
    let request = Request::post("/enter").header("host", "localhost")
        .header("perk-client", "native")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::empty()).unwrap();
    let reply = router.clone().oneshot(request).await.unwrap();
    let bytes = reply.into_body().collect().await.unwrap().to_bytes();
    let auth: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let token = auth["token"].as_str().unwrap();
    let request = Request::get("/dashboard").header("cookie", format!("perk_session={token}"))
        .body(Body::empty()).unwrap();
    let reply = router.oneshot(request).await.unwrap();
    let bytes = reply.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&bytes).contains("Wayfinding"));
}
