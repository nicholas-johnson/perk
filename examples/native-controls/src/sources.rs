use perk::Error;
use serde::Serialize;
use serde_json::{Value, json};

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct Active {
    pub id: String,
}

pub async fn active(ctx: &Ctx) -> Result<Active, Error> {
    ctx.require_user()?;
    Ok(Active {
        id: ctx.get("active").ok_or(Error::Forbidden)?,
    })
}

#[derive(Serialize)]
pub struct Balance {
    pub id: String,
    pub other: String,
    pub credits: u32,
    pub note: String,
}

pub async fn balance(ctx: &Ctx) -> Result<Balance, Error> {
    let id = ctx.require_profile("active")?;
    let key = (ctx.session_id().ok_or(Error::Unauthorized)?, id.clone());
    let other = if id == "A" { "B" } else { "A" }.to_owned();
    let spent = ctx.receipts.lock().unwrap().contains(&key);
    Ok(Balance {
        id,
        other,
        credits: if spent { 0 } else { 1 },
        note: "Sample".into(),
    })
}

// One synthetic operation per profile and session. Checking its receipt never spends.
pub fn receipt(ctx: Ctx, body: Value, spend: bool) -> Result<Value, Error> {
    let id = ctx.require_profile("active")?;
    if body["operation"] != "sample" {
        return Err(Error::BadRequest("Unknown operation".into()));
    }
    let key = (ctx.session_id().ok_or(Error::Unauthorized)?, id);
    let mut receipts = ctx.receipts.lock().unwrap();
    if !receipts.contains(&key) {
        if !spend {
            return Ok(json!({"status":"unknown"}));
        }
        if body["note"].as_str().is_none_or(|s| s.trim().is_empty()) {
            return Ok(json!({"status":"invalid", "errors":{"note":"Enter a note"}}));
        }
        receipts.insert(key);
    }
    Ok(json!({"status":"success", "data":{"operation":"sample", "credits":0}}))
}

#[derive(serde::Deserialize)]
pub struct OriginalArgs {
    id: String,
}

pub async fn original(_: &Ctx, args: OriginalArgs) -> Result<Value, Error> {
    Ok(json!({"paragraph": {
        "original_text": format!("Original {}", args.id),
        "unused_note": "omitted by the native projection"
    }}))
}
