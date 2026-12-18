//! Prerendering a whole site: which pages exist, rendering them once, and
//! checking that every link between them resolves.
//!
//! The build starts from every fixed prerendered route and every entry an
//! app listed for a dynamic one ([`App::entries`](crate::App::entries)). It
//! renders each page, reads the `href`s in its HTML, and follows any that
//! lead to a prerendered page not rendered yet. A link that leads nowhere,
//! or to an `#anchor` its page does not have, is reported.
//!
//! Links are resolved against `[build] base` before that check. A prefix
//! such as `/docs` is stripped, and a relative link is joined to the page
//! that contains it. `App::build` then rewrites root paths in the written
//! HTML: the prefix is added, or an empty base makes each URL relative to
//! its page. `perk serve` keeps the root paths.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::app::Route;
use crate::data::RouteInput;

/// Choose the most specific pattern independent of filesystem order. The
/// browser, crawler and native data endpoints use the same comparison.
pub(crate) fn select<'a, T>(routes: impl Iterator<Item=(&'a str, &'a [&'a str], T)>, path: &str) -> Option<(T, Vec<(String, String)>)> {
    routes.filter_map(|(pattern, optional, entry)| {
        let (score, params) = perk_config::routing::match_path(pattern, optional, path)?;
        Some(((score, std::cmp::Reverse(pattern)), entry, params))
    }).max_by(|a,b| a.0.cmp(&b.0)).map(|(_,entry,params)| (entry,params))
}

pub(crate) fn match_route<S>(routes: &[Route<S>], path: &str) -> Option<(usize, Vec<(String, String)>)> {
    select(routes.iter().enumerate().map(|(i,r)| (r.path, r.optional, i)), path)
}

/// Generated Params structs represent an absent optional segment as "".
pub(crate) fn entry_url(pattern: &str, optional: &[&str], params: &[(String, String)]) -> Result<String, String> {
    if optional.is_empty() { return fill(pattern, params); }
    let present: Vec<_> = params.iter().filter(|(key, value)| {
        !value.is_empty() || !optional.contains(&key.as_str())
    }).cloned().collect();
    let parts = pattern.split('/').filter(|part| {
        let name = part.trim_matches(['{', '}']).split('=').next().unwrap_or("");
        !part.starts_with('{') || !optional.contains(&name) || present.iter().any(|(key, _)| key == name)
    }).collect::<Vec<_>>().join("/");
    fill(if parts.is_empty() { "/" } else { &parts }, &present)
}

/// Fills a pattern's `{name}` segments with percent-encoded values.
pub(crate) fn fill(pattern: &str, params: &[(String, String)]) -> Result<String, String> {
    let mut out = pattern.to_owned();
    for (name, value) in params {
        if value.is_empty() {
            return Err(format!("{pattern}: `{name}` is empty"));
        }
        let star = format!("{{*{name}}}");
        let mut slot = format!("{{{name}}}");
        for segment in pattern.split('/') {
            if let Some(kind) = segment.strip_prefix(&format!("{{{name}=")).and_then(|s| s.strip_suffix('}')) {
                if !perk_config::routing::matches(kind, value) {
                    return Err(format!("{pattern}: `{value}` does not match `{kind}` for `{name}`"));
                }
                slot = segment.to_owned();
            }
        }
        if out.contains(&star) {
            if value.is_empty() {
                return Err(format!("{pattern}: `{name}` is empty"));
            }
            let encoded = value.split('/').map(encode_segment).collect::<Vec<_>>().join("/");
            out = out.replacen(&star, &encoded, 1);
            continue;
        }
        if value.contains('/') {
            return Err(format!("{pattern}: `{name}` = {value:?} contains `/`, which a single segment cannot hold"));
        }
        if !out.contains(&slot) {
            return Err(format!("{pattern} has no parameter `{name}`"));
        }
        out = out.replacen(&slot, &encode_segment(value), 1);
    }
    if let Some(start) = out.find('{') {
        let name = &out[start + 1..out[start..].find('}').map_or(out.len(), |e| start + e)];
        return Err(format!("{pattern}: no value for `{name}`"));
    }
    Ok(out)
}

pub(crate) fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) use perk_config::routing::percent_decode;

