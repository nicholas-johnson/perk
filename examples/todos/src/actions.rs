//! Form posts. The framework has already checked the origin and the CSRF token.

use perk::{Error, Form, Redirect};

type Ctx = perk::RequestContext<crate::AppState>;

fn back(form: &Form) -> Redirect {
    let path = match form.get("show").map(str::trim) {
        Some("open") => "/?show=open",
        Some("done") => "/?show=done",
        _ => "/",
    };
    Redirect::to(path)
}

/// The session that owns the list. A browser always has one here: its form
/// carried the session's CSRF token. A phone's first action has none, so
/// one is opened, and the phone is sent its id to keep as a token.
fn owner(ctx: &Ctx) -> Result<String, Error> {
    let _token = ctx.csrf_token();
    ctx.session_id()
        .ok_or_else(|| Error::BadRequest("Open the list and try again.".into()))
}

fn task_text(form: &Form) -> Result<String, Error> {
    let text = form.get("text").unwrap_or("").trim();
    let len = text.chars().count();
    if len == 0 || len > 200 || text.chars().any(char::is_control) {
        return Err(Error::BadRequest(
            "A task needs 1 to 200 characters.".into(),
        ));
    }
    Ok(text.to_owned())
}

pub async fn add(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    let key = owner(&ctx)?;
    ctx.board.add(&key, task_text(&form)?);
    Ok(back(&form))
}

pub async fn toggle(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    let key = owner(&ctx)?;
    if let Some(id) = form.get("id").and_then(|s| s.parse().ok()) {
        ctx.board.toggle(&key, id);
    }
    Ok(back(&form))
}

pub async fn delete(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    let key = owner(&ctx)?;
    if let Some(id) = form.get("id").and_then(|s| s.parse().ok()) {
        ctx.board.delete(&key, id);
    }
    Ok(back(&form))
}

pub async fn clear(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    let key = owner(&ctx)?;
    ctx.board.clear_done(&key);
    Ok(back(&form))
}
