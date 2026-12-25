#[tokio::main]
async fn main() {
    let config = perk::config!().expect("perk.toml");
    let addr = std::env::args()
        .nth(2)
        .unwrap_or_else(|| config.server.addr.clone());
    let listener = perk::dev::listener(&addr).await.expect("bind");
    let app = checklist::app(std::path::Path::new(".")).configure(&config);
    println!("listening on http://{}", listener.local_addr().unwrap());
    axum::serve(listener, app.into_router().await.expect("build"))
        .await
        .unwrap();
}
