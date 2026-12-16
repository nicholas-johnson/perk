#[tokio::main]
async fn main() {
    // perk.toml as it was at build time, with PERK_* overrides.
    let config = perk::config!().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let addr = std::env::args().nth(1).unwrap_or_else(|| config.server.addr.clone());
    let app = test_pages::app(config.server.secure_cookies.unwrap_or(false)).configure(&config);
    let router = app.into_router().await.expect("prerender failed");
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    println!("test pages on http://{}", listener.local_addr().unwrap());
    axum::serve(listener, router).await.unwrap();
}
