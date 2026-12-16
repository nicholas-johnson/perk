use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn get(router: &axum::Router, url: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::get(url)
        .header("host", "localhost")
        .body(Body::empty())
        .unwrap();
    let (parts, body) = router.clone().oneshot(request).await.unwrap().into_parts();
    let html = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (parts.status, parts.headers, html)
}

#[tokio::test]
async fn matched_pages_agree_with_the_crawler_and_the_native_manifest() {
    let app = navigation_demo::app();
    let manifest: serde_json::Value = serde_json::from_str(&app.native_screens()).unwrap();
    let screens = manifest["screens"].as_array().unwrap();
    for pattern in ["/", "/book/new", "/book/{id=int}", "/book/{slug}"] {
        assert!(
            screens.iter().any(|screen| screen["path"] == pattern),
            "{pattern}"
        );
    }
    let dir = std::env::temp_dir().join(format!("perk-catalogue-{}", perk::random_token()));
    app.build(&dir).await.unwrap();
    let router = app.into_router().await.unwrap();
    for (url, text) in [
        ("/book/new", "New arrivals"),
        ("/book/42/", "Book 42"),
        ("/book/essays", "Collection essays"),
        ("/book/history/2026", "Archive history/2026"),
    ] {
        let (status, _, html) = get(&router, url).await;
        assert_eq!(status, StatusCode::OK, "{url}");
        let file = dir.join(url.trim_matches('/')).join("index.html");
        let built = std::fs::read_to_string(&file).unwrap_or_else(|err| panic!("{file:?} {err}"));
        for page in [&html, &built] {
            assert!(page.contains(text), "{page}");
            assert!(page.contains("id=\"library\""));
            assert_eq!(page.contains("id=\"shelf\""), url != "/book/new");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();

    for (url, to) in [
        ("/book/42?tab=notes", "/book/42/?tab=notes"),
        ("/preview/?p=2", "/preview?p=2"),
    ] {
        let (status, headers, _) = get(&router, url).await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
        assert_eq!(headers["location"], to);
    }
    let (_, _, reset) = get(&router, "/preview").await;
    assert!(!reset.contains("id=\"brand\"") && !reset.contains("id=\"desk\""));
    let (_, _, catalogue) = get(&router, "/catalogue").await;
    assert!(!catalogue.contains("<script"));
}

#[tokio::test]
async fn nearest_error_page_preserves_status_and_hides_internal_details() {
    let router = navigation_demo::app().into_router().await.unwrap();
    let (status, _, html) = get(&router, "/book/broken").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(html.contains("Library error 502"), "{html}");
    assert!(!html.contains("private catalogue details"));
    let (status, _, json) = get(&router, "/book/broken/__data.json").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(json.contains("unavailable") && !json.contains("private catalogue details"));
    assert_eq!(
        get(&router, "/(library)/book/new").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn shared_note_context_is_projected_per_request() {
    let router = navigation_demo::app().into_router().await.unwrap();
    let (a, b) = tokio::join!(
        get(&router, "/components?initial=First"),
        get(&router, "/components?initial=Second"),
    );
    for ((status, _, html), expected, other) in [(a, "First", "Second"), (b, "Second", "First")] {
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains(&format!("value=\"{expected}\"")));
        assert!(
            html.matches(expected).count() >= 3,
            "input, preview and payload"
        );
        assert!(!html.contains(other) && !html.contains("private metadata"));
    }
}
