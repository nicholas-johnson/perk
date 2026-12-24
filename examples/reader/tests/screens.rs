//! Evaluate the exact installed screen documents against native server projections.
//! The browser fixture tests inject messages directly and cannot catch a page
//! expression returning a boolean where the document expects a string.
use axum::{Router, body::Body, http::Request};
use http_body_util::BodyExt;
use perk_native_spec::{
    DataEntry, Loaded, Resolved, Screen, from_json,
    route::{Route, Target, data_url, form_encode, target},
};
use serde_json::{Value, json};
use tower::ServiceExt;

fn open(path: &str) -> Screen {
    let manifest: Value = serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/perk_native/screens.json"
    )))
    .unwrap();
    let screens = manifest["screens"].as_array().unwrap();
    let routes: Vec<_> = screens
        .iter()
        .map(|s| Route {
            path: s["path"].as_str().unwrap().into(),
            params: serde_json::from_value(s["params"].clone()).unwrap(),
            optional: serde_json::from_value(s["optional"].clone()).unwrap(),
        })
        .collect();
    let Target::Screen { route, params, .. } = target(&routes, "/", path) else {
        panic!("missing installed screen for {path}");
    };
    Screen::open(&screens[route]["document"], &params.into_iter().collect()).unwrap()
}

fn widget<'a>(view: &'a Resolved, kind: &str, attr: &str, value: &str) -> &'a Value {
    fn find<'a>(nodes: &'a [Value], matches: &impl Fn(&Value) -> bool) -> Option<&'a Value> {
        nodes.iter().find_map(|node| {
            if matches(node) {
                return Some(node);
            }
            find(node["children"].as_array()?, matches)
        })
    }
    find(&view.tree, &|n| {
        n["widget"] == kind && n["attrs"][attr] == value
    })
    .unwrap_or_else(|| panic!("missing {kind} {attr}={value}"))
}

fn follow(from: &str, path: &str) -> Screen {
    let view = open(from).resolve(&[]);
    let button = widget(&view, "Button", "href", path);
    open(button["attrs"]["href"].as_str().unwrap())
}

fn send(screen: &mut Screen, view: &Resolved, widget: &Value, event: &str, text: &str) {
    assert!(
        screen.dispatch(view, widget["id"].as_str().unwrap(), event, Some(text)),
        "missing {event}"
    );
}

async fn request(app: &Router, path: &str, token: &str, fields: &[(&str, &str)]) -> Value {
    let mut req = Request::builder()
        .method(if fields.is_empty() { "GET" } else { "POST" })
        .uri(path)
        .header("host", "localhost")
        .header("perk-client", "native")
        .header("content-type", "application/x-www-form-urlencoded");
    if !token.is_empty() {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    if path == "/save" {
        req = req.header("perk-save", "1");
    }
    let form = form_encode(
        &fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<Vec<_>>(),
    );
    let response = app
        .clone()
        .oneshot(req.body(Body::from(form)).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "{path}");
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

async fn login(app: &Router) -> String {
    let reply = request(app, "/login", "", &[("user", "ada")]).await;
    reply["token"].as_str().unwrap().into()
}

async fn load(app: &Router, path: &str, screen: &mut Screen, token: &str) -> Vec<DataEntry> {
    let data = request(app, &data_url(path, &[], None), token, &[]).await;
    screen
        .resolve(&[])
        .sources
        .iter()
        .map(|s| {
            assert_eq!(s["load"], "server");
            let name = s["name"].as_str().unwrap();
            DataEntry {
                source: name.to_owned(),
                args: serde_json::from_value(s["args"].clone()).unwrap(),
                loaded: Loaded::Value(from_json(&data["s"][name])),
            }
        })
        .collect()
}

fn web<'a>(view: &'a Resolved, id: &str) -> &'a Value {
    &widget(view, "WebView", "id", id)["attrs"]
}

