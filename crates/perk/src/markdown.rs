//! Markdown to HTML for pages that write it with `{@html …}`.
//!
//! Turn it on with the `markdown` feature. A resolver converts once and
//! returns the HTML; the page writes it unescaped:
//!
//! ```ignore
//! #[derive(Serialize)]
//! pub struct Post { title: String, body: String }
//!
//! pub async fn post(ctx: &Ctx, args: PostArgs) -> Result<Post, perk::Error> {
//!     let src = load(&args.slug)?;
//!     Ok(Post { title: src.title, body: perk::markdown::render(&src.text) })
//! }
//! ```
//!
//! ```perk
//! <DataSource source={post} load="server" let:data>
//!   <article>{@html data.body}</article>
//! </DataSource>
//! ```
//!
//! Markdown may contain raw HTML, and it is passed through. Render only text
//! you trust, such as files in your repository.
//!
//! A `.md` file under `src/routes` is a page of its own. This module is the
//! helper for HTML a resolver builds. The route compiler uses the same
//! renderer.

pub use perk_markdown::{document, render, slug, Document, Heading};
