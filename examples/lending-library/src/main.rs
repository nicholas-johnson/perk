#[tokio::main]
async fn main() {
    let config = perk::config!().expect("perk.toml");
    let addr = std::env::args()
        .nth(2)
        .unwrap_or_else(|| config.server.addr.clone());
    let listener = perk::dev::listener(&addr).await.expect("bind");
    let local = listener.local_addr().unwrap();
    let router = lending_library::app()
        .secure_cookies(!local.ip().is_loopback())
        .configure(&config)
        .into_router()
        .await
        .expect("build library");
    println!("listening on http://{local}");
    axum::serve(listener, router).await.unwrap();
}
