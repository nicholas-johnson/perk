//! Markdown pages under `src/routes`.
//!
//! A `.md` file is a static page. Front matter supplies the fields a layout
//! reads as `page`, and the body is HTML in the layout's `<slot />`. The
//! default renderer is [`perk_markdown`]. [`crate::Build::render_markdown`]
//! replaces it.

use std::collections::BTreeMap;
use std::path::Path;

/// An `h2` or `h3` from the rendered page.
#[derive(Clone, Debug)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// One chunk of text the site can put in a search index.
#[derive(Clone, Debug)]
pub struct SearchChunk {
    pub heading: String,
    pub anchor: String,
    pub text: String,
}

/// What [`RenderFn`] returns for one Markdown file, after front matter.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub html: String,
    pub headings: Vec<Heading>,
    pub search: Vec<SearchChunk>,
    /// Samples this file compiled. The default renderer reports none.
    pub samples: usize,
}

/// `fn(body, file) -> HTML`. `body` is the file with its front matter removed.
/// `file` is the path under the routes directory.
pub type RenderFn = fn(&str, &Path) -> Result<Rendered, String>;

/// GitHub-flavoured Markdown, with an `id` on every heading. Search chunks are
/// the `h2` and `h3` headings.
pub fn default_render(body: &str, _file: &Path) -> Result<Rendered, String> {
    let doc = perk_markdown::document(body);
    let headings = doc
        .headings
        .into_iter()
        .map(|h| Heading { level: h.level, id: h.id, text: h.text })
        .collect::<Vec<_>>();
    let search = headings
        .iter()
        .map(|h| SearchChunk { heading: h.text.clone(), anchor: h.id.clone(), text: h.text.clone() })
        .collect();
    Ok(Rendered { html: doc.html, headings, search, samples: 0 })
}

/// Front matter and the body that follows it.
#[derive(Clone, Debug)]
pub struct Matter {
    pub fields: BTreeMap<String, String>,
    pub order: i32,
    pub body: String,
}

/// The `---` block the docs use: `key: value` lines, values as strings.
/// `title` is required. `order` sorts the directory (missing sorts as 100).
pub fn front_matter(src: &str) -> Result<Matter, String> {
    let rest = src.strip_prefix("---\n").ok_or("missing front matter")?;
    let end = rest.find("\n---\n").ok_or("unterminated front matter")?;
    let mut fields = BTreeMap::new();
    for line in rest[..end].lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once(':') else {
            return Err(format!("front matter line `{line}` is not `key: value`"));
        };
        let key = k.trim();
        if key.is_empty() {
            return Err(format!("front matter line `{line}` is not `key: value`"));
        }
        fields.insert(key.to_owned(), v.trim().trim_matches('"').to_owned());
    }
    if !fields.contains_key("title") {
        return Err("missing title".into());
    }
    let order = fields.get("order").map(|s| s.parse().unwrap_or(100)).unwrap_or(100);
    Ok(Matter { fields, order, body: rest[end + 5..].to_owned() })
}

/// A template name: a letter or `_`, then letters, digits and `_`.
pub fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// One string a template reads, in camelCase (`prevUrl`).
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub value: String,
}

/// The `page` record, or one entry of `pages`.
#[derive(Clone, Debug)]
pub struct Item {
    pub fields: Vec<Field>,
}

/// Compile-time `page` and `pages` for one route.
#[derive(Clone, Debug)]
pub struct Scope {
    pub page: Item,
    pub headings: Vec<Heading>,
    pub pages: Vec<Item>,
}

/// One Markdown page, for the generated catalog.
#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub url: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub section: String,
    pub order: i32,
    pub level: String,
    pub duration: String,
    pub source: String,
    pub headings: Vec<Heading>,
    pub search: Vec<SearchChunk>,
}

/// Names the compiler fills in. A front-matter key with one of these names is
/// replaced by the derived value.
pub const PAGE_DERIVED: &[&str] = &["url", "slug", "source", "num", "prevUrl", "prevTitle", "nextUrl", "nextTitle"];
pub const ITEM_DERIVED: &[&str] = &["url", "slug", "source", "num", "current"];
