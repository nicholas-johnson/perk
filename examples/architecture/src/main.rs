#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let addr = match args.next().as_deref() {
        None | Some("serve") => args.next().unwrap_or_else(|| "127.0.0.1:3030".into()),
        Some("build") => {
            let out = args.next().expect("output directory");
            architecture_demo::app()
                .base("/docs")
                .build(std::path::Path::new(&out))
                .await
                .unwrap();
            return;
        }
        Some(other) => panic!("unexpected argument: {other}"),
    };
    let router = architecture_demo::app().into_router().await.unwrap();
    let listener = perk::dev::listener(&addr).await.unwrap();
    println!("listening on http://{}", listener.local_addr().unwrap());
    axum::serve(listener, router).await.unwrap();
}
