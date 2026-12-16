//! Public sources with deliberately awkward values: markup, quotes, emoji,
//! floating-point edge cases, empty strings, `None`, and strings whose order
//! differs between UTF-8 bytes and UTF-16 code units.
//!
//! Views use plain snake_case field names; templates read them in camelCase.
//! `MessageView` keeps `#[serde(rename_all = "camelCase")]` to show that
//! views written that way still work.

use perk::Error;
use serde::{Deserialize, Serialize};

type Ctx = perk::RequestContext<crate::AppState>;

#[derive(Serialize)]
pub struct SamplesView {
    pub markup: String,
    pub quotes: String,
    pub emoji: String,
    pub empty: String,
    pub zero_text: String,
    pub ten_text: String,
    pub nine_text: String,
    pub upper: String,
    pub lower: String,
    pub accented: String,
    pub crab: String,
    /// U+FF61 sorts after the crab in UTF-8 but before it in UTF-16.
    pub halfwidth: String,
    pub sum: f64,
    pub big: f64,
    pub tiny: f64,
    pub small: f64,
    pub neg_zero: f64,
    pub half: f64,
    /// JSON cannot represent these, so both renderers show them as null.
    pub not_a_number: f64,
    pub infinite: f64,
    /// Travels as the widened f64 `0.10000000149011612`; both sides render that.
    pub tenth: f32,
    pub count: i64,
    pub zero: i64,
    pub negative: i32,
    pub yes: bool,
    pub no: bool,
    pub nothing: Option<String>,
    pub something: Option<String>,
    pub no_number: Option<i64>,
}

pub async fn samples(_ctx: &Ctx) -> Result<SamplesView, Error> {
    Ok(SamplesView {
        markup: r#"<script>alert("hi") & 'bye'</script>"#.into(),
        quotes: r#"She said "yes" & he said 'no'"#.into(),
        emoji: "café 🦀".into(),
        empty: String::new(),
        zero_text: "0".into(),
        ten_text: "10".into(),
        nine_text: "9".into(),
        upper: "Z".into(),
        lower: "a".into(),
        accented: "é".into(),
        crab: "🦀".into(),
        halfwidth: "\u{FF61}".into(),
        sum: 0.1 + 0.2,
        big: 1e21,
        tiny: 1.5e-7,
        small: 0.000001,
        neg_zero: -0.0,
        half: 0.5,
        not_a_number: f64::NAN,
        infinite: f64::INFINITY,
        tenth: 0.1,
        count: 123_456_789,
        zero: 0,
        negative: -42,
        yes: true,
        no: false,
        nothing: None,
        something: Some("here".into()),
        no_number: None,
    })
}

#[derive(Serialize)]
pub struct Item {
    pub name: String,
    pub price: f64,
    pub tags: Vec<String>,
    pub note: Option<String>,
}

#[derive(Serialize)]
pub struct ItemsView {
    pub items: Vec<Item>,
    pub none: Vec<Item>,
}

fn items_view() -> ItemsView {
    let item = |name: &str, price: f64, tags: &[&str], note: Option<&str>| Item {
        name: name.into(),
        price,
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        note: note.map(str::to_owned),
    };
    ItemsView {
        items: vec![
            item("Wrench <M8>", 12.5, &["tools", "metal"], Some("Fits \"most\" nuts")),
            item("Rope & pulley", 0.1 + 0.2, &[], None),
            item("Crab 🦀 figurine", 1e21, &["toys"], Some("")),
        ],
        none: vec![],
    }
}

/// Loaded on the server by `list-server.perk`.
pub async fn items(_ctx: &Ctx) -> Result<ItemsView, Error> {
    Ok(items_view())
}

/// The same data, loaded in the browser by `list-client.perk`.
pub async fn items_live(_ctx: &Ctx) -> Result<ItemsView, Error> {
    Ok(items_view())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub text: String,
    pub has_text: bool,
}

pub async fn message(ctx: &Ctx) -> Result<MessageView, Error> {
    let text = ctx.last_message.lock().unwrap().clone();
    Ok(MessageView { has_text: !text.is_empty(), text })
}

#[derive(Serialize)]
pub struct PostView {
    pub title: String,
    pub body: String,
    /// No template reads this, so it never reaches the browser.
    pub editor_notes: String,
}

fn post_view(slug: &str) -> PostView {
    match slug {
        "hello" => PostView {
            title: "Hello".into(),
            body: "The first post.".into(),
            editor_notes: "private: hello".into(),
        },
        "notes" => PostView {
            title: "Notes & drafts".into(),
            body: "A <tag> & more".into(),
            editor_notes: "private: notes".into(),
        },
        other => PostView {
            title: format!("Unknown {other}"),
            body: format!("No post named {other}."),
            editor_notes: "private: unknown".into(),
        },
    }
}

