//! What the pages read. The home page is computed when the app starts.
//! Docs and tutorials are Markdown routes; their text is compiled into the pages.

use perk::Error;
use serde::Serialize;

type Ctx = perk::RequestContext<crate::AppState>;

/// The home page: the showcase and diagnostic are produced by the real
/// compiler when the site is built.
#[derive(Serialize, Clone)]
pub struct LandingView {
    pub showcase: String,
    pub rust: String,
    pub rust_lines: usize,
    pub js: String,
    pub js_bytes: usize,
    pub runtime_kb: String,
    pub fields: usize,
    pub flow: String,
    pub diagnostic: String,
    pub features: Vec<FeatureView>,
    pub tutorials: Vec<CardView>,
}

#[derive(Serialize, Clone)]
pub struct FeatureView {
    pub class: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    pub href: String,
}

#[derive(Serialize, Clone)]
pub struct CardView {
    pub url: String,
    pub title: String,
    pub description: String,
    pub num: String,
    pub meta: String,
}

pub async fn landing(ctx: &Ctx) -> Result<LandingView, Error> {
    Ok(ctx.landing.clone())
}
