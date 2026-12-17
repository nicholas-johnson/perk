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
    let app = perk::App::new(generated::manifest(), AppState).configure(&config);
    axum::serve(listener, app.into_router().await.expect("routes"))
        .await
        .expect("serve");
}
