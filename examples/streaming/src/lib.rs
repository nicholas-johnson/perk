use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

#[derive(Default)]
pub struct AppState {
    pub pending: AtomicUsize,
    pub started: AtomicUsize,
}

pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState::default())
}

pub mod sources {
    use super::*;
    type Ctx = perk::RequestContext<AppState>;

    #[derive(serde::Serialize)]
    pub struct Feed {
        pub items: Vec<&'static str>,
    }

    struct Pending<'a>(&'a AtomicUsize);
    impl Drop for Pending<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub async fn activity(ctx: &Ctx) -> Result<Feed, perk::Error> {
        ctx.started.fetch_add(1, Ordering::SeqCst);
        ctx.pending.fetch_add(1, Ordering::SeqCst);
        let _pending = Pending(&ctx.pending);
        tokio::time::sleep(Duration::from_millis(500)).await;
        Ok(Feed {
            items: vec!["Opened a book", "Added a bookmark", "Saved a note"],
        })
    }

    pub async fn quick(_: &Ctx) -> Result<Feed, perk::Error> {
        tokio::time::sleep(Duration::from_millis(80)).await;
        Ok(Feed { items: vec!["Ready"] })
    }

    pub async fn failed(ctx: &Ctx) -> Result<Feed, perk::Error> {
        activity(ctx).await?;
        Err(perk::Error::Upstream("internal details".into()))
    }

    pub async fn access(ctx: &Ctx) -> Result<Feed, perk::Error> {
        ctx.require_user()?;
        Ok(Feed { items: vec![] })
    }
}
