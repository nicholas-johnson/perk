use perk::{Error, Form, Redirect};
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

// Anyone can enter this demo. Verify credentials before using real records.
pub async fn enter(ctx: Ctx, _: Form) -> Result<Redirect, Error> {
    ctx.login("demo");
    Ok(Redirect::to("/dashboard"))
}

pub async fn leave(ctx: Ctx, _: Form) -> Result<Redirect, Error> {
    ctx.logout();
    Ok(Redirect::to("/"))
}

#[derive(Serialize)]
pub struct Projects {
    pub team: String,
    pub items: Vec<Project>,
}

#[derive(Serialize)]
pub struct Project {
    pub id: u32,
    pub name: String,
    pub active: bool,
}

pub async fn projects(ctx: &Ctx) -> Result<Projects, Error> {
    ctx.require_user()?;
    Ok(Projects {
        team: "Design".into(),
        items: vec![
            Project { id: 1, name: "Wayfinding".into(), active: true },
            Project { id: 2, name: "Visitor guide".into(), active: false },
        ],
    })
}
