//! Where a link goes, and the URLs a screen loads its data from.
//!
//! A phone app holds every screen. Following an `href` is a lookup in that
//! list, not a request: a path with a screen opens it, and anything else
//! goes to the system browser.

/// One screen's route, as `screens.json` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// `/blog/{slug}`, `/docs/{*path}`.
    pub path: String,
    /// The dynamic segments' names, in path order.
    pub params: Vec<String>,
    /// The ones that may be absent. A missing one is `""`.
    pub optional: Vec<String>,
}

/// Where an `href`, or the `redirect` an action answers with, leads.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A screen in the app.
    Screen {
        /// Index into the route list.
        route: usize,
        /// The path as it was written, without a trailing slash.
        path: String,
        /// Every parameter of the route, percent-decoded.
        params: Vec<(String, String)>,
        /// The query string, decoded, without the framework's `__` keys.
        query: Vec<(String, String)>,
    },
    /// A path on the app's server that has no screen. The browser opens it.
    Web { url: String },
    /// Another site, or another scheme such as `mailto:`.
    External { url: String },
    /// Nothing to follow: an empty link, a `#fragment`, or a relative path.
    None,
}

/// The whitespace a template collapses.
fn is_layout_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')
}

fn has_scheme(href: &str) -> bool {
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// Decodes `%XX`. A `%` that does not start two hex digits stays as it is,
/// and bytes that are not UTF-8 become U+FFFD.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(hi), Some(lo)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A query string as pairs: `a=1&b=two+words`. A `+` is a space.
pub fn parse_query(raw: &str) -> Vec<(String, String)> {
    let raw = raw.strip_prefix('?').unwrap_or(raw);
    let decode = |s: &str| percent_decode(&s.replace('+', " "));
    raw.split('&')
        .filter(|piece| !piece.is_empty())
        .map(|piece| match piece.split_once('=') {
            Some((k, v)) => (decode(k), decode(v)),
            None => (decode(piece), String::new()),
        })
        .collect()
}

/// Pairs as `application/x-www-form-urlencoded`, the way a browser's
/// `URLSearchParams` writes them: letters, digits and `*-._` stay, a space is
/// `+`, and every other byte is `%XX` in capitals.
pub fn form_encode(pairs: &[(String, String)]) -> String {
    fn part(s: &str, out: &mut String) {
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(b as char),
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
    }
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        part(k, &mut out);
        out.push('=');
        part(v, &mut out);
    }
    out
}

/// Every path a route answers: an optional segment may be left out.
fn expand(route: &Route) -> Vec<Vec<&str>> {
    let segs: Vec<&str> = route.path.split('/').filter(|s| !s.is_empty()).collect();
    let optional: Vec<&str> = route.optional.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    for mask in 0..(1usize << optional.len()) {
        let kept: Vec<&str> = segs
            .iter()
            .copied()
            .filter(|seg| {
                let name = seg.strip_prefix('{').and_then(|s| s.strip_suffix('}'));
                match name.and_then(|n| optional.iter().position(|o| *o == n)) {
                    Some(i) => mask & (1 << i) != 0,
                    None => true,
                }
            })
            .collect();
        if !out.contains(&kept) {
            out.push(kept);
        }
    }
    out
}

/// Matches decoded path segments against one concrete pattern. The rank
/// says how exact the match is, segment by segment: a literal is 0, a
/// `{param}` is 1 and a `{*rest}` is 2.
fn match_pattern(pattern: &[&str], segs: &[String]) -> Option<(Vec<u8>, Vec<(String, String)>)> {
    let mut rank = Vec::new();
    let mut found = Vec::new();
    for (i, pat) in pattern.iter().enumerate() {
        if let Some(name) = pat.strip_prefix("{*").and_then(|s| s.strip_suffix('}')) {
            // A rest parameter takes one or more trailing segments.
            if i + 1 != pattern.len() || segs.len() <= i {
                return None;
            }
            rank.push(2);
            found.push((name.to_owned(), segs[i..].join("/")));
            return Some((rank, found));
        }
        let seg = segs.get(i)?;
        if let Some(name) = pat.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            rank.push(1);
            found.push((name.to_owned(), seg.clone()));
        } else if pat == seg {
            rank.push(0);
        } else {
            return None;
        }
    }
    (segs.len() == pattern.len()).then_some((rank, found))
}

/// The screen a path opens, with its parameters. Among several routes that
/// match, the most exact one wins, compared segment by segment from the
/// left; routes that are equally exact keep their listed order.
pub fn find(routes: &[Route], path: &str) -> Option<(usize, Vec<(String, String)>)> {
    let segs: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(percent_decode).collect();
    let mut best: Option<(Vec<u8>, usize, Vec<(String, String)>)> = None;
    for (index, route) in routes.iter().enumerate() {
        for pattern in expand(route) {
            let Some((rank, found)) = match_pattern(&pattern, &segs) else {
                continue;
            };
            if best.as_ref().is_none_or(|(b, _, _)| rank < *b) {
                best = Some((rank, index, found));
            }
        }
    }
    let (_, index, found) = best?;
    // Every parameter of the route has a value. An optional one left out is `""`.
    let params = routes[index].params.iter().map(|name| (name.clone(), found.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default())).collect();
    Some((index, params))
}

/// A path without its trailing slash. The root stays `/`.
fn trim_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() { "/" } else { trimmed }
}

