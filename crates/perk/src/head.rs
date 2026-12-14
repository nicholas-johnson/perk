//! The document head a page builds while it renders.
//!
//! Generated code pushes every `<head>` element a page, its layouts and its
//! components write, with the *layer* of the file it came from: 0 for the
//! outermost layout, counting up to the page. Elements with the same key keep
//! one copy, from the innermost file; between two from the same file, the
//! later one. Elements without a key are all kept.

/// Head content collected during one render. Called by generated code.
#[derive(Debug, Default, Clone)]
pub struct Head {
    entries: Vec<Entry>,
    titles: Vec<Title>,
    html_attrs: Vec<DocAttr>,
    body_attrs: Vec<DocAttr>,
}

#[derive(Debug, Clone)]
struct Entry {
    layer: usize,
    key: Option<String>,
    html: String,
}

#[derive(Debug, Clone)]
struct Title {
    layer: usize,
    /// `<title template="%s · Site">`: wraps the titles of inner files.
    template: Option<String>,
    /// Escaped text.
    text: String,
}

#[derive(Debug, Clone)]
struct DocAttr {
    layer: usize,
    name: String,
    /// The rendered attribute, such as ` lang="fr"`. Empty to remove it.
    html: String,
}

/// The key that makes `viewport` replace Perk's default.
const VIEWPORT_KEY: &str = "meta:name:viewport";

impl Head {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one rendered element, such as `<meta name="description" content="…">`.
    pub fn push(&mut self, layer: usize, key: Option<&str>, html: String) {
        self.entries.push(Entry { layer, key: key.map(str::to_owned), html });
    }

    /// Adds a `<title>`; `text` is already escaped.
    pub fn title(&mut self, layer: usize, template: Option<&str>, text: String) {
        self.titles.push(Title { layer, template: template.map(str::to_owned), text });
    }

    /// Sets an attribute of `<html>`; `html` is the rendered attribute.
    pub fn html_attr(&mut self, layer: usize, name: &str, html: String) {
        self.html_attrs.push(DocAttr { layer, name: name.to_owned(), html });
    }

    /// Sets an attribute of `<body>`; `html` is the rendered attribute.
    pub fn body_attr(&mut self, layer: usize, name: &str, html: String) {
        self.body_attrs.push(DocAttr { layer, name: name.to_owned(), html });
    }

    /// The title as it will be written, escaped: the innermost `<title>`,
    /// wrapped in the nearest template from a file outside it.
    pub fn title_html(&self) -> Option<String> {
        let winner = best(&self.titles, |t| t.layer)?;
        let template = self
            .titles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.template.is_some() && t.layer < winner.layer)
            .max_by_key(|(i, t)| (t.layer, *i))
            .map(|(_, t)| t);
        Some(match template {
            // The page repeated the template's own text: "Smidio" under
            // `%s · Smidio` is `Smidio`, not `Smidio · Smidio`.
            Some(t) if t.text == winner.text => winner.text.clone(),
            Some(t) => escape_template(t.template.as_deref().unwrap()).replace("%s", &winner.text),
            None => winner.text.clone(),
        })
    }

    /// The elements that survive, in the order they were written.
    fn winners(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, e)| match &e.key {
                None => true,
                Some(k) => {
                    let best = self.entries.iter().enumerate().filter(|(_, o)| o.key.as_deref() == Some(k)).max_by_key(|(j, o)| (o.layer, *j)).map(|(j, _)| j);
                    best == Some(*i)
                }
            })
            .map(|(_, e)| e)
            .collect()
    }

    fn attrs(list: &[DocAttr], out: &mut String) {
        let mut names: Vec<&str> = Vec::new();
        for a in list {
            if !names.contains(&a.name.as_str()) {
                names.push(&a.name);
            }
        }
        for name in names {
            let same: Vec<&DocAttr> = list.iter().filter(|a| a.name == name).collect();
            if let Some(a) = best(&same, |a| a.layer) {
                out.push_str(&a.html);
            }
        }
    }

    /// `<html …>` attributes. `lang` is `en` unless a file sets it.
    pub fn html_open(&self) -> String {
        let mut out = String::from("<html");
        if !self.html_attrs.iter().any(|a| a.name == "lang") {
            out.push_str(" lang=\"en\"");
        }
        Self::attrs(&self.html_attrs, &mut out);
        out.push('>');
        out
    }

    pub fn body_open(&self) -> String {
        let mut out = String::from("<body");
        Self::attrs(&self.body_attrs, &mut out);
        out.push('>');
        out
    }

    /// Writes charset, viewport, title and every surviving element.
    pub fn write(&self, out: &mut String) {
        let winners = self.winners();
        out.push_str("<meta charset=\"utf-8\">\n");
        match winners.iter().find(|e| e.key.as_deref() == Some(VIEWPORT_KEY)) {
            Some(e) => {
                out.push_str(&e.html);
                out.push('\n');
            }
            None => out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n"),
        }
        out.push_str("<title>");
        out.push_str(&self.title_html().unwrap_or_default());
        out.push_str("</title>\n");
        for e in winners {
            // Perk writes these itself, above.
            if matches!(e.key.as_deref(), Some("charset" | VIEWPORT_KEY)) {
                continue;
            }
            out.push_str(&e.html);
            out.push('\n');
        }
    }
}

