use axum::{Router, body::Body, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn fetch(router: &Router, path: &str, status: u16) -> String {
    let mut req = Request::get(path).header("host", "localhost");
    if path.ends_with("native") {
        req = req.header("perk-client", "native");
    }
    let res = router
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), status, "{path}");
    String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

#[tokio::test]
async fn catalogue_and_chapters_are_server_rendered() {
    let app = reader::app().into_router().await.unwrap();
    assert!(fetch(&app, "/", 200).await.contains("href=\"/work\""));
    assert!(
        fetch(&app, "/work", 200)
            .await
            .contains("href=\"/chapter/coast\"")
    );
    let page = fetch(&app, "/chapter/coast", 200).await;
    assert!(page.contains("data-id=\"p36\"") && page.contains("&lt;shore&gt;"));
    assert!(!page.contains("<shore>"));
    assert!(
        fetch(&app, "/chapter/fragment", 200)
            .await
            .contains("data-id=\"\"")
    );
    fetch(&app, "/chapter/unknown", 404).await;
}

#[tokio::test]
async fn projections_enforce_the_same_access_boundary() {
    let app = reader::app().into_router().await.unwrap();
    for suffix in ["", "/__data.json", "/__data.json?__client=native"] {
        let get = |slug: &str| format!("/chapter/{slug}{suffix}");
        let long = fetch(&app, &get("journey"), 200).await;
        println!("{suffix:?} {} bytes", long.len());
        assert!(long.contains("Day 2000."));
        let preview = fetch(&app, &get("preview"), 200).await;
        assert!(preview.contains("At dawn") && preview.contains("Beyond the headland"));
        assert!(!preview.contains("compass") && !preview.contains("Day 2000."));
        assert!(
            !fetch(&app, &get("missing"), 502)
                .await
                .contains("fixture unavailable")
        );
    }
}
