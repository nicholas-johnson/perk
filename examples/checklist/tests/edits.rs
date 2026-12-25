#[path = "../../tests/support.rs"]
mod support;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use support::{post, send, web};

async fn sync(app: &Router, token: &str, command: Value) -> Value {
    let request = Request::post("/sync")
        .header("host", "localhost")
        .header("perk-client", "native")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(command.to_string()))
        .unwrap();
    let (status, _, reply) = send(app, request).await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_str(&reply).unwrap()
}

#[tokio::test]
async fn web_form_and_offline_queue_share_one_revision_history() {
    let dir = std::env::temp_dir().join(perk::random_token());
    std::fs::create_dir(&dir).unwrap();
    let app = checklist::app(&dir)
        .secure_cookies(false)
        .into_router()
        .await
        .unwrap();
    let (guest, csrf, _) = web(&app, "").await;
    let (status, cookie, _) = send(
        &app,
        post(
            "/join",
            format!("team=red&_csrf={csrf}"),
            Some(&guest),
            None,
        ),
    )
    .await;
    assert!(status.is_redirection());
    let (cookie, csrf, _) = web(&app, &cookie).await;
    let (_, _, reply) = send(&app, post("/join", "team=red".into(), None, None)).await;
    let auth: Value = serde_json::from_str(&reply).unwrap();
    let token = auth["token"].as_str().unwrap();
    let initial = sync(&app, token, json!({})).await;
    let owner = initial["data"]["owner"].as_str().unwrap();
    let epoch = &initial["data"]["epoch"];
    let form = |revision, action: &str| {
        post(
            "/task",
            format!(
                "_csrf={csrf}&owner={owner}&epoch={epoch}&id=a&revision={revision}&edit={action}"
            ),
            Some(&cookie),
            None,
        )
    };
    let change = |op: &str, base, patch: Value| json!({"owner":owner, "change":{"id":"a", "op":op, "epoch":epoch, "base":base, "patch":patch}});

    assert!(
        send(&app, form(0, "add&title=Milk"))
            .await
            .0
            .is_redirection()
    );
    let (star, done) = tokio::join!(
        send(&app, form(1, "star")),
        sync(&app, token, change("finish", 1, json!({"done":true})))
    );
    assert!(star.0.is_redirection());
    assert_eq!(done["status"], "success");
    let (_, _, html) = web(&app, &cookie).await;
    assert!(html.contains("Unstar") && html.contains("Reopen"));

    assert!(
        send(&app, form(3, "rename&title=Soy"))
            .await
            .0
            .is_redirection()
    );
    let local = json!({"title":"Oat"});
    let conflict = sync(&app, token, change("rename", 3, local.clone())).await;
    assert_eq!(conflict["status"], "conflict");
    assert_eq!(conflict["data"]["records"][0]["title"], "Soy");
    let applied = sync(&app, token, change("keep", 4, local)).await;
    assert_eq!(applied["status"], "success");
    let html = web(&app, &cookie).await.2;
    assert_eq!(html.matches("<article").count(), 1);
    assert!(html.contains("Oat") && !html.contains("Soy"));
    std::fs::remove_dir_all(dir).unwrap();
}