/// `/docs/caching/` and `/docs/caching` are the same page.
pub(crate) fn normalize(path: &str) -> &str {
    if path.len() > 1 { path.trim_end_matches('/') } else { path }
}

/// Where a page's HTML goes in a static build: `/` → `index.html`,
/// `/docs/a%20b` → `docs/a b/index.html`.
pub(crate) fn page_file(url: &str) -> String {
    let url = normalize(url);
    if url == "/" {
        return "index.html".into();
    }
    let segs: Vec<String> = url.trim_start_matches('/').split('/').map(percent_decode).collect();
    format!("{}/index.html", segs.join("/"))
}

/// How `[build] base` changes the URLs `App::build` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Base {
    /// Root paths, unchanged. Also what `perk serve` sends.
    Root,
    /// Prefix every root path, such as `/docs`.
    Prefix(String),
    /// A path relative to the page, so one directory works at any mount.
    Relative,
}

impl Base {
    pub(crate) fn parse(base: Option<&str>) -> Result<Self, String> {
        match base {
            None => Ok(Base::Root),
            Some("") => Ok(Base::Relative),
            Some(prefix) if valid_prefix(prefix) => Ok(Base::Prefix(prefix.to_owned())),
            Some(prefix) => Err(format!("[build] base {prefix:?} must be \"\" or a prefix like \"/docs\"")),
        }
    }
}

fn valid_prefix(base: &str) -> bool {
    !base.is_empty()
        && base.starts_with('/')
        && !base.contains("//")
        && !base.ends_with('/')
        && base.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~'))
}

/// Links in `html` resolved to site paths: `(path, fragment)`. `page` is the
/// page that contains them. Query strings are dropped. External and
/// protocol-relative links are skipped. A relative link is joined to `page`,
/// and a [`Base::Prefix`] is stripped before the path is checked.
pub(crate) fn links(html: &str, page: &str, base: &Base) -> Vec<(String, Option<String>)> {
    attr_values(html, "href").into_iter().filter_map(|href| resolve_href(page, href, base)).collect()
}

/// The site path an `href` points at, or `None` when the link is external.
pub(crate) fn resolve_href(page: &str, href: &str, base: &Base) -> Option<(String, Option<String>)> {
    let href = href.replace("&amp;", "&");
    let (rest, frag) = match href.split_once('#') {
        Some((p, f)) => (p.to_owned(), Some(f.to_owned())),
        None => (href, None),
    };
    let frag = frag.filter(|f| !f.is_empty());
    let path = rest.split('?').next().unwrap_or("").to_owned();
    if path.is_empty() {
        return frag.map(|f| (String::new(), Some(f)));
    }
    if skip_link(&path) {
        return None;
    }
    let absolute = if path.starts_with('/') { strip_base(&path, base) } else { strip_base(&join_relative(page, &path), base) };
    Some((absolute, frag))
}

/// `mailto:`, `https://`, `javascript:` and `//cdn`.
fn skip_link(path: &str) -> bool {
    if path.starts_with("//") {
        return true;
    }
    match path.find(':') {
        Some(i) => !path[..i].contains('/'),
        None => false,
    }
}

fn strip_base(path: &str, base: &Base) -> String {
    let Base::Prefix(prefix) = base else {
        return path.to_owned();
    };
    let Some(rest) = path.strip_prefix(prefix.as_str()) else {
        return path.to_owned();
    };
    if rest.is_empty() || rest == "/" {
        return "/".into();
    }
    if rest.starts_with('/') { rest.to_owned() } else { path.to_owned() }
}

/// `page` is the directory a static host serves the page from (`/docs/a`
/// is `docs/a/index.html`). `rel` is a browser-relative URL.
fn join_relative(page: &str, rel: &str) -> String {
    let mut segs: Vec<&str> = segments(page);
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            other => segs.push(other),
        }
    }
    if segs.is_empty() { "/".into() } else { format!("/{}", segs.join("/")) }
}

fn segments(path: &str) -> Vec<&str> {
    path.trim_matches('/').split('/').filter(|s| !s.is_empty()).collect()
}

