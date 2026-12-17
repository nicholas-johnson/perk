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
async fn journal_is_static() {
    for path in ["/", "/about", "/posts/first-light"] {
        let (status, body) = get(path).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("<script"));
    }
    assert!(get("/").await.1.contains("/posts/first-light"));
}
