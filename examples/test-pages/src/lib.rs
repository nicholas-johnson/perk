//! Small pages, each exercising one feature of the compiler and runtime.
//!
//! `tests/pages.rs` checks what the server sends. `tests/parity.rs` runs each
//! page's browser module in Node and checks it renders the same HTML as Rust.

pub mod sources;

use std::sync::Mutex;

use perk::{Error, Form, Redirect};

/// Generated from `src/routes/**/*.perk` by `build.rs`.
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

#[derive(Default)]
pub struct AppState {
    /// The last message posted to `/form/echo`.
    pub last_message: Mutex<String>,
    pub revision: std::sync::atomic::AtomicUsize,
}

async fn echo(ctx: perk::RequestContext<AppState>, form: Form) -> Result<Redirect, Error> {
    let msg = form.get("message").unwrap_or("").trim();
    if msg.is_empty() || msg.chars().count() > 200 {
        return Err(Error::BadRequest("Message must be 1 to 200 characters.".into()));
    }
    *ctx.last_message.lock().unwrap() = msg.to_owned();
    Ok(Redirect::to("/form"))
}

pub fn app(secure_cookies: bool) -> perk::App<AppState> {
    use generated::page_head__slug_::Params as HeadParams;
    perk::App::new(generated::manifest(), AppState::default())
        .secure_cookies(secure_cookies)
        .action("/form/echo", echo)
        // `head/[slug]` is prerendered for these two posts; others render per request.
        .entries(|_state| async { Ok(vec![HeadParams { slug: "hello".into() }, HeadParams { slug: "notes".into() }]) })
        .prerendered_file("/sitemap.txt", "text/plain; charset=utf-8", |f| async move { Ok(f.pages().join("\n")) })
        .file("/now.txt", "text/plain; charset=utf-8", |f| async move { Ok(format!("last message: {}", f.state().last_message.lock().unwrap())) })
}
