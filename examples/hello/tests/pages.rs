//! The first frame the server sends, before any script runs.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn without_comments(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .split_once("-->")
            .map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out
}

fn tag_with_id(html: &str, id: &str) -> String {
    let marker = format!("id=\"{id}\"");
    let at = html
        .find(&marker)
        .unwrap_or_else(|| panic!("no #{id} in {html}"));
    let open = html[..at].rfind('<').unwrap();
    let end = html[at..].find('>').unwrap() + at;
    html[open..=end].to_owned()
}

#[tokio::test]
async fn the_server_sends_hello_world_and_zero() {
    let router = hello::app(false).into_router().await.unwrap();
    let res = router
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body =
        String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    let text = without_comments(&body);

    assert!(body.starts_with("<!doctype html>"));
    assert!(text.contains("<title>Hello</title>"), "{text}");
    assert!(text.contains("Hello, world."), "{text}");
    assert!(text.contains(">Press + to count.<"), "{text}");
    assert!(!text.contains("That's one."), "{text}");

    let output = text.split(r#"id="count""#).nth(1).expect("counter");
    let value = output
        .split_once('>')
        .and_then(|(_, rest)| rest.split_once("</output>"))
        .map(|(v, _)| v.trim());
    assert_eq!(value, Some("0"), "{text}");

    assert!(tag_with_id(&text, "dec").contains("disabled"), "{text}");
    assert!(tag_with_id(&text, "reset").contains("disabled"), "{text}");
    assert!(!tag_with_id(&text, "inc").contains("disabled"), "{text}");
    assert!(
        body.contains("type=\"module\""),
        "the counter loads its page module"
    );
}

#[test]
fn the_same_page_is_a_phone_screen() {
    let screen = hello::generated::manifest()
        .screens
        .into_iter()
        .find(|s| s.path == "/")
        .expect("the home route has a native screen");
    let doc = screen.document;
    assert!(doc.contains("Hello, world."), "{doc}");
    assert!(doc.contains("\"widget\":\"TextField\""), "{doc}");
    assert!(doc.contains("\"widget\":\"Button\""), "{doc}");
    assert!(doc.contains("\"set\":\"count\""), "{doc}");
    assert!(doc.contains("Press + to count."), "{doc}");
    // bind:value reads name and writes the input event's value back to it.
    let screen: serde_json::Value = serde_json::from_str(doc).unwrap();
    let field = screen["tree"][0]["children"][0]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["widget"] == "TextField")
        .unwrap();
    assert_eq!(field["attrs"]["value"]["path"][0], "name");
    let input = &field["on"]["input"];
    assert_eq!(input["set"], "name");
    assert_eq!(input["op"], "=");
    assert!(input["param"].is_string());
    assert_eq!(input["expr"]["path"][0], input["param"]);
    assert!(doc.starts_with(r#"{"v":1,"#), "{doc}");
}

/// The screens a debug app reads from `perk dev` are the ones `perk native`
/// puts inside the app: the compiler's file, byte for byte.
#[test]
fn the_server_and_the_app_hold_the_same_screens() {
    let shipped = include_str!(concat!(env!("OUT_DIR"), "/perk_native/screens.json"));
    assert_eq!(hello::app(false).native_screens(), shipped);
}