/// Arguments for the post sources. `slug` is the route's `[slug]`.
#[derive(Deserialize)]
pub struct PostArgs {
    pub slug: String,
}

/// Loaded on the server by `blog/[slug]/index.perk`. The route parameter
/// arrives as an argument.
pub async fn post(_ctx: &Ctx, args: PostArgs) -> Result<PostView, Error> {
    Ok(post_view(&args.slug))
}

/// The same post, loaded in the browser by `blog/[slug]/live.perk`.
pub async fn post_live(ctx: &Ctx, args: PostArgs) -> Result<PostView, Error> {
    post(ctx, args).await
}

/// Returns unauthorized when the slug contains a space, so the redirect can
/// be checked with a concrete, encoded path.
pub async fn gate(ctx: &Ctx, args: PostArgs) -> Result<PostView, Error> {
    if args.slug.contains(' ') {
        return Err(Error::Unauthorized);
    }
    post(ctx, args).await
}

/// Arguments for `comments`: the route's `[slug]`, `?page=` from the query
/// string, and `per` from the page's `args={{ per: 2 }}`.
#[derive(Deserialize)]
pub struct CommentsArgs {
    pub slug: String,
    #[serde(default = "first_page")]
    pub page: u32,
    pub per: u32,
}

fn first_page() -> u32 {
    1
}

#[derive(Serialize)]
pub struct CommentsView {
    pub slug: String,
    pub page: u32,
    pub page_count: u32,
    pub comments: Vec<Comment>,
}

#[derive(Serialize)]
pub struct Comment {
    pub author_name: String,
    pub text: String,
    /// Never read by a template.
    pub author_email: String,
}

/// Five comments per post, `per` to a page. Loaded on the server by
/// `blog/[slug]/comments.perk`.
pub async fn comments(_ctx: &Ctx, args: CommentsArgs) -> Result<CommentsView, Error> {
    if args.per == 0 || args.page == 0 {
        return Err(Error::BadRequest("`page` and `per` start at 1.".into()));
    }
    let all: Vec<Comment> = (1..=5)
        .map(|n| Comment { author_name: format!("Reader {n}"), text: format!("Comment {n} on {}", args.slug), author_email: format!("reader{n}@example.com") })
        .collect();
    let start = ((args.page - 1) * args.per) as usize;
    Ok(CommentsView {
        page_count: all.len().div_ceil(args.per as usize) as u32,
        slug: args.slug,
        page: args.page,
        comments: all.into_iter().skip(start).take(args.per as usize).collect(),
    })
}

/// Arguments for `numbers`: `page` comes from the browser's `$state`, and
/// `step` from the query string (`/pager?step=10`).
#[derive(Deserialize)]
pub struct NumbersArgs {
    pub page: u32,
    #[serde(default = "first_page")]
    pub step: u32,
}

#[derive(Serialize)]
pub struct NumbersView {
    pub page: u32,
    pub numbers: Vec<u32>,
}

/// Three numbers per page. Loaded in the browser by `pager.perk`, again each
/// time its `page` state changes.
pub async fn numbers(_ctx: &Ctx, args: NumbersArgs) -> Result<NumbersView, Error> {
    let first = args.page.saturating_sub(1) * 3;
    Ok(NumbersView { page: args.page, numbers: (first..first + 3).map(|n| n * args.step).collect() })
}

#[derive(Serialize)]
pub struct Record {
    id: u32,
    title: String,
    internal_note: String,
}

#[derive(Serialize)]
pub struct RecordsView {
    pub items: Vec<Record>,
    pub heading: String,
}

/// A fresh revision on each read makes background refresh observable.
pub async fn records(ctx: &Ctx) -> Result<RecordsView, Error> {
    let revision = ctx.revision.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let items = ["Alpha", "Bravo", "Charlie"].into_iter().enumerate()
        .map(|(i, name)| Record {
            id: i as u32 + 1,
            title: format!("{name} {revision}"),
            internal_note: "server only".into(),
        }).collect();
    Ok(RecordsView { items, heading: format!("Revision {revision}") })
}

#[derive(Serialize)]
pub struct ShippingView {
    pub stock: u32,
    pub internal_cost: u32,
}

pub async fn shipping(_ctx: &Ctx) -> Result<ShippingView, Error> {
    Ok(ShippingView { stock: 7, internal_cost: 1234 })
}
