pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

pub mod sources;

#[derive(Default)]
pub struct AppState {
    // Public demo only. Production receipts must survive server restarts.
    receipts: std::sync::Mutex<std::collections::HashSet<(String, String)>>,
}

#[tokio::main]
async fn main() {
    let config = perk::config!().expect("perk.toml");
    let addr = std::env::args()
        .nth(2)
        .unwrap_or_else(|| config.server.addr.clone());
    let listener = perk::dev::listener(&addr).await.expect("bind");
    println!(
        "native controls on http://{}",
        listener.local_addr().unwrap()
    );
    let app = perk::App::new(generated::manifest(), AppState::default())
        .action("/demo/credits", |ctx, _| async move {
            ctx.login("demo");
            ctx.insert("active", "A")?;
            Ok(perk::Redirect::to("/profile"))
        })
        .action("/demo/switch", |ctx, form| async move {
            ctx.require_profile("active")?;
            let Some(id @ ("A" | "B")) = form.get("id") else {
                return Err(perk::Error::Forbidden);
            };
            ctx.insert("active", id)?;
            Ok(perk::Redirect::to("/profile"))
        })
        .command("/demo/suggest", |_, body| async move {
            // Echo synthetic values without persisting drafts.
            Ok(serde_json::json!({"status":"success", "data":{"id":body["id"],"draft":body["draft"]}}))
        })
        .command("/demo/spend", |ctx, body| async move {
            sources::receipt(ctx, body, true)
        })
        .command("/demo/receipt", |ctx, body| async move {
            sources::receipt(ctx, body, false)
        })
        .stream_upload("/demo/document", |ctx, mut form| async move {
            ctx.require_profile("active")?;
            let invalid = |_| perk::Error::BadRequest("Invalid multipart upload".into());
            let mut file = form
                .next_field()
                .await
                .map_err(invalid)?
                .ok_or_else(|| perk::Error::BadRequest("Choose a document".into()))?;
            if file.name() != Some("document") || file.file_name().is_none() {
                return Err(perk::Error::BadRequest("Expected a document".into()));
            }
            let mut total = 0;
            while let Some(bytes) = file.chunk().await.map_err(invalid)? {
                total += bytes.len();
                if total > 50 * 1024 * 1024 {
                    return Err(perk::Error::BadRequest("Document exceeds 50 MiB".into()));
                }
            }
            drop(file);
            if form.next_field().await.map_err(invalid)?.is_some() {
                return Err(perk::Error::BadRequest("Choose a single file".into()));
            }
            Ok(())
        })
        .action("/photo", receive_photo)
        .upload_command("/demo/store", |_, form| async move {
            let Some(file) = form.file("image") else {
                return Err(perk::Error::BadRequest("Choose an image".into()));
            };
            if file.bytes.is_empty() {
                return Err(perk::Error::BadRequest("Choose an image".into()));
            }
            Ok(serde_json::json!({"status":"success","data":{"bytes": file.bytes.len()}}))
        })
        // Public demonstration identities only. Never attach real records.
        .action("/demo/first", |ctx, _| async move {
            ctx.login("first");
            Ok(perk::Redirect::to("/offline"))
        })
        .action("/demo/second", |ctx, _| async move {
            ctx.login("second");
            Ok(perk::Redirect::to("/offline"))
        })
        .action("/demo/out", |ctx, _| async move {
            ctx.logout();
            Ok(perk::Redirect::to("/offline"))
        })
        .download("/private/guide", |ctx| async move {
            let owner = ctx.require_user()?;
            let line = format!(
                "Field guide for the {} demo account. Look for tracks by the river.\n",
                owner.id
            );
            Ok(line.repeat(32_768))
        })
        .configure(&config);
    axum::serve(listener, app.into_router().await.expect("routes"))
        .await
        .expect("serve");
}

// Exercise the upload transport without retaining personal data.
async fn receive_photo(
    _: perk::RequestContext<AppState>,
    form: perk::Form,
) -> Result<perk::Redirect, perk::Error> {
    if form.file("photo").is_none_or(|f| f.bytes.is_empty()) {
        return Err(perk::Error::BadRequest("Choose an image".into()));
    }
    Ok(perk::Redirect::to("/media"))
}

#[tokio::test]
async fn editor_arguments_and_handler_projection_reach_the_server() {
    use axum::{body::{Body, to_bytes}, http::Request};
    use tower::ServiceExt;

    let app = perk::App::new(generated::manifest(), AppState::default());
    assert_eq!(app.native_screens(), include_str!(concat!(env!("OUT_DIR"), "/perk_native/screens.json")));
    let router = app.into_router().await.unwrap();
    for id in ["A", "B"] {
        let request = Request::get(format!("/editors/__data.json?__client=native&__only=original&id={id}"))
            .header("host", "localhost")
            .header("perk-client", "native")
            .body(Body::empty()).unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["s"], serde_json::json!({"original":{"paragraph":{"original_text":format!("Original {id}")}}}));
    }
}
