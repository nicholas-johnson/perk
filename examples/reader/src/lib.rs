pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

use perk::{Error, Form, Outcome, Redirect, RequestContext};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

#[derive(Default)]
struct Record {
    value: String,
    acknowledged: BTreeSet<String>,
}

#[derive(Default)]
pub struct AppState {
    records: Mutex<BTreeMap<(String, String), Record>>,
}

type Context = RequestContext<AppState>;

fn read(ctx: &Context, key: &str) -> String {
    ctx.user()
        .and_then(|user| {
            ctx.records
                .lock()
                .unwrap()
                .get(&(user.id, key.to_owned()))
                .map(|r| r.value.clone())
        })
        .unwrap_or_default()
}

// Public test accounts. All data is synthetic and resets with the process.
async fn login(ctx: Context, form: Form) -> Result<Redirect, Error> {
    match form.get("user") {
        Some(user @ ("ada" | "lee")) => ctx.login(user),
        _ => return Err(Error::Forbidden),
    }
    Ok(Redirect::to("/work"))
}

async fn save(ctx: Context, form: Form) -> Result<Outcome, Error> {
    let user = ctx.require_user()?;
    let key = form.get("key").unwrap_or_default();
    let value = form.get("value").unwrap_or_default();
    let id = form.get("write_id").unwrap_or_default();
    if id.is_empty() || id.len() > 64 || value.len() > 48 * 1024 {
        return Err(Error::BadRequest("Invalid write.".into()));
    }
    match key {
        "coast" | "journey" | "fragment" | "preview" => {
            let anchor: serde_json::Value = serde_json::from_str(value)
                .map_err(|_| Error::BadRequest("Invalid position.".into()))?;
            if anchor["chapter"] != key
                || anchor["index"].as_u64().is_none()
                || !anchor["id"].is_string()
            {
                return Err(Error::BadRequest("Invalid position.".into()));
            }
        }
        "draft" => (),
        _ => return Err(Error::NotFound),
    }
    let mut records = ctx.records.lock().unwrap();
    let record = records.entry((user.id, key.to_owned())).or_default();
    if record.acknowledged.insert(id.to_owned()) {
        record.value = value.to_owned();
    }
    Ok(Outcome::Success(Redirect::to("/work")))
}

pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState::default())
        .action("/login", login)
        .action("/save", save)
        .action("/logout", |ctx, _| async move {
            ctx.logout();
            Ok(Redirect::to("/"))
        })
}

pub mod sources {
    use serde::{Deserialize, Serialize};

    #[derive(Deserialize)]
    pub struct ChapterArgs {
        slug: String,
    }

    #[derive(Serialize)]
    pub struct Chapter {
        pub title: String,
        pub preview: bool,
        pub paragraphs: Vec<Paragraph>,
        pub document: String,
        pub account: String,
        pub saved: String,
    }

    #[derive(Serialize)]
    pub struct Paragraph {
        pub id: String,
        pub text: String,
    }

    pub async fn chapter(
        ctx: &perk::RequestContext<super::AppState>,
        args: ChapterArgs,
    ) -> Result<Chapter, perk::Error> {
        // The preview is a separate record. No private body is loaded.
        let (title, count) = match args.slug.as_str() {
            "coast" => ("The salt path", 36),
            "journey" => ("A thousand islands", 2000),
            "fragment" => ("Loose leaves", 12),
            "preview" => ("Beyond the headland", 1),
            "missing" => return Err(perk::Error::Upstream("fixture unavailable".into())),
            _ => return Err(perk::Error::NotFound),
        };
        let paragraphs: Vec<Paragraph> = (1..=count).map(|i| Paragraph {
            id: if args.slug == "fragment" && i % 2 == 0 { String::new() } else { format!("p{i}") },
            text: match i {
                1 => "At dawn the tide left a line of silver across the sand.".into(),
                2 => "The map said <shore> & the compass disagreed.".into(),
                3 => "عند الغروب عدنا إلى البحر.".into(),
                _ => format!("Day {i}. From the ridge we counted {} small boats. By the time we reached the harbour the fog had taken them all.", i % 17 + 1),
            },
        }).collect();
        let document = serde_json::json!({
            "id": args.slug, "title": title, "paragraphs": paragraphs,
            "preview": args.slug == "preview",
        })
        .to_string();
        let saved = super::read(ctx, &args.slug);
        let account = ctx.user().map(|u| u.id).unwrap_or_default();
        Ok(Chapter {
            account,
            saved,
            document,
            title: title.into(),
            preview: args.slug == "preview",
            paragraphs,
        })
    }

    #[derive(Serialize)]
    pub struct Draft {
        pub text: String,
    }

    pub async fn draft(ctx: &perk::RequestContext<super::AppState>) -> Result<Draft, perk::Error> {
        ctx.require_user()?;
        Ok(Draft {
            text: super::read(ctx, "draft"),
        })
    }
}
