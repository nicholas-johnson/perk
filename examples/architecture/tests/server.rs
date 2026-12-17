use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use tower::ServiceExt;

async fn call(app: &axum::Router, method: &str, path: &str, status: u16) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), status, "{path}");
    String::from_utf8(to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn endpoint_dispatch_and_fallback() {
    let router = architecture_demo::app().into_router().await.unwrap();
    assert_eq!(call(&router, "GET", "/api/status", 200).await, "0");
    assert_eq!(call(&router, "POST", "/api/status", 200).await, "1");
    assert_eq!(call(&router, "GET", "/api/status", 200).await, "1");
    call(&router, "DELETE", "/api/status", 405).await;
    assert!(
        call(&router, "GET", "/api/unknown", 404)
            .await
            .contains("Catalogue page missing")
    );
}

#[tokio::test]
async fn structured_arguments() {
    let router = architecture_demo::app().into_router().await.unwrap();
    assert!(
        call(&router, "GET", "/server?filter=bad&per=4", 200)
            .await
            .contains("Page 3 of 15 (one, two, three)")
    );
    assert!(
        call(&router, "GET", "/__data.json?__only=results", 200)
            .await
            .contains("Page 1 of 25 (books, maps)")
    );
    call(
        &router,
        "GET",
        "/__data.json?__only=results&filter=bad",
        400,
    )
    .await;
}

#[tokio::test]
async fn dynamic_action_conflicts_are_checked_at_startup() {
    let path = format!("/api/{}", "status");
    let result = architecture_demo::app()
        .action(&path, |_, _| async { Ok(perk::Redirect::to("/")) })
        .into_router()
        .await;
    assert!(matches!(result, Err(perk::Error::Internal(message)) if message.contains("conflicts")));
}