/// Rewrites root paths in `href`, `src` and `action` for the static files.
/// `page` is that file's site path; `404.html` is rewritten as `/`.
pub(crate) fn apply_base(html: &str, page: &str, base: &Base) -> String {
    if matches!(base, Base::Root) {
        return html.to_owned();
    }
    let b = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(rel) = html[i..].find('<') {
        let lt = i + rel;
        out.push_str(&html[i..lt]);
        if html[lt..].starts_with("<!--") {
            let end = html[lt..].find("-->").map_or(html.len(), |e| lt + e + 3);
            out.push_str(&html[lt..end]);
            i = end;
            continue;
        }
        let mut j = lt + 1;
        let mut quote = None;
        while j < b.len() {
            match (quote, b[j]) {
                (Some(q), c) if c == q => quote = None,
                (None, b'"' | b'\'') => quote = Some(b[j]),
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        let end = j.min(html.len());
        let tag = &html[lt..end];
        out.push_str(&rewrite_tag(tag, page, base));
        if end < html.len() && b[end] == b'>' {
            out.push('>');
            i = end + 1;
        } else {
            i = end;
        }
        for raw in ["script", "style"] {
            if tag.len() > raw.len() && tag[1..].starts_with(raw) && !tag[1 + raw.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
                let close = format!("</{raw}");
                let body_end = html[i.min(html.len())..].find(&close).map_or(html.len(), |e| i + e);
                out.push_str(&html[i..body_end]);
                i = body_end;
            }
        }
        if i >= html.len() {
            break;
        }
    }
    out.push_str(&html[i..]);
    out
}

const URL_ATTRS: &[&str] = &["href", "srcset", "src", "action", "poster"];

fn rewrite_tag(tag: &str, page: &str, base: &Base) -> String {
    let bytes = tag.as_bytes();
    let mut out = String::with_capacity(tag.len());
    let mut k = 0;
    while k < tag.len() {
        let rest = &tag[k..];
        let found = URL_ATTRS.iter().filter_map(|name| rest.find(name).map(|at| (at, *name))).min_by_key(|(at, _)| *at);
        let Some((at, name)) = found else {
            out.push_str(rest);
            break;
        };
        let abs = k + at;
        let before_ok = abs > 0 && bytes[abs - 1].is_ascii_whitespace();
        let after = &tag[abs + name.len()..];
        if before_ok && (after.starts_with("=\"") || after.starts_with("='")) {
            let q = after.as_bytes()[1] as char;
            let start = abs + name.len() + 2;
            let end = tag[start..].find(q).map_or(tag.len(), |p| start + p);
            out.push_str(&tag[k..start]);
            if name == "srcset" {
                out.push_str(&map_srcset(page, &tag[start..end], base));
            } else {
                out.push_str(&map_attr_url(page, &tag[start..end], base));
            }
            k = end;
        } else {
            out.push_str(&tag[k..abs + name.len()]);
            k = abs + name.len();
        }
    }
    out
}

// Each candidate starts with a non-whitespace URL. Preserve commas
// inside URLs (in particular data: URLs), descriptors and separators.
fn map_srcset(page: &str, mut raw: &str, base: &Base) -> String {
    let mut out = String::new();
    while !raw.is_empty() {
        let start = raw.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        out.push_str(&raw[..raw.len() - start.len()]);
        let url = start.split_ascii_whitespace().next().unwrap_or_default().trim_end_matches(',');
        out.push_str(&map_attr_url(page, url, base));
        raw = &start[url.len()..];
        let end = raw.find(',').unwrap_or(raw.len());
        out.push_str(&raw[..end]);
        raw = &raw[end..];
    }
    out
}

fn map_attr_url(page: &str, raw: &str, base: &Base) -> String {
    let decoded = raw.replace("&amp;", "&");
    if !decoded.starts_with('/') || decoded.starts_with("//") {
        return raw.to_owned();
    }
    escape_attr(&rooted(page, &decoded, base))
}

fn rooted(page: &str, url: &str, base: &Base) -> String {
    let (path, suffix) = split_suffix(url);
    match base {
        Base::Root => url.to_owned(),
        Base::Prefix(prefix) => {
            if path == prefix || path.starts_with(&format!("{prefix}/")) {
                url.to_owned()
            } else if path == "/" {
                // `suffix` is empty or starts with `?` or `#`, so the prefix
                // is the whole path: `/` becomes `/docs`, not `/docs/`.
                format!("{prefix}{suffix}")
            } else {
                format!("{prefix}{path}{suffix}")
            }
        }
        Base::Relative => relativize(page, path, suffix),
    }
}

fn split_suffix(url: &str) -> (&str, &str) {
    let cut = url.find(['?', '#']).unwrap_or(url.len());
    (&url[..cut], &url[cut..])
}

/// From the directory `page/index.html` lives in, to `path`.
fn relativize(page: &str, path: &str, suffix: &str) -> String {
    if normalize(page) == normalize(path) {
        return if suffix.is_empty() {
            "./".into()
        } else if let Some(frag) = suffix.strip_prefix('#') {
            format!("#{frag}")
        } else {
            format!(".{suffix}")
        };
    }
    let from = segments(page);
    let to = segments(path);
    let mut i = 0;
    while i < from.len() && i < to.len() && from[i] == to[i] {
        i += 1;
    }
    let file = to.last().is_some_and(|s| s.contains('.'));
    let mut out = String::new();
    for _ in i..from.len() {
        out.push_str("../");
    }
    let down = &to[i..];
    if down.is_empty() {
        if out.is_empty() {
            out.push_str("./");
        }
    } else {
        out.push_str(&down.join("/"));
        if !file {
            out.push('/');
        }
    }
    out.push_str(suffix);
    out
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// Every `id="…"` in `html`.
pub(crate) fn ids(html: &str) -> BTreeSet<String> {
    attr_values(html, "id").into_iter().map(str::to_owned).collect()
}

/// The double-quoted values of attribute `name` on tags in `html`. Text
/// that merely looks like an attribute, such as `href="/x"` in a code
/// sample, is outside any tag and is skipped. `<script>`, `<style>` and
/// comment bodies are skipped too.
pub(crate) fn attr_values<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    let b = html.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(lt) = html[i..].find('<').map(|p| p + i) {
        let rest = &html[lt..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(html.len(), |e| lt + e + 3);
            continue;
        }
        // The tag runs to the first `>` outside a quoted value.
        let mut j = lt + 1;
        let mut quote = None;
        while j < b.len() {
            match (quote, b[j]) {
                (Some(q), c) if c == q => quote = None,
                (None, b'"' | b'\'') => quote = Some(b[j]),
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        let tag = &html[lt..j.min(html.len())];
        let mut k = 0;
        while let Some(at) = tag[k..].find(name).map(|p| p + k) {
            let before = tag.as_bytes()[at.saturating_sub(1)];
            let after = &tag[at + name.len()..];
            if at > 0 && before.is_ascii_whitespace() && after.starts_with("=\"") {
                let v = &after[2..];
                out.push(&v[..v.find('"').unwrap_or(v.len())]);
            }
            k = at + name.len();
        }
        i = j + 1;
        for raw in ["script", "style"] {
            if tag.len() > raw.len() && tag[1..].starts_with(raw) && !tag[1 + raw.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
                let close = format!("</{raw}");
                i = html[i.min(html.len())..].find(&close).map_or(html.len(), |e| i + e);
            }
        }
        if i >= html.len() {
            break;
        }
    }
    out
}

/// One prerendered page.
pub(crate) struct BuiltPage {
    /// Percent-encoded, without a trailing slash (except `/`).
    pub url: String,
    pub route: usize,
    pub params: Vec<(String, String)>,
    pub html: String,
}

/// A crawl's pages and the problems it found.
pub(crate) struct Crawl {
    pub pages: Vec<BuiltPage>,
    /// Problems that always fail a build: a render error, a listed entry
    /// that does not exist, a prerendered route with no pages.
    pub errors: Vec<String>,
    /// Links that lead nowhere. A build fails on them unless told not to.
    pub broken: Vec<String>,
}

/// What a link may point at besides a page: assets, public files, file
/// routes and data endpoints.
pub(crate) struct Known<'a> {
    pub files: &'a BTreeSet<String>,
    pub base: Base,
}

pub(crate) async fn crawl<S, F>(routes: &[Route<S>], seeds: Vec<(String, Option<String>)>, known: Known<'_>, render: F) -> Crawl
where
    F: Fn(usize, RouteInput) -> crate::BoxFut<'static, Result<String, crate::Error>>,
{
    let mut errors = Vec::new();
    let mut broken = Vec::new();
    let mut queue: VecDeque<(String, Option<String>)> = VecDeque::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (url, from) in seeds {
        let url = normalize(&url).to_owned();
        if seen.insert(url.clone()) {
            queue.push_back((url, from));
        }
    }
    let mut pages: Vec<BuiltPage> = Vec::new();
    // (page, link path, fragment) for links to rendered pages, checked at the end.
    let mut anchors: Vec<(String, String, String)> = Vec::new();
    while let Some((url, from)) = queue.pop_front() {
        let Some((ri, params)) = match_route(routes, &url) else {
            errors.push(format!("{url}: no route serves this path"));
            continue;
        };
        let input = RouteInput { params: params.clone(), query: Vec::new() };
        let html = match render(ri, input).await {
            Ok(html) => html,
            Err(crate::Error::NotFound) => {
                match from {
                    Some(from) if from != ENTRY => broken.push(format!("{from}: links to {url}, which is not found")),
                    _ => errors.push(format!("{url}: listed as an entry, but its page is not found")),
                }
                continue;
            }
            Err(e) => {
                errors.push(format!("{url}: {e}"));
                continue;
            }
        };
        for (path, frag) in links(&html, &url, &known.base) {
            if path.is_empty() {
                if let Some(f) = frag {
                    anchors.push((url.clone(), url.clone(), f));
                }
                continue;
            }
            let target = normalize(&path).to_owned();
            if known.files.contains(&path) || known.files.contains(&target) {
                continue;
            }
            match match_route(routes, &target) {
                Some((ti, _)) if routes[ti].prerender => {
                    if let Some(f) = frag.filter(|f| !f.is_empty()) {
                        anchors.push((url.clone(), target.clone(), f));
                    }
                    if seen.insert(target.clone()) {
                        queue.push_back((target, Some(url.clone())));
                    }
                }
                // A page rendered per request: it exists, but its anchors are unknown.
                Some(_) => {}
                None => broken.push(format!("{url}: broken link to {path}")),
            }
        }
        pages.push(BuiltPage { url, route: ri, params, html });
    }
    let ids_by_url: BTreeMap<&str, BTreeSet<String>> = pages.iter().map(|p| (p.url.as_str(), ids(&p.html))).collect();
    for (from, target, frag) in anchors {
        if let Some(set) = ids_by_url.get(target.as_str())
            && !set.contains(&frag)
        {
            broken.push(format!("{from}: link to missing anchor {target}#{frag}"));
        }
    }
    for (i, r) in routes.iter().enumerate() {
        if r.prerender && !r.params.is_empty() && !pages.iter().any(|p| p.route == i) {
            errors.push(format!("{}: prerendered, but no entries are listed and no page links to it; list them with `App::entries`", r.path));
        }
    }
    pages.sort_by(|a, b| a.url.cmp(&b.url));
    broken.sort();
    broken.dedup();
    Crawl { pages, errors, broken }
}

/// Marks a seed that came from `App::entries` rather than a link.
pub(crate) const ENTRY: &str = "\u{0}entry";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_encodes_and_refuses_slashes() {
        assert_eq!(fill("/docs/{slug}", &[("slug".into(), "a b".into())]).unwrap(), "/docs/a%20b");
        assert!(fill("/docs/{slug}", &[("slug".into(), "a/b".into())]).is_err());
        assert!(fill("/docs/{slug}", &[]).is_err());
        assert_eq!(page_file("/docs/a%20b/"), "docs/a b/index.html");
        assert_eq!(page_file("/"), "index.html");
    }

    fn never(_: &crate::RequestContext<()>, _: &RouteInput) -> crate::BoxFut<'static, Result<crate::Page, crate::Error>> {
        unreachable!("the crawl test renders through its own closure")
    }

    fn route(path: &'static str, params: &'static [&'static str], prerender: bool) -> Route<()> {
        Route { path, params, trailing_slash: "never", layouts: &[], error_pages: vec![], optional: &[], prerender, render: never, data: None, native_data: None, js_bytes: 0, css_bytes: 0 }
    }

    #[tokio::test]
    async fn crawl_follows_links_and_reports_what_is_broken() {
        let routes = vec![route("/", &[], true), route("/docs/{slug}", &["slug"], true), route("/account", &[], false), route("/tags/{tag}", &["tag"], true)];
        let files: BTreeSet<String> = ["/style.css".to_owned()].into();
        let base = Base::Root;
        let html = |i: usize, input: &RouteInput| -> Result<String, crate::Error> {
            match (i, input.param("slug")) {
                (0, _) => Ok(r##"<a href="/docs/intro/">Intro</a><a href="/account">Me</a><link href="/style.css"><a href="/nope">x</a>"##.into()),
                (1, "intro") => Ok(r##"<h2 id="setup">Setup</h2><a href="/docs/next#setup">n</a><a href="#setup">s</a><a href="#gone">g</a>"##.into()),
                (1, "next") => Ok(r#"<p id="other">Next</p>"#.into()),
                (1, "missing") => Err(crate::Error::NotFound),
                _ => Err(crate::Error::NotFound),
            }
        };
        let seeds = vec![("/".to_owned(), None), ("/docs/missing".to_owned(), Some(ENTRY.to_owned()))];
        let c = crawl(&routes, seeds, Known { files: &files, base }, move |i, input| {
            let r = html(i, &input);
            Box::pin(async move { r })
        })
        .await;
        let urls: Vec<&str> = c.pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(urls, ["/", "/docs/intro", "/docs/next"], "found by following links");
        assert_eq!(c.pages[1].params, [("slug".to_owned(), "intro".to_owned())]);
        assert_eq!(
            c.broken,
            ["/: broken link to /nope", "/docs/intro: link to missing anchor /docs/intro#gone", "/docs/intro: link to missing anchor /docs/next#setup"],
        );
        assert!(c.errors.iter().any(|e| e == "/docs/missing: listed as an entry, but its page is not found"), "{:?}", c.errors);
        assert!(c.errors.iter().any(|e| e.starts_with("/tags/{tag}: prerendered, but no entries")), "{:?}", c.errors);
        assert_eq!(c.errors.len(), 2, "{:?}", c.errors);
    }

    #[test]
    fn attributes_are_read_from_tags_only() {
        let html = r#"<p>Write <code>href="/nope"</code>.</p><a class="x" href="/yes" id="a">y</a><!-- <a href="/c"> --><script>let s = '<a href="/s">';</script><div data-id="q" id="b"></div>"#;
        assert_eq!(attr_values(html, "href"), ["/yes"]);
        assert_eq!(ids(html), ["a".to_owned(), "b".to_owned()].into());
    }

    #[test]
    fn links_skip_external_and_keep_fragments() {
        let html = r##"<a href="/docs/x/#top">x</a><a href="https://e.com/">e</a><a href="//cdn/x">c</a><a href="#here">h</a><a href="/s?q=1&amp;r=2">s</a>"##;
        let l = links(html, "/", &Base::Root);
        assert_eq!(l, vec![("/docs/x/".into(), Some("top".into())), (String::new(), Some("here".into())), ("/s".into(), None)]);
    }

    #[test]
    fn srcset_candidates_keep_descriptors_and_external_urls() {
        let html = r#"<source srcset="data:image/png;base64,foo 1x, /a.png 2x, //cdn/b.png 3x"><img srcset="/c.png, /d.png 2x" src="/e.png">"#;
        let out = apply_base(html, "/page", &Base::Prefix("/demo".into()));
        assert!(out.contains("data:image/png;base64,foo 1x, /demo/a.png 2x, //cdn/b.png 3x"));
        assert!(out.contains(r#"srcset="/demo/c.png, /demo/d.png 2x" src="/demo/e.png""#));
    }

    #[test]
    fn a_prefix_is_added_and_then_stripped() {
        let html = r#"<a href="/">home</a><a href="/?q=1#top">h</a><a href="/guide">g</a><link href="/_perk/assets/a.js"><img src="/favicon.svg"><a href="/guide?q=1&amp;r=2#s">q</a><a href="https://e.com/">e</a>"#;
        let out = apply_base(html, "/docs/a", &Base::Prefix("/docs".into()));
        assert!(out.contains("href=\"/docs\">"), "{out}");
        assert!(out.contains("href=\"/docs?q=1#top\""), "{out}");
        assert!(out.contains("href=\"/docs/guide\""), "{out}");
        assert!(out.contains("href=\"/docs/_perk/assets/a.js\""), "{out}");
        assert!(out.contains("src=\"/docs/favicon.svg\""), "{out}");
        assert!(out.contains("href=\"/docs/guide?q=1&amp;r=2#s\""), "{out}");
        assert!(out.contains("href=\"https://e.com/\""), "{out}");
        let again = apply_base(&out, "/docs/a", &Base::Prefix("/docs".into()));
        assert_eq!(again, out, "a path that already has the prefix is left alone");
        let links = links(&out, "/docs/a", &Base::Prefix("/docs".into()));
        assert_eq!(links[0], ("/".into(), None));
        assert_eq!(links[1], ("/".into(), Some("top".into())));
        assert!(links.iter().any(|(p, _)| p == "/_perk/assets/a.js"));
        assert!(links.iter().any(|(p, f)| p == "/guide" && f.as_deref() == Some("s")));
    }

    #[test]
    fn an_empty_base_is_relative_to_the_page() {
        let html = r#"<a href="/">home</a><a href="/guide">g</a><a href="/docs/a">here</a><a href="/docs/a#s">s</a><link href="/_perk/assets/a.js"><img src="/favicon.svg"><a href="/s?q=1&amp;r=2">q</a>"#;
        let out = apply_base(html, "/docs/a", &Base::Relative);
        assert!(out.contains("href=\"../../\""), "{out}");
        assert!(out.contains("href=\"../../guide/\""), "{out}");
        assert!(out.contains("href=\"./\"") || out.contains("href=\"./\""), "{out}");
        assert!(out.contains("href=\"#s\""), "{out}");
        assert!(out.contains("href=\"../../_perk/assets/a.js\""), "{out}");
        assert!(out.contains("src=\"../../favicon.svg\""), "{out}");
        assert!(out.contains("href=\"../../s/?q=1&amp;r=2\""), "{out}");
        let home = apply_base(r#"<a href="/guide">g</a><link href="/_perk/assets/a.js">"#, "/", &Base::Relative);
        assert!(home.contains("href=\"guide/\""), "{home}");
        assert!(home.contains("href=\"_perk/assets/a.js\""), "{home}");
        let links = links(&out, "/docs/a", &Base::Relative);
        let paths: Vec<&str> = links.iter().map(|(p, _)| p.as_str()).collect();
        assert!(paths.contains(&"/"), "{paths:?}");
        assert!(paths.contains(&"/guide"), "{paths:?}");
        assert!(paths.contains(&"/_perk/assets/a.js"), "{paths:?}");
    }

    #[test]
    fn relative_links_are_checked_from_the_page_that_wrote_them() {
        let html = r##"<a href="intro/">i</a><a href="../nope">n</a><a href="#here">h</a>"##;
        let l = links(html, "/docs", &Base::Root);
        assert_eq!(l, vec![("/docs/intro".into(), None), ("/nope".into(), None), (String::new(), Some("here".into()))]);
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    #[test]
    fn matching_and_entries_agree_on_decoded_values_and_precedence() {
        let patterns = [
            ("/book/{*rest}", &[][..]),
            ("/book/{slug}", &[][..]),
            ("/book/{id=int}", &[][..]),
            ("/book/new", &[][..]),
            ("/book/{year=int}", &["year"][..]),
        ];
        let matched = |path| select(patterns.iter().enumerate().map(|(i, &(p, o))| (p, o, i)), path).unwrap();
        assert_eq!(matched("/book/42/").0, 2);
        assert_eq!(matched("/book/%34%32").1, [("id".into(), "42".into())]);
        assert_eq!(matched("/book/new").0, 3);
        assert_eq!(matched("/book/novel").0, 1);
        assert_eq!(matched("/book/a/b").0, 0);
        assert_eq!(matched("/book").0, 4);
        assert_eq!(entry_url("/{id=int}", &["id"], &[("id".into(),"".into())]).unwrap(), "/");
        assert_eq!(entry_url("/book/{year=int}", &["year"], &[("year".into(),"".into())]).unwrap(), "/book");
        assert_eq!(fill("/book/{id=int}", &[("id".into(),"23".into())]).unwrap(), "/book/23");
        assert!(fill("/book/{id=int}", &[("id".into(),"words".into())]).is_err());
    }
}
