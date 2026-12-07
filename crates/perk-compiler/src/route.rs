//! Filesystem routes.
//!
//! `layout.perk` is not a URL. It wraps every page in its directory, and nested
//! folders nest layouts, outermost first. A path may contain one `[param]`
//! segment: `blog/[slug].perk` is `/blog/{slug}`. The parameter is a string on
//! the page, and an argument to every source the page loads. Rest parameters,
//! optional segments and a second dynamic segment are rejected.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::Diag;
use crate::component::{self, CompImport, Set};
use crate::expr::Expr;
use crate::native::{self, Client};
use crate::parse::{self, AttrValue, Node, PageFile, Part};
use crate::script;

pub struct Span {
    pub base: usize,
    pub src: String,
    pub display: String,
}

pub struct PreparedPage {
    pub display: String,
    pub rel: PathBuf,
    /// Axum path. A dynamic segment is `{name}`.
    pub pattern: String,
    /// The dynamic segments' names, in path order.
    pub params: Vec<String>,
    pub page: PageFile,
    /// Web pages stay the HTML route. Native screens share the path and are
    /// not served as documents.
    pub client: Client,
    /// One stylesheet per layout that has CSS, outermost first: the
    /// layout's own `<style>` plus those of the components it imports.
    /// `(name, css)`; every page under the layout links the same file.
    pub layout_css: Vec<(String, String)>,
    /// `src/routes/404.perk`: the page for paths that match nothing. Not a route.
    pub not_found: bool,
}

pub struct Prepared {
    pub pages: Vec<PreparedPage>,
    pub spans: Vec<Span>,
    /// Component files this build read. Used to rebuild when one changes.
    pub component_files: Vec<PathBuf>,
}

struct Parsed {
    rel: PathBuf,
    display: String,
    src: String,
    page: PageFile,
    /// Axum path for a page. Empty when the path failed to classify.
    pattern: String,
    param: Option<String>,
    client: Client,
    /// `account.perk` for both `account.perk` and `account.native.perk`.
    route_rel: PathBuf,
    layout: bool,
    classified: bool,
    source_names: Vec<String>,
    state_names: Vec<String>,
    /// Component imports in this file, resolved to absolute paths.
    component_imports: Vec<CompImport>,
}

