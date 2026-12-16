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

async fn native(
    app: &Router,
    path: &str,
    token: Option<&str>,
    form: Option<&str>,
    status: u16,
) -> serde_json::Value {
    let mut req = Request::builder()
        .method(if form.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header("host", "localhost")
        .header("perk-client", "native")
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    if path == "/save" {
        req = req.header("perk-save", "1");
    }
    let response = app
        .clone()
        .oneshot(req.body(Body::from(form.unwrap_or("").to_owned())).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), status, "{path}");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn writes_are_idempotent_and_isolated_across_logins() {
    let app = reader::app().into_router().await.unwrap();
    let path = "/editor/__data.json?__client=native";
    native(&app, path, None, None, 401).await;
    let one = native(&app, "/login", None, Some("user=ada"), 200).await;
    let token = one["token"].as_str();
    assert!(token.is_some());
    for body in [
        "key=draft&value=old&write_id=1",
        "key=draft&value=new&write_id=2",
        "key=draft&value=old&write_id=1",
    ] {
        let result = native(&app, "/save", token, Some(body), 200).await;
        assert_eq!(result, serde_json::json!({"type":"success"}));
    }
    let two = native(&app, "/login", None, Some("user=ada"), 200).await;
    let other = native(&app, "/login", None, Some("user=lee"), 200).await;
    assert_eq!(
        native(&app, path, two["token"].as_str(), None, 200).await["s"]["draft"]["text"],
        "new"
    );
    assert_eq!(
        native(&app, path, other["token"].as_str(), None, 200).await["s"]["draft"]["text"],
        ""
    );
    native(&app, "/logout", token, Some(""), 200).await;
    native(&app, path, token, None, 401).await;
    native(
        &app,
        "/save",
        token,
        Some("key=draft&value=late&write_id=3"),
        401,
    )
    .await;
}

#[tokio::test]
async fn search_preserves_query_and_pages_forward() {
    let app = reader::app().into_router().await.unwrap();
    let url = "/search/__data.json?__client=native&__only=entries&term=Day+1";
    let first = native(&app, url, None, None, 200).await;
    let rows = &first["s"]["entries"]["items"];
    assert_eq!(rows.as_array().unwrap().len(), 20);
    assert_eq!(rows[0]["id"], "p10");
    let cursor = first["s"]["entries"]["next"].as_str().unwrap();
    let second = native(&app, &format!("{url}&cursor={cursor}"), None, None, 200).await;
    assert_eq!(
        second["s"]["entries"]["items"][0]["id"],
        format!("p{cursor}")
    );
    native(&app, &format!("{url}&cursor=oops"), None, None, 400).await;
}

#[tokio::test]
async fn compatibility_floor_applies_to_native_data_only() {
    let app = reader::app()
        .native_min_version("2.0.0")
        .into_router()
        .await
        .unwrap();
    let path = "/chapter/preview/__data.json?__client=native";
    for (version, status) in [("1.0.0", 426), ("2.0.0", 200)] {
        let res = app
            .clone()
            .oneshot(
                Request::get(path)
                    .header("host", "localhost")
                    .header("perk-client", "native")
                    .header("perk-app-version", version)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), status);
    }
    fetch(&app, "/chapter/preview", 200).await;
}
