#[tokio::main]
async fn main() {
    let config = perk::config!().expect("read perk.toml");
    let mut args = std::env::args().skip(1);
    let app = navigation_demo::app().configure(&config);
    match args.next().as_deref() {
        Some("build") => {
            let dir = args.next().unwrap_or_else(|| "dist".into());
            app.build(std::path::Path::new(&dir))
                .await
                .expect("build catalogue");
        }
        Some("serve") | None => {
            let addr = args.next().unwrap_or(config.server.addr);
            let router = app.into_router().await.expect("build router");
            let listener = perk::dev::listener(&addr).await.expect("bind");
            println!("listening on http://{}", listener.local_addr().unwrap());
            axum::serve(listener, router).await.unwrap();
        }
        Some(arg) => panic!("unknown command: {arg}"),
    }
}
