//! The list for the current browser or phone. Its session is the key for its
//! tasks. A first visit has no session yet, and so no tasks: the page's forms
//! open one for a browser, and a phone gets one from its first action.

use perk::Error;
use serde::{Deserialize, Serialize};

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Deserialize)]
pub struct ListArgs {
    pub show: Option<String>,
}

#[derive(Serialize)]
pub struct ListView {
    pub show: String,
    pub items: Vec<ItemView>,
    pub empty_label: String,
    pub left_label: String,
    pub has_done: bool,
}

#[derive(Serialize)]
pub struct ItemView {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub toggle_label: String,
    pub delete_label: String,
}

fn normalize(show: Option<&str>) -> &'static str {
    match show.map(str::trim) {
        Some("open") => "open",
        Some("done") => "done",
        _ => "all",
    }
}

pub async fn list(ctx: &Ctx, args: ListArgs) -> Result<ListView, Error> {
    let show = normalize(args.show.as_deref());
    let tasks = ctx
        .session_id()
        .map(|key| ctx.board.tasks(&key))
        .unwrap_or_default();
    let open = tasks.iter().filter(|t| !t.done).count();
    let has_done = tasks.iter().any(|t| t.done);
    let items = tasks
        .iter()
        .filter(|t| match show {
            "open" => !t.done,
            "done" => t.done,
            _ => true,
        })
        .map(|t| ItemView {
            id: t.id.to_string(),
            text: t.text.clone(),
            done: t.done,
            toggle_label: if t.done {
                format!("Mark not done: {}", t.text)
            } else {
                format!("Mark done: {}", t.text)
            },
            delete_label: format!("Delete {}", t.text),
        })
        .collect();
    let left_label = if tasks.is_empty() {
        "Nothing to do".to_owned()
    } else if open == 0 {
        "All done".to_owned()
    } else if open == 1 {
        "1 left".to_owned()
    } else {
        format!("{open} left")
    };
    let empty_label = match show {
        "open" => "Nothing left open.",
        "done" => "Nothing completed yet.",
        _ => "Nothing on the list yet.",
    };
    Ok(ListView {
        show: show.to_owned(),
        items,
        empty_label: empty_label.to_owned(),
        left_label,
        has_done,
    })
}
