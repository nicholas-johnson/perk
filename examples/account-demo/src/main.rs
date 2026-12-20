use std::path::PathBuf;
use std::time::Duration;

#[tokio::main]
async fn main() {
    // perk.toml as it was at build time, with PERK_* overrides.
    let config = perk::config!().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("build") => {
            let out = args.get(1).map_or_else(|| config.build.dist.clone(), PathBuf::from);
            let app = account_demo::app(Duration::ZERO, true).configure(&config);
            let report = app.build(&out).await.expect("build failed");
            println!("{:<12} {:<8} {:>10} {:>10}", "route", "mode", "JS bytes", "CSS bytes");
            for r in app.routes() {
                let mode = if r.prerender { "static" } else { "request" };
                println!("{:<12} {:<8} {:>10} {:>10}", r.path, mode, r.js_bytes, r.css_bytes);
            }
            println!("\nwrote {} files to {}", report.files.len(), out.display());
        }
        Some("serve") | None => {
            let addr = args.get(1).unwrap_or(&config.server.addr);
            // Under `perk dev` this adopts the dev server's socket instead.
            let listener = perk::dev::listener(addr).await.expect("bind");
            let local = listener.local_addr().expect("local address");
            let secure = config.server.secure_cookies.unwrap_or(!local.ip().is_loopback());
            let service = match std::env::var("DEMO_ACCOUNTS_ADDR") {
                Ok(addr) => account_demo::upstream::AccountsService::http(
                    addr.parse().expect("DEMO_ACCOUNTS_ADDR must be a loopback IP:port"),
                ).expect("invalid accounts service"),
                Err(std::env::VarError::NotPresent) => account_demo::upstream::AccountsService::demo(Duration::from_millis(25)),
                Err(e) => panic!("invalid DEMO_ACCOUNTS_ADDR: {e}"),
            };
            let app = account_demo::with_service(service, secure).configure(&config);
            let router = app.into_router().await.expect("prerender failed");
            println!("listening on http://{local}");
            axum::serve(listener, router).await.unwrap();
        }
        Some(other) => {
            eprintln!("unknown command `{other}`; use `serve [addr]` or `build [dir]`");
            std::process::exit(2);
        }
    }
}
