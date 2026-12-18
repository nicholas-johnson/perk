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
