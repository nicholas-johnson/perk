//! The list for the current browser. Calling `csrf_token` opens an anonymous
//! session on the first visit, which is also the key for that browser's tasks.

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
    pub show_all: bool,
    pub show_open: bool,
    pub show_done: bool,
    pub items: Vec<ItemView>,
    pub empty_label: String,
    pub left_label: String,
    pub has_done: bool,
}

#[derive(Serialize)]
pub struct ItemView {
    pub id: String,
    pub dom_id: String,
    pub text: String,
    pub text_class: String,
    pub done: bool,
    pub check_class: String,
    pub pressed: String,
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
    let _token = ctx.csrf_token();
    let key = ctx.session_id().expect("csrf_token opens a session");
    let show = normalize(args.show.as_deref());
    let tasks = ctx.board.tasks(&key);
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
            dom_id: format!("task-{}", t.id),
            text: t.text.clone(),
            text_class: if t.done { "text done" } else { "text" }.to_owned(),
            done: t.done,
            check_class: if t.done { "check on" } else { "check" }.to_owned(),
            pressed: if t.done { "true" } else { "false" }.to_owned(),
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
        show_all: show == "all",
        show_open: show == "open",
        show_done: show == "done",
        items,
        empty_label: empty_label.to_owned(),
        left_label,
        has_done,
    })
}