#[tokio::test]
async fn catalogue_to_chapter_preserves_strings_and_limits_the_preview() {
    let app = reader::app().into_router().await.unwrap();
    follow("/", "/work");
    for (slug, count) in [
        ("coast", 36),
        ("fragment", 12),
        ("journey", 2000),
        ("preview", 1),
    ] {
        let path = format!("/chapter/{slug}");
        let mut screen = follow("/work", &path);
        assert_eq!(screen.params["slug"], slug);
        let data = load(&app, &path, &mut screen, "").await;
        let view = screen.resolve(&data);
        let attrs = web(&view, "body");
        assert_eq!(attrs["value-restore"], "");
        assert_eq!(attrs["asset"], "reader.html");
        let raw = attrs["value-chapter"].as_str().unwrap();
        let chapter: Value = serde_json::from_str(raw).unwrap();
        assert_eq!(chapter["id"], slug);
        assert_eq!(chapter["paragraphs"].as_array().unwrap().len(), count);
        assert_eq!(chapter["preview"], slug == "preview");
        if slug == "preview" {
            assert!(!raw.contains("compass"));
        }
        if slug == "fragment" {
            assert_eq!(chapter["paragraphs"][1]["id"], "");
        }
        assert!(
            widget(&view, "Preference", "key", slug)["attrs"]
                .get("action")
                .is_none()
        );
    }
}

#[tokio::test]
async fn local_anchor_wins_over_saved_position_including_backward_edits() {
    let app = reader::app().into_router().await.unwrap();
    let token = login(&app).await;
    let saved = json!({"chapter":"coast","index":9,"id":"p10"}).to_string();
    let local = json!({"chapter":"coast","index":2,"id":"p3"}).to_string();
    request(
        &app,
        "/save",
        &token,
        &[("key", "coast"), ("value", &saved), ("write_id", "1")],
    )
    .await;
    let path = "/chapter/coast";
    let mut screen = follow("/work", path);
    let data = load(&app, path, &mut screen, &token).await;
    let view = screen.resolve(&data);
    assert_eq!(web(&view, "body")["value-restore"], saved);
    let pref = widget(&view, "Preference", "key", "coast");
    assert_eq!(pref["attrs"]["action"], "/save");
    send(&mut screen, &view, pref, "input", &local);
    let restored = screen.resolve(&data);
    assert_eq!(web(&restored, "body")["value-restore"], local);
    let body = widget(&restored, "WebView", "id", "body");
    send(&mut screen, &restored, body, "position", &saved);
    let updated = screen.resolve(&data);
    assert_eq!(
        widget(&updated, "Preference", "key", "coast")["attrs"]["value"],
        saved
    );
    assert_eq!(widget(&updated, "WebView", "id", "body")["id"], body["id"]);
}

#[tokio::test]
async fn editor_opens_empty_and_saved_drafts_and_tracks_acknowledgements() {
    let app = reader::app().into_router().await.unwrap();
    let token = login(&app).await;
    let mut screen = follow("/work", "/editor");
    let empty = load(&app, "/editor", &mut screen, &token).await;
    assert_eq!(web(&screen.resolve(&empty), "editor")["value-open"], "");
    let saved = json!({"text":"One\nعربي & <text>","revision":"r1"}).to_string();
    request(
        &app,
        "/save",
        &token,
        &[("key", "draft"), ("value", &saved), ("write_id", "r1")],
    )
    .await;
    let data = load(&app, "/editor", &mut screen, &token).await;
    let view = screen.resolve(&data);
    assert_eq!(web(&view, "editor")["value-open"], saved);
    assert_eq!(web(&view, "editor")["guard"], "confirm");
    let erased = json!({"text":"","revision":"r2"}).to_string();
    send(
        &mut screen,
        &view,
        widget(&view, "WebView", "id", "editor"),
        "edit",
        &erased,
    );
    let edited = screen.resolve(&data);
    let pref = widget(&edited, "Preference", "key", "draft");
    assert_eq!(pref["attrs"]["value"], erased);
    assert_eq!(web(&edited, "editor")["value-open"], erased);
    assert_eq!(web(&edited, "editor")["value-ack"], "");
    // A late acknowledgement must not overwrite the newer outgoing value.
    send(&mut screen, &edited, pref, "saved", &saved);
    let late = screen.resolve(&data);
    assert_eq!(web(&late, "editor")["value-open"], erased);
    assert_eq!(web(&late, "editor")["value-ack"], saved);
    send(&mut screen, &late, pref, "saved", &erased);
    let acknowledged = screen.resolve(&data);
    assert_eq!(web(&acknowledged, "editor")["value-ack"], erased);
}
