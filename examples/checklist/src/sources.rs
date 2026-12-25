//! Online forms and the native queue both write to the same team collection.
use perk::{Error, Form, Invalid, Outcome, Redirect};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

type Ctx = perk::RequestContext<crate::AppState>;

pub fn valid_task(row: &Value) -> bool {
    row["title"]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.len() <= 500)
        && row["done"].is_boolean()
        && row["starred"].is_boolean()
}

#[derive(Default, Serialize)]
pub struct Board {
    pub team: String,
    pub owner: String,
    pub epoch: u64,
    pub new_id: String,
    pub items: Vec<Task>,
}

#[derive(Deserialize)]
struct Snapshot {
    owner: String,
    epoch: u64,
    records: Vec<Value>,
}

#[derive(Deserialize, Serialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub revision: u64,
    pub done: bool,
    pub starred: bool,
}

pub async fn board(ctx: &Ctx) -> Result<Board, Error> {
    let Some(user) = ctx.user() else {
        return Ok(Board::default());
    };
    let mut snapshot = ctx.tasks.sync(&user.id, &json!({}), valid_task)?;
    let data: Snapshot = serde_json::from_value(snapshot["data"].take())?;
    // Tombstones have a revision and ID but no task fields.
    let items = data
        .records
        .into_iter()
        .filter(|r| r["deleted"] != true)
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?;
    Ok(Board {
        team: user.id,
        owner: data.owner,
        epoch: data.epoch,
        new_id: perk::random_token(),
        items,
    })
}

pub async fn edit(ctx: Ctx, form: Form) -> Result<Outcome, Error> {
    let team = ctx.require_user()?.id;
    let bad = || Error::BadRequest("Incomplete task form.".into());
    let number = |name| {
        form.get(name)
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(bad)
    };
    let id = form.get("id").ok_or_else(bad)?;
    let revision = number("revision")?;
    let patch = match form.get("edit") {
        Some("add" | "rename") => {
            let title = form.get("title").unwrap_or("").trim();
            if title.is_empty() || title.len() > 500 {
                return Ok(Outcome::Invalid(Invalid::field(
                    "title",
                    "Enter a title up to 500 bytes.",
                )));
            }
            if revision == 0 {
                json!({"title": title, "done": false, "starred": false})
            } else {
                json!({"title": title})
            }
        }
        Some("done") => json!({"done":true}),
        Some("reopen") => json!({"done":false}),
        Some("star") => json!({"starred":true}),
        Some("unstar") => json!({"starred":false}),
        _ => return Err(bad()),
    };
    // Keep the version from the rendered form. Reading a fresh version here
    // would let a stale tab overwrite a more recent phone edit.
    let request = json!({
        "owner": form.get("owner").ok_or_else(bad)?,
        "change": { "id": id, "op": perk::random_token(), "epoch": number("epoch")?,
                    "base": revision, "patch": patch }
    });
    let reply = ctx.tasks.sync(&team, &request, valid_task)?;
    if reply["status"] == "conflict" {
        return Ok(Outcome::Invalid(Invalid::field(
            "title",
            "This task changed elsewhere. Review the current title and try again.",
        )));
    }
    Ok(Outcome::Success(Redirect::to("/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use perk::collection::Collection;

    #[test]
    fn team_edits_merge_only_independent_fields_and_survive_reopen() {
        let file = std::env::temp_dir().join(perk::random_token());
        let open = || {
            Collection::open(&file, 100, None)
                .unwrap()
                .independent(&["done", "starred"])
        };
        let tasks = open();
        let initial = tasks.sync("red", &json!({}), valid_task).unwrap();
        let owner = &initial["data"]["owner"];
        let edit = |op: &str, base: u64, patch: Value| {
            let request =
                json!({"owner":owner,"change":{"id":"a","op":op,"base":base,"patch":patch}});
            tasks.sync("red", &request, valid_task).unwrap()
        };
        assert!(!valid_task(
            &json!({"title":" ", "done":false,"starred":false})
        ));
        let task = json!({"title":"Milk","done":false,"starred":false});
        assert_eq!(edit("create", 0, task.clone())["data"]["cursor"], 1);
        assert_eq!(edit("create", 0, task)["data"]["cursor"], 1);
        edit("phone", 1, json!({"done":true}));
        let merged = edit("web", 1, json!({"starred":true}));
        assert_eq!(merged["data"]["merged"], true);
        edit("rename", 3, json!({"title":"Soy milk"}));
        let stale = edit("offline", 3, json!({"title":"Oat milk"}));
        assert_eq!(stale["status"], "conflict");
        assert_eq!(stale["data"]["records"][0]["title"], "Soy milk");
        edit("resolve", 4, json!({"title":"Oat milk"}));
        drop(tasks);
        let reopened = open();
        let snapshot = reopened.sync("red", &json!({}), valid_task).unwrap();
        let records = snapshot["data"]["records"].as_array().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["title"], "Oat milk");
        assert_eq!(records[0]["done"], true);
        assert_eq!(records[0]["starred"], true);
        assert_eq!(
            reopened.sync("blue", &json!({}), valid_task).unwrap()["data"]["records"],
            json!([])
        );
        std::fs::remove_file(file).unwrap();
    }
}
