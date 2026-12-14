//! GitHub-flavoured Markdown to HTML.
//!
//! [`render`] returns the HTML. [`document`] also returns the `h2` and `h3`
//! headings, with the same `id` the HTML uses. Markdown may contain raw HTML,
//! and it is passed through. Render only text you trust.

use std::collections::BTreeSet;

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

/// An `h2` or `h3`, with the `id` written on the heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// Rendered Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub html: String,
    /// `h2` and `h3` headings, in document order.
    pub headings: Vec<Heading>,
}

/// GitHub-flavoured Markdown (tables, strikethrough, task lists, footnotes,
/// `[!NOTE]` alerts) to HTML. Every heading gets an `id` from its text,
/// such as `## Getting started` → `id="getting-started"`, unless it sets one
/// with `{#id}`.
pub fn render(src: &str) -> String {
    document(src).html
}

/// [`render`] plus the `h2` and `h3` headings.
pub fn document(src: &str) -> Document {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_GFM;
    let events: Vec<Event> = Parser::new_ext(src, opts).collect();
    let mut used = BTreeSet::new();
    // Ids written with `{#id}` are taken first, so a generated one never clashes.
    for e in &events {
        if let Event::Start(Tag::Heading { id: Some(id), .. }) = e {
            used.insert(id.to_string());
        }
    }
    let mut out_events = Vec::with_capacity(events.len());
    let mut headings = Vec::new();
    let mut i = 0;
    while i < events.len() {
        if let Event::Start(Tag::Heading { level, id: None, classes, attrs }) = &events[i] {
            let mut text = String::new();
            let mut j = i + 1;
            while j < events.len() && !matches!(events[j], Event::End(TagEnd::Heading(_))) {
                if let Event::Text(t) | Event::Code(t) = &events[j] {
                    text.push_str(t);
                }
                j += 1;
            }
            let id = unique(slug(&text), &mut used);
            if matches!(level, HeadingLevel::H2 | HeadingLevel::H3) {
                headings.push(Heading { level: *level as u8, id: id.clone(), text: text.clone() });
            }
            out_events.push(Event::Start(Tag::Heading { level: *level, id: Some(CowStr::from(id)), classes: classes.clone(), attrs: attrs.clone() }));
        } else if let Event::Start(Tag::Heading { level, id: Some(id), .. }) = &events[i] {
            if matches!(level, HeadingLevel::H2 | HeadingLevel::H3) {
                let mut text = String::new();
                let mut j = i + 1;
                while j < events.len() && !matches!(events[j], Event::End(TagEnd::Heading(_))) {
                    if let Event::Text(t) | Event::Code(t) = &events[j] {
                        text.push_str(t);
                    }
                    j += 1;
                }
                headings.push(Heading { level: *level as u8, id: id.to_string(), text });
            }
            out_events.push(events[i].clone());
        } else {
            out_events.push(events[i].clone());
        }
        i += 1;
    }
    let mut html_out = String::with_capacity(src.len() * 3 / 2);
    html::push_html(&mut html_out, out_events.into_iter());
    Document { html: html_out, headings }
}

/// `Getting started!` → `getting-started`.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "section".to_owned() } else { out.to_owned() }
}

fn unique(base: String, used: &mut BTreeSet<String>) -> String {
    let mut id = base.clone();
    let mut n = 1;
    while used.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    used.insert(id.clone());
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_get_unique_ids() {
        let html = render("# Hello world\n\n## Hello world\n\n## Set {#hello-world-1}\n");
        assert!(html.contains("<h1 id=\"hello-world\">Hello world</h1>"), "{html}");
        assert!(html.contains("<h2 id=\"hello-world-1\">Set</h2>"), "{html}");
        assert!(html.contains("<h2 id=\"hello-world-2\">Hello world</h2>"), "{html}");
    }

    #[test]
    fn github_flavoured_extensions_are_on() {
        let html = render("| a | b |\n| - | - |\n| 1 | 2 |\n\n~~gone~~\n\n- [x] done\n\n> [!NOTE]\n> Careful.\n");
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<del>gone</del>"), "{html}");
        assert!(html.contains("checkbox"), "{html}");
        assert!(html.contains("markdown-alert-note"), "{html}");
    }

    #[test]
    fn code_in_a_heading_is_part_of_its_id() {
        assert!(render("## The `build` command").contains("id=\"the-build-command\""));
    }

    #[test]
    fn document_lists_h2_and_h3() {
        let doc = document("# Title\n\n## First\n\n### Nested\n\n#### Skip\n");
        assert_eq!(
            doc.headings,
            vec![Heading { level: 2, id: "first".into(), text: "First".into() }, Heading { level: 3, id: "nested".into(), text: "Nested".into() }]
        );
    }
}
