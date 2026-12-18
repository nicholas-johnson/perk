use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use http_body_util::BodyExt;
use std::sync::atomic::Ordering;
use std::task::Poll;
use tower::ServiceExt;

async fn get(router: &axum::Router, path: &str) -> Response<Body> {
    router
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn text(body: Body) -> String {
    String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

#[tokio::test]
async fn disconnect_drops_the_pending_resolver() {
    let app = streaming_demo::app();
    let state = app.state();
    let router = app.into_router().await.unwrap();
    let response = get(&router, "/streaming").await;
    assert_eq!(response.headers()["x-accel-buffering"], "no");
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let mut body = response.into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let first = std::str::from_utf8(&first).unwrap();
    assert!(first.contains("<h1 id=\"heading\">Recent activity</h1>"));
    assert!(!first.contains("<ul") && !first.contains("<footer"));
    assert_eq!(state.started.load(Ordering::SeqCst), 0);
    // Poll once without relying on a timing threshold or spawning a task.
    std::future::poll_fn(|cx| {
        assert!(std::pin::pin!(body.frame()).as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    assert_eq!(state.pending.load(Ordering::SeqCst), 1);
    drop(body);
    assert_eq!(state.pending.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn streamed_html_matches_buffered_and_late_failure_is_inline() {
    let router = streaming_demo::app().into_router().await.unwrap();
    let (streamed, buffered, failure) = tokio::join!(
        get(&router, "/streaming"),
        get(&router, "/buffered"),
        get(&router, "/failure")
    );
    assert_eq!(streamed.status(), StatusCode::OK);
    assert!(!buffered.headers().contains_key("x-accel-buffering"));
    assert_eq!(failure.status(), StatusCode::OK);
    let (html, buffered, failed) = tokio::join!(
        text(streamed.into_body()),
        text(buffered.into_body()),
        text(failure.into_body())
    );
    assert_eq!(
        html.split_whitespace().collect::<Vec<_>>(),
        buffered.split_whitespace().collect::<Vec<_>>()
    );
    assert!(!html.contains("<script"));
    assert!(html.contains("Saved a note") && !html.contains("fallback"));
    assert!(failed.contains("Activity unavailable."));
    assert!(failed.contains("<footer>End of activity</footer>"));
    assert!(!failed.contains("internal details"));
    assert_eq!(
        get(&router, "/streaming/__data.json").await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn access_is_decided_before_starting_the_stream() {
    let app = streaming_demo::app();
    let state = app.state();
    let router = app.into_router().await.unwrap();
    let response = get(&router, "/protected").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()["location"], "/login?next=/protected");
    assert!(!text(response.into_body()).await.contains("Recent activity"));
    assert_eq!(state.started.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn parallel_shell_precedes_results_and_owns_every_future() {
    let app = streaming_demo::app();
    let state = app.state();
    let router = app.into_router().await.unwrap();
    let response = get(&router, "/parallel").await;
    assert_eq!(response.headers()["x-accel-buffering"], "no");
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let mut body = response.into_body();
    let shell = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let shell = std::str::from_utf8(&shell).unwrap();
    assert_eq!(shell.matches("data-perk-slot").count(), 3);
    assert!(shell.contains("<footer>") && !shell.contains("</body>"));
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(std::str::from_utf8(&first).unwrap().contains("Ready"));
    assert_eq!(state.pending.load(Ordering::SeqCst), 2);
    drop(body);
    assert_eq!(state.pending.load(Ordering::SeqCst), 0);
    let html = text(get(&router, "/parallel").await.into_body()).await;
    assert!(html.contains("Saved a note") && html.contains("Activity unavailable."));
    assert!(!html.contains("internal details"));
    assert!(html.trim_end().ends_with("</body>\n</html>"));
}

#[tokio::test]
async fn only_active_parallel_sections_allocate_slots_or_load_javascript() {
    let app = streaming_demo::app();
    let state = app.state();
    let router = app.into_router().await.unwrap();
    let none = text(get(&router, "/conditional/none").await.into_body()).await;
    assert!(none.contains("Optional activity"));
    assert!(!none.contains("<script") && !none.contains("data-perk-slot"));
    let quick = text(get(&router, "/conditional/summary").await.into_body()).await;
    assert_eq!(quick.matches("<script").count(), 1);
    assert!(quick.contains(r#"data-perk-slot="0""#));
    assert!(quick.contains(r#"data-perk-chunk="0""#));
    assert!(quick.contains("Ready") && !quick.contains("data-perk-slot=\"1\""));
    assert_eq!(state.started.load(Ordering::SeqCst), 0);
    assert_eq!(
        get(&router, "/parallel/__data.json").await.status(),
        StatusCode::NOT_FOUND
    );
}
