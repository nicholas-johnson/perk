pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

pub struct AppState;

#[tokio::main]
async fn main() {
    let config = perk::config!().expect("perk.toml");
    let addr = std::env::args()
        .nth(2)
        .unwrap_or_else(|| config.server.addr.clone());
    let listener = perk::dev::listener(&addr).await.expect("bind");
    println!("native controls on http://{}", listener.local_addr().unwrap());
    let app = perk::App::new(generated::manifest(), AppState)
        .action("/photo", receive_photo)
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
            let line = format!("Field guide for the {} demo account. Look for tracks by the river.\n", owner.id);
            Ok(line.repeat(32_768))
        })
        .configure(&config);
    axum::serve(listener, app.into_router().await.expect("routes"))
        .await
        .expect("serve");
}

// Exercise the upload transport without retaining personal data.
async fn receive_photo(_: perk::RequestContext<AppState>, form: perk::Form) -> Result<perk::Redirect, perk::Error> {
    if form.file("photo").is_none_or(|f| f.bytes.is_empty()) {
        return Err(perk::Error::BadRequest("Choose an image".into()));
    }
    Ok(perk::Redirect::to("/media"))
}
