//! What the pages read. Everything is computed from the content loaded at
//! start-up; templates only place it.

use perk::Error;
use serde::{Deserialize, Serialize};

use crate::{AppState, DOC_SECTIONS, Kind, Page, REPO_URL};

type Ctx = perk::RequestContext<AppState>;

#[derive(Deserialize)]
pub struct SlugArgs {
    pub slug: String,
}

#[derive(Serialize)]
pub struct NavItem {
    pub url: String,
    pub title: String,
    /// `"page"` for the page being shown: the link's `aria-current`.
    pub current: Option<String>,
    /// `01`, `02`, … in the tutorials list.
    pub num: String,
}

#[derive(Serialize)]
pub struct NavSection {
    pub name: String,
    pub items: Vec<NavItem>,
}

#[derive(Serialize)]
pub struct TocItem {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// A doc or tutorial page.
#[derive(Serialize)]
pub struct ArticleView {
    pub title: String,
    pub description: String,
    pub section: String,
    /// With the trailing slash a static host serves it at.
    pub url: String,
    /// The title as the document shows it, for Open Graph.
    pub full_title: String,
    /// Which top-bar link is current: `docs`, `tutorials` or `design`.
    pub active: String,
    pub sidebar: Vec<NavSection>,
    pub toc: Vec<TocItem>,
    pub has_toc: bool,
    pub html: String,
    pub prev_url: String,
    pub prev_title: String,
    pub next_url: String,
    pub next_title: String,
    pub edit_url: String,
    pub level: String,
    pub duration: String,
}

fn article(list: &[Page], kind: Kind, slug: &str) -> Result<ArticleView, Error> {
    let i = list.iter().position(|p| p.slug == slug).ok_or(Error::NotFound)?;
    let p = &list[i];
    let url = p.url();
    let item = |q: &Page, num: String| NavItem { url: q.url(), title: q.title.clone(), current: (q.slug == p.slug).then(|| "page".to_owned()), num };
    let sidebar = match kind {
        Kind::Docs => DOC_SECTIONS
            .iter()
            .map(|sec| NavSection { name: (*sec).to_owned(), items: list.iter().filter(|q| q.section == *sec).map(|q| item(q, String::new())).collect() })
            .filter(|s| !s.items.is_empty())
            .collect(),
        Kind::Tutorials => vec![NavSection { name: "Tutorials".into(), items: list.iter().enumerate().map(|(n, q)| item(q, format!("{:02}", n + 1))).collect() }],
    };
    let link = |q: Option<&Page>| q.map_or((String::new(), String::new()), |q| (q.url(), q.title.clone()));
    let (prev_url, prev_title) = link(i.checked_sub(1).map(|j| &list[j]));
    let (next_url, next_title) = link(list.get(i + 1));
    Ok(ArticleView {
        title: p.title.clone(),
        description: p.description.clone(),
        section: p.section.clone(),
        url: url.clone(),
        full_title: format!("{} · Perk", p.title),
        active: if p.slug == "design" { "design".into() } else { kind.dir().into() },
        sidebar,
        has_toc: p.toc.len() >= 2,
        toc: p.toc.iter().map(|(level, id, text)| TocItem { level: *level, id: id.clone(), text: text.clone() }).collect(),
        html: p.html.clone(),
        prev_url,
        prev_title,
        next_url,
        next_title,
        edit_url: format!("{REPO_URL}/blob/main/site/{}", p.source.display()),
        level: p.level.clone().unwrap_or_default(),
        duration: p.duration.clone().unwrap_or_default(),
    })
}

pub async fn doc(ctx: &Ctx, args: SlugArgs) -> Result<ArticleView, Error> {
    article(&ctx.docs, Kind::Docs, &args.slug)
}

pub async fn tutorial(ctx: &Ctx, args: SlugArgs) -> Result<ArticleView, Error> {
    article(&ctx.tutorials, Kind::Tutorials, &args.slug)
}

#[derive(Serialize)]
pub struct Card {
    pub url: String,
    pub title: String,
    pub description: String,
    /// `01`, `02`, … for tutorials; empty for docs.
    pub num: String,
    /// `Beginner · 15 minutes`, or empty.
    pub meta: String,
}

fn card(p: &Page, num: Option<usize>) -> Card {
    Card {
        url: p.url(),
        title: p.title.clone(),
        description: p.description.clone(),
        num: num.map_or(String::new(), |i| format!("{:02}", i + 1)),
        meta: match (&p.level, &p.duration) {
            (Some(l), Some(d)) => format!("{l} · {d}"),
            _ => String::new(),
        },
    }
}

#[derive(Serialize)]
pub struct IndexSection {
    pub name: String,
    pub id: String,
    pub cards: Vec<Card>,
}

#[derive(Serialize)]
pub struct DocsIndexView {
    pub sections: Vec<IndexSection>,
}

pub async fn docs_index(ctx: &Ctx) -> Result<DocsIndexView, Error> {
    let sections = DOC_SECTIONS
        .iter()
        .map(|sec| IndexSection { name: (*sec).to_owned(), id: crate::markdown::slugify(sec), cards: ctx.docs.iter().filter(|p| p.section == *sec).map(|p| card(p, None)).collect() })
        .filter(|s| !s.cards.is_empty())
        .collect();
    Ok(DocsIndexView { sections })
}

#[derive(Serialize)]
pub struct CardsView {
    pub cards: Vec<Card>,
}

pub async fn tutorials_index(ctx: &Ctx) -> Result<CardsView, Error> {
    Ok(CardsView { cards: ctx.tutorials.iter().enumerate().map(|(i, p)| card(p, Some(i))).collect() })
}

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

impl From<Card> for CardView {
    fn from(c: Card) -> Self {
        CardView { url: c.url, title: c.title, description: c.description, num: c.num, meta: c.meta }
    }
}

pub(crate) fn tutorial_cards(tutorials: &[Page], n: usize) -> Vec<CardView> {
    tutorials.iter().take(n).enumerate().map(|(i, p)| card(p, Some(i)).into()).collect()
}
