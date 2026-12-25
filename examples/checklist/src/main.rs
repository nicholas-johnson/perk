//! The two buttons intentionally select public demo accounts.
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}
pub struct AppState {
    tasks: perk::collection::Collection,
    messages: perk::collection::Collection,
}

#[tokio::main]
async fn main() {
    let config = perk::config!().expect("perk.toml");
    let addr = std::env::args()
        .nth(2)
        .unwrap_or_else(|| config.server.addr.clone());
    let listener = perk::dev::listener(&addr).await.expect("bind");
    let state = AppState {
        messages: perk::collection::Collection::partitioned(
            "threads",
            200,
            Some(std::time::Duration::from_secs(86400)),
        )
        .expect("open messages"),
        tasks: perk::collection::Collection::open(
            "checklist.json",
            100,
            Some(std::time::Duration::from_secs(86400)),
        )
        .expect("open checklist")
        .attachments(16 * 1024 * 1024, true)
        .independent(&["done", "starred"]),
    };
    let app = perk::App::new(generated::manifest(), state)
        .action("/join", |ctx, fields| async move {
            let Some(team @ ("red" | "blue")) = fields.get("team") else {
                return Err(perk::Error::Forbidden);
            };
            ctx.login(team);
            Ok(perk::Redirect::to("/"))
        })
        .action("/leave", |ctx, _| async move {
            ctx.logout();
            Ok(perk::Redirect::to("/"))
        })
        .download_bytes("/attachments/{id}", |ctx, path| async move {
            let owner = ctx.require_user()?.id;
            ctx.tasks
                .attachment(&owner, path.trim_start_matches("/attachments/"))
        })
        .command("/messages", |ctx, req| async move {
            let owner = ctx.require_user()?.id;
            ctx.messages.wait(&owner, &req).await;
            if ctx.revalidate_user()?.id != owner {
                return Err(perk::Error::Forbidden);
            }
            ctx.messages.sync(&owner, &req, |r| {
                r["body"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 4096)
            })
        })
        .command("/sync", |ctx, req| async move {
            let owner = ctx.require_user()?.id;
            ctx.tasks.wait(&owner, &req).await;
            if ctx.revalidate_user()?.id != owner {
                return Err(perk::Error::Forbidden);
            }
            ctx.tasks.sync(&owner, &req, |r| {
                r["title"]
                    .as_str()
                    .is_some_and(|t| !t.trim().is_empty() && t.len() <= 500)
                    && r["done"].is_boolean()
                    && r["starred"].is_boolean()
            })
        })
        .configure(&config);
    println!("listening on http://{}", listener.local_addr().unwrap());
    axum::serve(listener, app.into_router().await.expect("build"))
        .await
        .unwrap();
}