/// Where `href` leads from the screen at `current`, which is that screen's path.
pub fn target(routes: &[Route], current: &str, href: &str) -> Target {
    let href = href.trim_matches(is_layout_space);
    if href.is_empty() || href.starts_with('#') {
        return Target::None;
    }
    // `?show=open` is this screen again, with another query.
    let joined;
    let href = if href.starts_with('?') {
        joined = format!("{}{href}", trim_path(current.split(['?', '#']).next().unwrap_or(current)));
        joined.as_str()
    } else {
        href
    };
    if href.starts_with("//") {
        return Target::External { url: format!("https:{href}") };
    }
    if href.starts_with('/') {
        let without_fragment = href.split('#').next().unwrap_or(href);
        let (path, raw_query) = without_fragment.split_once('?').unwrap_or((without_fragment, ""));
        let path = trim_path(path);
        return match find(routes, path) {
            Some((route, params)) => {
                let query = parse_query(raw_query).into_iter().filter(|(k, _)| !k.starts_with("__")).collect();
                Target::Screen { route, path: path.to_owned(), params, query }
            }
            None => Target::Web { url: href.to_owned() },
        };
    }
    if has_scheme(href) { Target::External { url: href.to_owned() } } else { Target::None }
}

/// The URL a screen's data is read from, relative to the server.
///
/// With no `source` it loads every `load="server"` source of the screen.
/// With one, it loads that `load="client"` source with its arguments, which
/// replace query keys of the same name. An argument that is `null` removes
/// its key, and the server then uses the `$state`'s initial value.
pub fn data_url(path: &str, query: &[(String, String)], source: Option<(&str, &[(String, Option<String>)])>) -> String {
    let path = trim_path(path);
    let mut pairs: Vec<(String, String)> = query.iter().filter(|(k, _)| !k.starts_with("__")).cloned().collect();
    if let Some((_, args)) = source {
        for (name, value) in args {
            pairs.retain(|(k, _)| k != name);
            if let Some(v) = value {
                pairs.push((name.clone(), v.clone()));
            }
        }
    }
    pairs.push(("__client".into(), "native".into()));
    if let Some((name, _)) = source {
        pairs.push(("__only".into(), name.to_owned()));
    }
    format!("{}/__data.json?{}", if path == "/" { "" } else { path }, form_encode(&pairs))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routes() -> Vec<Route> {
        let r = |path: &str, params: &[&str], optional: &[&str]| Route { path: path.into(), params: params.iter().map(|s| s.to_string()).collect(), optional: optional.iter().map(|s| s.to_string()).collect() };
        vec![r("/", &[], &[]), r("/blog/{slug}", &["slug"], &[]), r("/blog/new", &[], &[]), r("/docs/{*path}", &["path"], &[]), r("/{lang}/about", &["lang"], &["lang"])]
    }

    #[test]
    fn the_most_exact_route_wins() {
        let rs = routes();
        assert_eq!(find(&rs, "/blog/new").unwrap().0, 2);
        assert_eq!(find(&rs, "/blog/a%20b").unwrap(), (1, vec![("slug".into(), "a b".into())]));
        assert_eq!(find(&rs, "/docs/a/b").unwrap(), (3, vec![("path".into(), "a/b".into())]));
        assert!(find(&rs, "/docs").is_none());
        assert_eq!(find(&rs, "/about").unwrap(), (4, vec![("lang".into(), String::new())]));
        assert_eq!(find(&rs, "/fr/about").unwrap(), (4, vec![("lang".into(), "fr".into())]));
    }

    #[test]
    fn links_are_screens_pages_or_other_sites() {
        let rs = routes();
        assert_eq!(target(&rs, "/", "/blog/a/?x=1&__only=y#top"), Target::Screen { route: 1, path: "/blog/a".into(), params: vec![("slug".into(), "a".into())], query: vec![("x".into(), "1".into())] });
        assert_eq!(target(&rs, "/blog/a", "?page=2"), Target::Screen { route: 1, path: "/blog/a".into(), params: vec![("slug".into(), "a".into())], query: vec![("page".into(), "2".into())] });
        assert_eq!(target(&rs, "/", "/pricing"), Target::Web { url: "/pricing".into() });
        assert_eq!(target(&rs, "/", "https://example.com/x"), Target::External { url: "https://example.com/x".into() });
        assert_eq!(target(&rs, "/", "//cdn.example.com/x"), Target::External { url: "https://cdn.example.com/x".into() });
        assert_eq!(target(&rs, "/", "mailto:a@b.c"), Target::External { url: "mailto:a@b.c".into() });
        assert_eq!(target(&rs, "/", "#top"), Target::None);
        assert_eq!(target(&rs, "/", "next"), Target::None);
    }

    #[test]
    fn data_urls_carry_the_query_and_the_arguments() {
        let q = vec![("show".to_owned(), "open".to_owned())];
        assert_eq!(data_url("/", &[], None), "/__data.json?__client=native");
        assert_eq!(data_url("/todos", &q, None), "/todos/__data.json?show=open&__client=native");
        let args = vec![("show".to_owned(), Some("done & dusted".to_owned())), ("page".to_owned(), None)];
        assert_eq!(data_url("/todos/", &q, Some(("list", &args))), "/todos/__data.json?show=done+%26+dusted&__client=native&__only=list");
        assert_eq!(parse_query("a=1&b=two+words&c&d=%E2%9C%93&e=100%"), vec![("a".into(), "1".into()), ("b".into(), "two words".into()), ("c".into(), String::new()), ("d".into(), "✓".into()), ("e".into(), "100%".into())]);
    }
}
