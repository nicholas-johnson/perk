//! Only these explicit output fields are part of the browser contract.
use crate::generated::operations::{digest, save_digest, viewer};
use perk::Error;

type Ctx = perk::RequestContext<crate::AppState>;

pub async fn viewer(ctx: Ctx, _: viewer::Input) -> Result<viewer::Output, Error> {
    let account = crate::sources::account(&ctx).await?;
    Ok(viewer::Output {
        name: account.display_name,
    })
}

pub async fn digest(ctx: Ctx, _: digest::Input) -> Result<digest::Output, Error> {
    let prefs = crate::sources::preferences(&ctx).await?;
    Ok(digest::Output { days: prefs.days })
}

pub async fn save_digest(
    ctx: Ctx,
    input: save_digest::Input,
) -> Result<save_digest::Output, Error> {
    ctx.require_user()?;
    if !(1..=7).contains(&input.days) {
        return Err(Error::BadRequest("Choose a day from 1 to 7.".into()));
    }
    ctx.insert("digest_days", input.days.to_string())?;
    Ok(save_digest::Output { days: input.days })
}
