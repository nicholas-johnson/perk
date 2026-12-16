//! Data sources: a stable name, a typed view, and a resolver.
//!
//! The compiler calls these directly during server rendering. Each page that
//! loads a source also gets `GET {page}/__data.json`, which runs the same
//! resolvers with the same session and returns only the fields the page's
//! templates read. Templates read fields in camelCase (`data.displayName`);
//! the views keep their Rust names.

use perk::Error;
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct AccountView {
    pub display_name: String,
    /// No template reads this, so neither the page nor `__data.json` sends it.
    pub email: String,
}

pub async fn account(ctx: &Ctx) -> Result<AccountView, Error> {
    let user = ctx.require_user()?;
    let record = ctx.accounts_service.get(&user.id).await?;
    Ok(AccountView { display_name: record.display_name, email: record.email })
}

#[derive(Serialize)]
pub struct ActivityView {
    pub items: Vec<ActivityItem>,
}

#[derive(Serialize)]
pub struct ActivityItem {
    pub description: String,
    /// Unread by templates, so it stays on the server.
    pub account_id: String,
}

pub async fn activity(ctx: &Ctx) -> Result<ActivityView, Error> {
    let user = ctx.require_user()?;
    let records = ctx.accounts_service.activity(&user.id).await?;
    Ok(ActivityView { items: records.into_iter().map(|r| ActivityItem { description: r.description, account_id: r.account_id }).collect() })
}

#[derive(Serialize)]
pub struct Preferences {
    pub days: u32,
}

pub async fn preferences(ctx: &Ctx) -> Result<Preferences, Error> {
    ctx.require_user()?;
    Ok(Preferences {
        days: ctx.get("digest_days").and_then(|s| s.parse().ok()).unwrap_or(7),
    })
}
