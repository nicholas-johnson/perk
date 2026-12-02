//! Builds or serves perk-rs.com.
//!
//! `cargo run -p site -- build [dir] [--allow-broken-links]` writes the static
//! site (default: `[build] dist` in perk.toml, relative to the current
//! directory). `cargo run -p site -- serve [addr]` serves it from memory.

use std::path::PathBuf;

use site::{AppState, app, markdown};

#[tokio::main]
async fn main() {
    let config = perk::config!().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let allow_broken = args.iter().any(|a| a == "--allow-broken-links");
    args.retain(|a| a != "--allow-broken-links");

    let state = AppState::load(&AppState::root()).unwrap_or_else(|errors| {
        for e in &errors {
            eprintln!("{e}\n");
        }
        eprintln!("site build failed with {} error(s)", errors.len());
        std::process::exit(1);
    });
    let (docs, tutorials) = (state.docs.len(), state.tutorials.len());
    let app = app(state).configure(&config).allow_broken_links(allow_broken);

    match args.first().map(String::as_str) {
        Some("build") if args.len() <= 2 => {
            let out = args.get(1).map_or_else(|| config.build.dist.clone(), PathBuf::from);
            if out.exists() {
                std::fs::remove_dir_all(&out).unwrap_or_else(|e| panic!("clearing {}: {e}", out.display()));
            }
            let report = app.build(&out).await.unwrap_or_else(|e| {
                eprintln!("site build failed: {e}");
                std::process::exit(1);
            });
            let pages = report.files.iter().filter(|f| f.ends_with(".html")).count();
            let samples = markdown::SAMPLES.load(std::sync::atomic::Ordering::Relaxed);
            println!("built {pages} pages ({docs} docs, {tutorials} tutorials), compiled {samples} perk samples, into {}", out.display());
        }
        Some("serve") | None if args.len() <= 2 => {
            let addr = args.get(1).unwrap_or(&config.server.addr);
            let listener = perk::dev::listener(addr).await.expect("bind");
            let local = listener.local_addr().expect("local address");
            let router = app.into_router().await.unwrap_or_else(|e| {
                eprintln!("{e}");
                std::process::exit(1);
            });
            println!("listening on http://{local}");
            axum::serve(listener, router).await.unwrap();
        }
        _ => {
            eprintln!("usage: site build [out-dir] [--allow-broken-links]\n       site serve [addr]");
            std::process::exit(2);
        }
    }
}
