use std::path::PathBuf;
use std::time::Duration;

#[tokio::main]
async fn main() {
    // rustkit.toml as it was at build time, with RUSTKIT_* overrides.
    let config = rustkit::config!().unwrap_or_else(|e| {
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
            // Under `rustkit dev` this adopts the dev server's socket instead.
            let listener = rustkit::dev::listener(addr).await.expect("bind");
            let local = listener.local_addr().expect("local address");
            let secure = config.server.secure_cookies.unwrap_or(!local.ip().is_loopback());
            // Imitate a 25 ms round trip to the accounts service. Sessions
            // and the login path come from rustkit.toml.
            let app = account_demo::app(Duration::from_millis(25), secure).configure(&config);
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