pub fn prepare(routes_dir: &Path, css_scope: bool) -> Result<Prepared, String> {
    let mut rels = Vec::new();
    collect(routes_dir, routes_dir, &mut rels).map_err(|e| format!("reading {}: {e}", routes_dir.display()))?;
    rels.sort();

    let mut errors = String::new();
    let mut parsed = Vec::new();
    for rel in rels {
        let path = routes_dir.join(&rel);
        let src = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        let display = rel.display().to_string();
        let page = match parse::parse(&src) {
            Ok(p) => p,
            Err(d) => {
                errors.push_str(&d.render(&format!("src/routes/{display}"), &src));
                continue;
            }
        };
        let client = if native::is_native_file(&rel) { Client::Native } else { Client::Web };
        let route_rel = native::route_rel(&rel);
        let (pattern, param, classified) = match route_pattern(&route_rel) {
            Ok((pattern, param)) => (pattern, param, true),
            Err(d) => {
                errors.push_str(&d.render(&format!("src/routes/{display}"), &src));
                (String::new(), None, false)
            }
        };
        parsed.push(Parsed { rel, display, src, page, pattern, param, client, route_rel, layout: false, classified, source_names: Vec::new(), state_names: Vec::new(), component_imports: Vec::new() });
    }
    for f in &mut parsed {
        let Some((src, pos)) = &f.page.script else {
            continue;
        };
        match script::parse(src, *pos) {
            Ok(s) => {
                f.source_names = s.sources;
                f.state_names = s.state.into_iter().map(|(n, _)| n).collect();
                let from = routes_dir.join(&f.rel);
                for c in s.components {
                    match component::resolve(&from, &c.spec, &component::lib_dir(routes_dir), c.pos) {
                        Ok(path) => {
                            if let Some(d) = native::client_mismatch(&from, &path, &c.spec, c.pos) {
                                errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
                            } else {
                                f.component_imports.push(CompImport { name: c.name, path, spec: c.spec, pos: c.pos });
                            }
                        }
                        Err(d) => errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src)),
                    }
                }
            }
            Err(d) => errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src)),
        }
    }
    let mut roots = Vec::new();
    for f in &parsed {
        let from = routes_dir.join(&f.rel);
        for c in &f.component_imports {
            roots.push((from.clone(), c.clone()));
        }
    }
    let mut components = component::load(routes_dir, &roots, &mut errors);
    for f in &mut parsed {
        f.layout = f.route_rel.file_name().is_some_and(|n| n == "layout.perk");
    }

    for f in &parsed {
        if f.layout {
            if let Err(d) = check_layout(f) {
                errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
            }
        } else if let Some(pos) = first_slot(&f.page.nodes) {
            let d = Diag::new(pos, "`<slot>` belongs in `layout.perk` or a component").help("a page passes children by nesting them in the component tag");
            errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
        } else if f.route_rel.file_name().is_some_and(|n| n == "404.perk") {
            if f.route_rel != Path::new("404.perk") {
                let d = Diag::new(0, "`404.perk` goes directly in `src/routes`").help("one page answers every path that matches nothing");
                errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
            } else if f.client == Client::Web && f.page.prerender == Some(false) {
                let d = Diag::new(0, "`404.perk` is always prerendered").help("remove `export const prerender = false`");
                errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
            }
        }
    }

    let mut patterns: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in parsed.iter().enumerate() {
        if f.layout || !f.classified || f.rel == Path::new("404.perk") {
            continue;
        }
        let key = format!("{}:{}", f.client.as_str(), f.pattern);
        patterns.entry(key).or_default().push(i);
    }
    for (pattern, idxs) in &patterns {
        if idxs.len() > 1 {
            let names: Vec<&str> = idxs.iter().map(|i| parsed[*i].display.as_str()).collect();
            let f = &parsed[idxs[1]];
            let shown = pattern.split_once(':').map(|(_, p)| p).unwrap_or(pattern);
            let d = Diag::new(0, format!("`{}` and `{}` both serve `{shown}`", names[0], names[1])).help("an `index.perk` and a file of the same name are the same route; keep one. A `.native.perk` file is the phone screen for that path, not a second page");
            if names.len() > 2 {
                errors.push_str(&format!("`{}` also serves `{shown}`\n", names[2..].join("`, `")));
            }
            errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    // Shift template positions into one buffer so a later diagnostic can name
    // the file it came from. Each file is shifted once and then cloned per page.
    let mut buf = String::new();
    let mut spans = Vec::new();
    for f in &mut parsed {
        let base = buf.len();
        buf.push_str(&f.src);
        spans.push(Span { base, src: f.src.clone(), display: format!("src/routes/{}", f.display) });
        buf.push('\n');
        shift_nodes(&mut f.page.nodes, base);
        if let Some(at) = &mut f.page.style_at {
            *at += base;
        }
    }
    let component_files: Vec<PathBuf> = components.by_path.keys().cloned().collect();
    for path in &component_files {
        let Some(comp) = components.by_path.get_mut(path) else {
            continue;
        };
        let base = buf.len();
        buf.push_str(&comp.src);
        spans.push(Span { base, src: comp.src.clone(), display: comp.display.clone() });
        buf.push('\n');
        shift_nodes(&mut comp.nodes, base);
        if let Some(at) = &mut comp.style_at {
            *at += base;
        }
    }
    if let Err(diags) = components.inline(css_scope) {
        for d in diags {
            errors.push_str(&render_diag(&spans, &d));
        }
    }
    if errors.is_empty() {
        for f in &mut parsed {
            let mut diags = Vec::new();
            components.expand(&mut f.page.nodes, &f.component_imports, &mut diags);
            for d in diags {
                errors.push_str(&render_diag(&spans, &d));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    for f in &mut parsed {
        if f.client == Client::Native {
            // Phone styles are not CSS, and they are not scoped onto HTML.
            if f.page.style_global {
                let d = Diag::new(f.page.style_at.unwrap_or(0), "a native screen has no `<style global>`").help("write `Screen { padding: 16; }`. Selectors are a widget, or a widget and a class");
                errors.push_str(&render_diag(&spans, &d));
            } else if let Some(style) = &f.page.style {
                if let Err(d) = native::check_style(style, f.page.style_at.unwrap_or(0)) {
                    errors.push_str(&render_diag(&spans, &d));
                }
            }
        } else if css_scope {
            if let Err(err) = crate::css::apply(&mut f.page.style, f.page.style_global, &mut f.page.nodes) {
                let pos = f.page.style_at.unwrap_or(0) + err.pos;
                let d = Diag::new(pos, err.msg).help("selectors are scoped to this file. Wrap one in `:global(...)`, or mark the block `<style global>`");
                errors.push_str(&render_diag(&spans, &d));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut pages = Vec::new();
    for f in &parsed {
        if f.layout || !f.classified {
            continue;
        }
        let pattern = f.pattern.clone();
        let chain = layout_chain(&parsed, &f.route_rel, f.client);
        let layouts: Vec<&Parsed> = chain.iter().map(|n| &parsed[*n]).collect();
        if let Err(msg) = check_state(&layouts, f, &components) {
            errors.push_str(&msg);
            continue;
        }
        let (page, layout_css) = compose(&layouts, f, &components, f.client, &mut buf, &mut spans);
        let not_found = f.route_rel == Path::new("404.perk");
        if f.client == Client::Native {
            let params: Vec<String> = f.param.iter().cloned().collect();
            if let Err(d) = native::check_view(&page, &params) {
                errors.push_str(&render_diag(&spans, &d));
                continue;
            }
            pages.push(PreparedPage { display: f.display.clone(), rel: f.rel.clone(), pattern, params, page, client: f.client, layout_css, not_found });
        } else {
            if let Err(d) = native::reject_web_widgets(&page.nodes) {
                errors.push_str(&render_diag(&spans, &d));
                continue;
            }
            pages.push(PreparedPage { display: f.display.clone(), rel: f.rel.clone(), pattern, params: f.param.iter().cloned().collect(), page, client: f.client, layout_css, not_found });
        }
    }
    if errors.is_empty() {
        errors.push_str(&check_links(&pages, &spans));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(Prepared { pages, spans, component_files })
}

pub fn render_diag(spans: &[Span], d: &Diag) -> String {
    if let Some(s) = spans.iter().find(|s| d.pos >= s.base && d.pos < s.base + s.src.len()) {
        let mut d = d.clone();
        d.pos -= s.base;
        return d.render(&s.display, &s.src);
    }
    d.render("src/routes/(composed)", "")
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !dir.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such directory"));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            collect(root, &p, out)?;
        } else if p.extension().is_some_and(|x| x == "perk") {
            out.push(p.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    Ok(())
}

fn route_pattern(rel: &Path) -> Result<(String, Option<String>), Diag> {
    let segs = stem_segs(rel);
    let mut param = None;
    let mut parts = Vec::new();
    for (i, seg) in segs.iter().enumerate() {
        if i + 1 == segs.len() && seg == "index" {
            continue;
        }
        if let Some(name) = dynamic_name(seg)? {
            if param.is_some() {
                return Err(Diag::new(0, format!("a route can have only one `[param]` segment; this path also has `[{name}]`")).help("rest parameters and multiple dynamic segments are not in this milestone"));
            }
            param = Some(name.clone());
            parts.push(format!("{{{name}}}"));
        } else {
            parts.push(seg.clone());
        }
    }
    let pattern = if parts.is_empty() { "/".to_owned() } else { format!("/{}", parts.join("/")) };
    Ok((pattern, param))
}

fn stem_segs(rel: &Path) -> Vec<String> {
    rel.with_extension("").components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()
}

/// `Some(name)` for a `[param]` segment, `None` for a static segment.
fn dynamic_name(seg: &str) -> Result<Option<String>, Diag> {
    if seg.starts_with("[[") && seg.ends_with("]]") {
        return Err(Diag::new(0, format!("optional segments (`{seg}`) are not supported")).help("this milestone has layouts and one `[param]` segment"));
    }
    if seg.starts_with("[...") && seg.ends_with(']') {
        return Err(Diag::new(0, format!("rest parameters (`{seg}`) are not supported")).help("this milestone has layouts and one `[param]` segment"));
    }
    if let Some(name) = seg.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if !is_param_name(name) {
            return Err(Diag::new(0, format!("`[{name}]` is not a valid parameter name")).help("use a Rust identifier: letters, digits and `_`. `self`, `super`, `crate` and `Self` are not allowed"));
        }
        return Ok(Some(name.to_owned()));
    }
    if seg.contains('[') || seg.contains(']') {
        return Err(Diag::new(0, format!("`{seg}` is not a valid route segment")));
    }
    Ok(None)
}

fn is_param_name(name: &str) -> bool {
    if matches!(name, "self" | "super" | "crate" | "Self") {
        return false;
    }
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn check_layout(f: &Parsed) -> Result<(), Diag> {
    let slots = slot_positions(&f.page.nodes);
    match slots.as_slice() {
        [] => {
            return Err(Diag::new(0, "`layout.perk` needs a `<slot>` where the page is rendered").help("write `<slot />` once; the pages in this folder are rendered there"));
        }
        [_] => {}
        [_, second, ..] => {
            return Err(Diag::new(*second, "a layout can have only one `<slot>`"));
        }
    }
    Ok(())
}

fn check_state(layouts: &[&Parsed], page: &Parsed, components: &Set) -> Result<(), String> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_components = BTreeSet::new();
    for f in layouts.iter().copied().chain(std::iter::once(page)) {
        if let Some((src, base)) = &f.page.script {
            for name in &f.state_names {
                if let Some(prev) = seen.get(name) {
                    let pos = src.find(&format!("let {name}")).map_or(*base, |i| base + i);
                    let d = Diag::new(pos, format!("`$state` `{name}` is already declared in `{prev}`"));
                    return Err(d.render(&format!("src/routes/{}", f.display), &f.src));
                }
                if page.param.as_ref().is_some_and(|p| p == name) {
                    let pos = src.find(&format!("let {name}")).map_or(*base, |i| base + i);
                    let d = Diag::new(pos, format!("`{name}` is the route parameter, so it cannot also be `$state`"));
                    return Err(d.render(&format!("src/routes/{}", f.display), &f.src));
                }
                seen.insert(name.clone(), f.display.clone());
            }
        }
        for import in &f.component_imports {
            let Some(comp) = components.by_path.get(&import.path) else {
                continue;
            };
            for path in &comp.chain {
                if !seen_components.insert(path.clone()) {
                    continue;
                }
                let Some(nested) = components.by_path.get(path) else {
                    continue;
                };
                for name in &nested.state {
                    if let Some(prev) = seen.get(name) {
                        let pos = nested.src.find(&format!("let {name}")).unwrap_or(0);
                        let d = Diag::new(pos, format!("`$state` `{name}` is already declared in `{prev}`"));
                        return Err(d.render(&nested.display, &nested.src));
                    }
                    if page.param.as_ref().is_some_and(|p| p == name) {
                        let pos = nested.src.find(&format!("let {name}")).unwrap_or(0);
                        let d = Diag::new(pos, format!("`{name}` is the route parameter, so it cannot also be `$state`"));
                        return Err(d.render(&nested.display, &nested.src));
                    }
                    seen.insert(name.clone(), nested.display.clone());
                }
            }
        }
    }
    Ok(())
}

/// Layouts that wrap `page`, outermost first. A web layout never wraps a
/// phone screen, and `layout.native.perk` never wraps a web page.
fn layout_chain(files: &[Parsed], page: &Path, client: Client) -> Vec<usize> {
    let mut dirs = Vec::new();
    let mut dir = page.parent().unwrap_or(Path::new("")).to_path_buf();
    loop {
        dirs.push(dir.clone());
        if dir.as_os_str().is_empty() {
            break;
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
    dirs.reverse();
    let name = match client {
        Client::Web => "layout.perk",
        Client::Native => "layout.native.perk",
    };
    let mut out = Vec::new();
    for d in dirs {
        let candidate = if d.as_os_str().is_empty() { PathBuf::from(name) } else { d.join(name) };
        if let Some(i) = files.iter().position(|f| f.layout && f.client == client && f.rel == candidate) {
            out.push(i);
        }
    }
    out
}

/// A static link to a route the other client has and this one does not.
fn check_links(pages: &[PreparedPage], spans: &[Span]) -> String {
    let routes: Vec<&PreparedPage> = pages.iter().filter(|p| !p.not_found).collect();
    let mut errors = String::new();
    for page in &routes {
        for (href, pos) in native::static_hrefs(&page.page.nodes) {
            let here = routes.iter().any(|p| p.client == page.client && native::matches_route(&p.pattern, &href));
            let other = routes.iter().any(|p| p.client != page.client && native::matches_route(&p.pattern, &href));
            if here || !other {
                continue;
            }
            let (msg, help) = match page.client {
                Client::Native => (format!("`{href}` is a web page and has no native screen"), "add a `.native.perk` file for that route, or remove the link"),
                Client::Web => (format!("`{href}` is a native screen and has no web page"), "add a `.perk` file for that route, or remove the link"),
            };
            errors.push_str(&render_diag(spans, &Diag::new(pos, msg).help(help)));
        }
    }
    errors
}

fn compose(layouts: &[&Parsed], page: &Parsed, components: &Set, client: Client, buf: &mut String, spans: &mut Vec<Span>) -> (PageFile, Vec<(String, String)>) {
    let mut nodes = page.page.nodes.clone();
    stamp_layer(&mut nodes, layouts.len());
    for (depth, layout) in layouts.iter().enumerate().rev() {
        let mut tree = layout.page.nodes.clone();
        stamp_layer(&mut tree, depth);
        let mut child = Some(std::mem::take(&mut nodes));
        fill_slot(&mut tree, &mut child);
        nodes = tree;
    }
    let mut next = 0usize;
    renumber(&mut nodes, &mut next);

    let mut layout_css = Vec::new();
    let mut seen_css = BTreeSet::new();
    let push_style = |css: &mut String, style: &str| {
        if style.trim().is_empty() {
            return;
        }
        if !css.is_empty() && !css.ends_with('\n') {
            css.push('\n');
        }
        css.push_str(style);
        if !style.ends_with('\n') {
            css.push('\n');
        }
    };
    let mut css = String::new();
    for f in layouts.iter().copied().chain(std::iter::once(page)) {
        let mut sheet = String::new();
        for import in &f.component_imports {
            let Some(comp) = components.by_path.get(&import.path) else {
                continue;
            };
            for path in &comp.chain {
                if !seen_css.insert(path.clone()) {
                    continue;
                }
                if let Some(nested) = components.by_path.get(path) {
                    if let Some(style) = &nested.style {
                        push_style(&mut sheet, style);
                    }
                }
            }
        }
        if let Some(style) = &f.page.style {
            push_style(&mut sheet, style);
        }
        if client == Client::Web && f.layout {
            if !sheet.trim().is_empty() {
                let name: String = f.rel.with_extension("").to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                layout_css.push((name, sheet));
            }
        } else if client == Client::Native {
            // One style document for the screen. Nothing is linked as CSS.
            push_style(&mut css, &sheet);
        } else {
            css = sheet;
        }
    }

    let mut merged = String::new();
    let mut seen_script = BTreeSet::new();
    for f in layouts.iter().copied().chain(std::iter::once(page)) {
        for import in &f.component_imports {
            let Some(comp) = components.by_path.get(&import.path) else {
                continue;
            };
            for path in &comp.chain {
                if !seen_script.insert(path.clone()) {
                    continue;
                }
                if let Some(nested) = components.by_path.get(path) {
                    if !nested.script_body.trim().is_empty() {
                        merged.push_str(&nested.script_body);
                        if !nested.script_body.ends_with('\n') {
                            merged.push('\n');
                        }
                    }
                }
            }
        }
        if let Some((src, _)) = &f.page.script {
            merged.push_str(src);
            if !src.ends_with('\n') {
                merged.push('\n');
            }
        }
    }
    let script = if merged.is_empty() {
        None
    } else {
        let base = buf.len();
        buf.push_str(&merged);
        spans.push(Span { base, src: merged.clone(), display: format!("src/routes/{} (script)", page.display) });
        buf.push('\n');
        Some((merged, base))
    };

    let file = PageFile {
        script,
        module_script: page.page.module_script.clone(),
        style: if css.trim().is_empty() { None } else { Some(css) },
        style_global: false,
        style_at: None,
        nodes,
        // The page's own setting, else the nearest layout's.
        prerender: page.page.prerender.or_else(|| layouts.iter().rev().find_map(|l| l.page.prerender)),
    };
    (file, layout_css)
}

/// The attribute that records which file a `<head>`, `<html />` or `<body />`
/// came from: 0 for the outermost layout, up to the page itself. The inner
/// file wins when two set the same tag or attribute.
pub const LAYER_ATTR: &str = "__perk_layer";

fn stamp_layer(nodes: &mut [Node], layer: usize) {
    for n in nodes {
        match n {
            Node::Element(e) if matches!(e.tag.as_str(), "head" | "html" | "body") => {
                if !e.attrs.iter().any(|a| a.name == LAYER_ATTR) {
                    e.attrs.push(parse::Attr { name: LAYER_ATTR.into(), value: AttrValue::Static(layer.to_string()) });
                }
            }
            Node::Element(e) => stamp_layer(&mut e.children, layer),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    stamp_layer(body, layer);
                }
                if let Some(body) = els {
                    stamp_layer(body, layer);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => stamp_layer(body, layer),
            Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } => {}
        }
    }
}

fn first_slot(nodes: &[Node]) -> Option<usize> {
    let mut slots = Vec::new();
    slot_positions_into(nodes, &mut slots);
    slots.into_iter().next()
}

fn slot_positions(nodes: &[Node]) -> Vec<usize> {
    let mut slots = Vec::new();
    slot_positions_into(nodes, &mut slots);
    slots
}

fn slot_positions_into(nodes: &[Node], out: &mut Vec<usize>) {
    for n in nodes {
        match n {
            Node::Slot { pos } => out.push(*pos),
            Node::Element(e) => slot_positions_into(&e.children, out),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    slot_positions_into(body, out);
                }
                if let Some(body) = els {
                    slot_positions_into(body, out);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => slot_positions_into(body, out),
            Node::Text(_) | Node::Expr { .. } => {}
        }
    }
}

fn fill_slot(nodes: &mut Vec<Node>, child: &mut Option<Vec<Node>>) -> bool {
    let mut i = 0;
    while i < nodes.len() {
        if matches!(nodes[i], Node::Slot { .. }) {
            let kids = child.take().unwrap();
            let mut rest = nodes.split_off(i);
            rest.remove(0);
            nodes.extend(kids);
            nodes.extend(rest);
            return true;
        }
        let hit = match &mut nodes[i] {
            Node::Element(e) => fill_slot(&mut e.children, child),
            Node::If { branches, els, .. } => {
                let mut hit = false;
                for (_, body) in branches {
                    if fill_slot(body, child) {
                        hit = true;
                        break;
                    }
                }
                if !hit {
                    if let Some(body) = els {
                        hit = fill_slot(body, child);
                    }
                }
                hit
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => fill_slot(body, child),
            _ => false,
        };
        if hit {
            return true;
        }
        i += 1;
    }
    false
}

fn renumber(nodes: &mut [Node], next: &mut usize) {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Slot { .. } => {}
            Node::Use { id, children, .. } => {
                *next += 1;
                *id = *next;
                renumber(children, next);
            }
            Node::Expr { id, .. } => {
                *next += 1;
                *id = *next;
            }
            Node::Element(e) => {
                *next += 1;
                e.id = *next;
                renumber(&mut e.children, next);
            }
            Node::If { id, branches, els, .. } => {
                *next += 1;
                *id = *next;
                for (_, body) in branches {
                    renumber(body, next);
                }
                if let Some(body) = els {
                    renumber(body, next);
                }
            }
            Node::Each { id, body, .. } | Node::Source { id, body, .. } => {
                *next += 1;
                *id = *next;
                renumber(body, next);
            }
        }
    }
}

fn shift_nodes(nodes: &mut [Node], delta: usize) {
    if delta == 0 {
        return;
    }
    for n in nodes {
        match n {
            Node::Text(_) => {}
            Node::Slot { pos } => *pos += delta,
            Node::Use { children, pos, attrs, .. } => {
                *pos += delta;
                for a in attrs {
                    match &mut a.value {
                        AttrValue::Handler { pos, .. } => *pos += delta,
                        AttrValue::Parts(parts) => {
                            for p in parts {
                                if let Part::Expr(e) = p {
                                    shift_expr(e, delta);
                                }
                            }
                        }
                        AttrValue::Bare | AttrValue::Static(_) | AttrValue::Object { .. } => {}
                    }
                }
                shift_nodes(children, delta);
            }
            Node::Expr { expr, .. } => shift_expr(expr, delta),
            Node::Element(e) => {
                e.pos += delta;
                for a in &mut e.attrs {
                    match &mut a.value {
                        AttrValue::Handler { pos, .. } => *pos += delta,
                        AttrValue::Parts(parts) => {
                            for p in parts {
                                if let Part::Expr(e) = p {
                                    shift_expr(e, delta);
                                }
                            }
                        }
                        AttrValue::Bare | AttrValue::Static(_) | AttrValue::Object { .. } => {}
                    }
                }
                shift_nodes(&mut e.children, delta);
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    shift_expr(cond, delta);
                    shift_nodes(body, delta);
                }
                if let Some(body) = els {
                    shift_nodes(body, delta);
                }
            }
            Node::Each { expr, body, pos, .. } => {
                shift_expr(expr, delta);
                *pos += delta;
                shift_nodes(body, delta);
            }
            Node::Source { body, pos, args, .. } => {
                *pos += delta;
                for (_, e) in args {
                    shift_expr(e, delta);
                }
                shift_nodes(body, delta);
            }
        }
    }
}

fn shift_expr(e: &mut Expr, delta: usize) {
    match e {
        Expr::Path { pos, .. } => *pos += delta,
        Expr::Not(inner) => shift_expr(inner, delta),
        Expr::Bin(_, a, b) => {
            shift_expr(a, delta);
            shift_expr(b, delta);
        }
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null => {}
    }
}
