#[path = "../../tests/support.rs"]
mod support;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::Value;
use support::{post, send, web};

#[tokio::test]
async fn a_browser_and_phone_cannot_hold_the_same_copy() {
    let app = lending_library::app()
        .secure_cookies(false)
        .into_router()
        .await
        .unwrap();
    let (guest, csrf, _) = web(&app, "").await;
    let (status, cookie, _) = send(
        &app,
        post(
            "/join",
            format!("reader=Alice&_csrf={csrf}"),
            Some(&guest),
            None,
        ),
    )
    .await;
    assert!(status.is_redirection());
    let (cookie, csrf, initial) = web(&app, &cookie).await;
    assert!(initial.contains("Borrow The Tide Atlas"));
    let (_, _, json) = send(&app, post("/join", "reader=Bob".into(), None, None)).await;
    let auth: Value = serde_json::from_str(&json).unwrap();
    let token = auth["token"].as_str().unwrap();
    let alice = |path, revision| {
        post(
            path,
            format!("book=tide&revision={revision}&_csrf={csrf}"),
            Some(&cookie),
            None,
        )
    };
    let bob = |path, revision| {
        post(
            path,
            format!("book=tide&revision={revision}"),
            None,
            Some(token),
        )
    };
    let (a, b) = tokio::join!(
        send(&app, alice("/borrow", 0)),
        send(&app, bob("/borrow", 0))
    );
    assert!(a.0.is_redirection());
    assert_eq!(b.0, StatusCode::OK);
    let (_, _, html) = web(&app, &cookie).await;
    let mine = html.contains("On loan to you");
    let (_, _, data) = send(
        &app,
        Request::get("/__data.json?__client=native")
            .header("authorization", format!("Bearer {token}"))
            .header("perk-client", "native")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let data: Value = serde_json::from_str(&data).unwrap();
    let book = &data["s"]["catalogue"]["books"][0];
    assert_eq!(book["mine"], !mine);
    assert_eq!(book["revision"], 1);
    assert_eq!(book["available"], false);
    assert_eq!(html.contains("Already borrowed"), !mine);
    let (wrong, right) = if mine {
        (bob("/return", 1), alice("/return", 1))
    } else {
        (alice("/return", 1), bob("/return", 1))
    };
    assert_eq!(send(&app, wrong).await.0, StatusCode::FORBIDDEN);
    let returned = send(&app, right).await.0;
    assert!(returned.is_success() || returned.is_redirection());
    assert!(send(&app, alice("/borrow", 0)).await.0.is_redirection());
    assert_eq!(send(&app, bob("/borrow", 0)).await.0, StatusCode::OK);
    assert!(web(&app, &cookie).await.2.contains("Borrow The Tide Atlas"));
}