/// The highest layer; between equals, the last one.
fn best<T>(items: &[T], layer: impl Fn(&T) -> usize) -> Option<&T> {
    items.iter().enumerate().max_by_key(|(i, t)| (layer(t), *i)).map(|(_, t)| t)
}

fn escape_template(t: &str) -> String {
    crate::js::escape(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_innermost_file_wins_whatever_the_order() {
        let mut h = Head::new();
        // A page's head renders before the end of its layout's.
        h.push(1, Some("meta:name:description"), "<meta name=\"description\" content=\"page\">".into());
        h.push(0, Some("meta:name:description"), "<meta name=\"description\" content=\"site\">".into());
        h.push(0, None, "<link rel=\"preconnect\" href=\"a\">".into());
        h.push(1, None, "<link rel=\"preconnect\" href=\"b\">".into());
        let mut out = String::new();
        h.write(&mut out);
        assert!(out.contains("content=\"page\""), "{out}");
        assert!(!out.contains("content=\"site\""), "{out}");
        assert!(out.contains("href=\"a\"") && out.contains("href=\"b\""), "{out}");
    }

    #[test]
    fn a_layout_template_wraps_the_page_title() {
        let mut h = Head::new();
        h.title(0, Some("%s · Perk"), "Perk".into());
        assert_eq!(h.title_html().as_deref(), Some("Perk"), "a file's template does not wrap its own title");
        h.title(1, None, "Caching &amp; you".into());
        assert_eq!(h.title_html().as_deref(), Some("Caching &amp; you · Perk"));
    }

    #[test]
    fn a_page_title_that_repeats_the_template_text_is_written_once() {
        let mut h = Head::new();
        h.title(0, Some("%s · Smidio"), "Smidio".into());
        h.title(1, None, "Smidio".into());
        assert_eq!(h.title_html().as_deref(), Some("Smidio"));
        let mut h = Head::new();
        h.title(0, Some("%s · Smidio"), "Smidio".into());
        h.title(1, None, "Guide".into());
        assert_eq!(h.title_html().as_deref(), Some("Guide · Smidio"));
    }

    #[test]
    fn viewport_replaces_the_default_and_lang_defaults_to_en() {
        let mut h = Head::new();
        h.push(0, Some("meta:name:viewport"), "<meta name=\"viewport\" content=\"width=600\">".into());
        let mut out = String::new();
        h.write(&mut out);
        assert_eq!(out.matches("name=\"viewport\"").count(), 1, "{out}");
        assert!(out.contains("width=600"));
        assert_eq!(h.html_open(), "<html lang=\"en\">");
        h.html_attr(0, "lang", " lang=\"fr\"".into());
        h.html_attr(1, "lang", " lang=\"de\"".into());
        h.body_attr(0, "class", " class=\"docs\"".into());
        assert_eq!(h.html_open(), "<html lang=\"de\">");
        assert_eq!(h.body_open(), "<body class=\"docs\">");
    }
}
