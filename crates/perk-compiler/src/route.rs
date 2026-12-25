//! Filesystem routes.
//!
//! `layout.perk` is not a URL. It wraps every page in its directory, and nested
//! folders nest layouts, outermost first. A path may contain any number of
//! `[param]` segments: `work/[slug]/chapter/[id].perk` is
//! `/work/{slug}/chapter/{id}`. `[[slug]]` is optional and `[...slug]` matches
//! the rest of the path. Each parameter is a string on the page, and an
//! argument to every source the page loads. A missing optional segment is `""`.
//!
//! A `.md` file is a page too. Its front matter is the `page` record and its
//! body is HTML in the layout's `<slot />`. `pages` is the other Markdown
//! files in the same directory.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::Diag;
use crate::component::{self, CompImport, Set};
use crate::expr::Expr;
use crate::markdown::{self, CatalogEntry, Scope};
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
    /// The dynamic segments' names, in path order. Includes optional and rest.
    pub params: Vec<String>,
    /// Names of `[param]` segments that may be absent (`[[param]]`).
    pub optional: Vec<String>,
    pub page: PageFile,
    /// Web pages stay the HTML route. Native screens share the path and are
    /// not served as documents.
    pub client: Client,
    /// Selected layout sources after applying group resets, outermost first.
    pub layouts: Vec<String>,
    /// One stylesheet per layout that has CSS, outermost first: the
    /// layout's own `<style>` plus those of the components it imports.
    /// `(name, css)`; every page under the layout links the same file.
    pub layout_css: Vec<(String, String)>,
    /// `src/routes/404.perk`: the page for paths that match nothing. Not a route.
    pub not_found: bool,
    /// `src/routes/error.perk`: the page for HTML errors other than 404. Not a route.
    pub error_page: bool,
    /// Set when this page's directory contains a Markdown file.
    pub markdown: Option<Scope>,
}

pub struct Prepared {
    pub assets: crate::assets::Pipeline,
    pub pages: Vec<PreparedPage>,
    pub spans: Vec<Span>,
    /// Component files this build read. Used to rebuild when one changes.
    pub component_files: Vec<PathBuf>,
    /// Every Markdown page, directory by directory, each directory in `order`.
    pub catalog: Vec<CatalogEntry>,
    /// Samples reported by the Markdown renderer.
    pub samples: usize,
}

struct Parsed {
    rel: PathBuf,
    display: String,
    src: String,
    page: PageFile,
    /// Public pattern for a page. Empty when the path failed to classify.
    /// A rest segment is `{*name}`. An optional segment is `{name}`.
    pattern: String,
    params: Vec<Param>,
    client: Client,
    /// `account.perk` for both `account.perk` and `account.native.perk`.
    route_rel: PathBuf,
    layout: bool,
    classified: bool,
    source_names: Vec<String>,
    state_names: Vec<String>,
    providers: crate::component_features::Names,
    /// Component imports in this file, resolved to absolute paths.
    component_imports: Vec<CompImport>,
    /// `$state` for the second and later uses of a component on this page.
    instance_prelude: String,
    /// Set for a `.md` page.
    md: Option<MdFile>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParamKind {
    /// `[name]`: one segment.
    Dynamic,
    /// `[[name]]`: one segment, or absent.
    Optional,
    /// `[...name]`: the rest of the path, and it is the last segment.
    Rest,
}

#[derive(Clone)]
struct Param {
    name: String,
    kind: ParamKind,
}

struct MdFile {
    fields: BTreeMap<String, String>,
    order: i32,
    headings: Vec<markdown::Heading>,
    search: Vec<markdown::SearchChunk>,
    samples: usize,
}

pub fn prepare(routes_dir: &Path, css_scope: bool, render_markdown: markdown::RenderFn) -> Result<Prepared, String> {
    let mut rels = Vec::new();
    collect(routes_dir, routes_dir, &mut rels).map_err(|e| format!("reading {}: {e}", routes_dir.display()))?;
    rels.sort();
    prepare_files(routes_dir, css_scope, render_markdown, rels, None)
}

pub(crate) fn prepare_files(routes_dir: &Path, css_scope: bool, render_markdown: markdown::RenderFn, rels: Vec<PathBuf>, buffers: Option<&crate::tooling::Buffers>) -> Result<Prepared, String> {

    let mut errors = String::new();
    let mut assets = crate::assets::Pipeline::new(buffers.is_some());
    let mut parsed = Vec::new();
    for rel in rels {
        let path = routes_dir.join(&rel);
        let src = match crate::tooling::read(buffers, &path) {
            Ok(s) => s,
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        let display = rel.display().to_string();
        if rel.extension().is_some_and(|x| x == "md") {
            match load_markdown(&rel, &display, &src, render_markdown) {
                Ok(loaded) => parsed.push(loaded),
                Err(msg) => errors.push_str(&msg),
            }
            continue;
        }
        let mut page = match parse::parse_file(&rel, &src) {
            Ok(p) => p,
            Err(d) => {
                errors.push_str(&d.render(&format!("src/routes/{display}"), &src));
                continue;
            }
        };
        if let Err(d) = assets.lower(routes_dir, &path, &mut page) {
            errors.push_str(&d.render(&format!("src/routes/{display}"), &src));
            continue;
        }
        let client = if native::is_native_file(&rel) { Client::Native } else { Client::Web };
        let route_rel = native::route_rel(&rel);
        let (pattern, params, classified) = match route_pattern(&route_rel) {
            Ok((pattern, params)) => (pattern, params, true),
            Err(d) => {
                errors.push_str(&d.render(&format!("src/routes/{display}"), &src));
                (String::new(), Vec::new(), false)
            }
        };
        parsed.push(Parsed { rel, display, src, page, pattern, params, client, route_rel, layout: false, classified, source_names: Vec::new(), state_names: Vec::new(), providers: Default::default(), component_imports: Vec::new(), instance_prelude: String::new(), md: None });
    }
    for f in &mut parsed {
        if f.client == Client::Web {
            match crate::component_features::contexts(&mut f.page.script, false) {
                Ok(providers) => f.providers = providers,
                Err(d) => errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src)),
            }
        }
        let Some((src, pos)) = &f.page.script else {
            continue;
        };
        let parse_script = if f.client == Client::Native { script::parse_native } else { script::parse };
        match parse_script(src, *pos) {
            Ok(s) => {
                f.source_names = s.sources;
                f.state_names = s.state.into_iter().map(|(n, _)| n).collect();
                for state in f.providers.values() {
                    if !f.state_names.contains(state) {
                        let d = Diag::new(*pos, format!("setContext needs a $state variable declared here, found `{state}`"));
                        errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
                    }
                }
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
    let mut components = component::load_with_assets(routes_dir, &roots, &mut errors, buffers, &mut assets);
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
        } else if f.client == Client::Web && f.route_rel.file_name().is_some_and(|n| n == "error.perk") {
            if f.page.prerender == Some(true) {
                let d = Diag::new(0, "`error.perk` is rendered when an error happens").help("remove `export const prerender`");
                errors.push_str(&d.render(&format!("src/routes/{}", f.display), &f.src));
            }
        }
    }

    let mut patterns: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, f) in parsed.iter().enumerate() {
        if f.layout || !f.classified || f.rel == Path::new("404.perk") || f.rel.ends_with("error.perk") {
            continue;
        }
        // An optional segment is also the path with that segment removed,
        // so `blog/[[slug]].perk` clashes with `blog/index.perk`.
        for concrete in expand_patterns(&f.pattern, &f.params) {
            let key = shape_key(&concrete, f.client);
            let owners = patterns.entry(key).or_default();
            // Adjacent optional parameters can yield the same shape for a single page.
            if owners.last() != Some(&i) { owners.push(i); }
        }
    }
    for (pattern, idxs) in &patterns {
        if idxs.len() > 1 {
            let names: Vec<&str> = idxs.iter().map(|i| parsed[*i].display.as_str()).collect();
            let f = &parsed[idxs[1]];
            let shown = expand_patterns(&f.pattern, &f.params).into_iter()
                .find(|p| shape_key(p, f.client) == *pattern).unwrap();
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
    inline_components(&mut components, css_scope, &mut buf, &mut spans, &mut errors);
    if errors.is_empty() {
        for f in &mut parsed {
            let mut diags = Vec::new();
            f.instance_prelude = components.expand(&mut f.page.nodes, &f.component_imports, &f.state_names, &mut diags);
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
    let dirs = markdown_dirs(&parsed);
    let mut catalog = Vec::new();
    let mut samples = 0usize;
    for ids in dirs.values() {
        for &i in ids {
            let f = &parsed[i];
            let md = f.md.as_ref().unwrap();
            samples += md.samples;
            catalog.push(catalog_entry(f, md));
        }
    }
    for f in &parsed {
        if f.layout || !f.classified {
            continue;
        }
        let pattern = f.pattern.clone();
        let error_page = f.client == Client::Web && f.route_rel.ends_with("error.perk");
        let names: Vec<String> = if error_page {
            let mut names = vec!["status".to_owned(), "message".to_owned()];
            for p in &f.params {
                if !names.contains(&p.name) { names.push(p.name.clone()); }
            }
            names
        } else {
            f.params.iter().map(|p| p.name.clone()).collect()
        };
        let optional: Vec<String> = f.params.iter().filter(|p| p.kind == ParamKind::Optional).map(|p| p.name.clone()).collect();
        let chain = layout_chain(&parsed, &f.route_rel, f.client);
        let layouts: Vec<&Parsed> = chain.iter().map(|n| &parsed[*n]).collect();
        let dir = f.route_rel.parent().unwrap_or(Path::new("")).to_path_buf();
        let markdown = if f.client == Client::Web { dirs.get(&dir).map(|ids| scope_for(&parsed, ids, f)) } else { None };
        if let Err(msg) = check_state(&layouts, f, &components, markdown.is_some()) {
            errors.push_str(&msg);
            continue;
        }
        let (page, layout_css) = match compose(&layouts, f, &components, f.client, &mut buf, &mut spans) {
            Ok(result) => result,
            Err(msg) => { errors.push_str(&msg); continue; }
        };
        let layouts = layouts.iter().map(|l| l.rel.to_string_lossy().replace('\\', "/")).collect();
        let not_found = f.route_rel == Path::new("404.perk");
        if f.client == Client::Native {
            pages.push(PreparedPage { display: f.display.clone(), rel: f.rel.clone(), pattern, params: names, optional, page, client: f.client, layouts, layout_css, not_found, error_page, markdown: None });
        } else {
            pages.push(PreparedPage { display: f.display.clone(), rel: f.rel.clone(), pattern, params: names, optional, page, client: f.client, layouts, layout_css, not_found, error_page, markdown });
        }
    }
    if buffers.is_none() && errors.is_empty() {
        errors.push_str(&check_links(&pages, &spans));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(Prepared { pages, spans, component_files, catalog, samples, assets })
}

/// Use the same mapping when opening a standalone component in the editor.
pub(crate) fn inline_components(components: &mut Set, css_scope: bool, buf: &mut String, spans: &mut Vec<Span>, errors: &mut String) {
    for comp in components.by_path.values_mut() {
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
            errors.push_str(&render_diag(spans, &d));
        }
    }
}

pub fn render_diag(spans: &[Span], d: &Diag) -> String {
    if let Some(s) = spans.iter().find(|s| d.pos >= s.base && d.pos < s.base + s.src.len()) {
        let mut d = d.clone();
        d.pos -= s.base;
        return d.render(&s.display, &s.src);
    }
    d.render("src/routes/(composed)", "")
}

fn load_markdown(rel: &Path, display: &str, src: &str, render: markdown::RenderFn) -> Result<Parsed, String> {
    let label = format!("src/routes/{display}");
    let matter = match markdown::front_matter(src) {
        Ok(m) => m,
        Err(e) => return Err(format!("error: {label}: {e}\n")),
    };
    let (pattern, params) = match route_pattern(rel) {
        Ok(x) => x,
        Err(d) => return Err(d.render(&label, src)),
    };
    if !params.is_empty() {
        let d = Diag::new(0, "a markdown file is a static page").help("a `[param]` segment is not a markdown route; write one file per page");
        return Err(d.render(&label, src));
    }
    let rendered = match render(&matter.body, rel) {
        Ok(r) => r,
        Err(e) => return Err(if e.ends_with('\n') { format!("error: {label}: {e}") } else { format!("error: {label}: {e}\n") }),
    };
    Ok(Parsed {
        rel: rel.to_path_buf(),
        display: display.to_owned(),
        src: src.to_owned(),
        page: PageFile { nodes: vec![Node::Html(rendered.html)], ..PageFile::default() },
        pattern,
        params,
        client: Client::Web,
        route_rel: rel.to_path_buf(),
        layout: false,
        classified: true,
        source_names: Vec::new(),
        state_names: Vec::new(),
        providers: Default::default(),
        component_imports: Vec::new(),
        instance_prelude: String::new(),
        md: Some(MdFile { fields: matter.fields, order: matter.order, headings: rendered.headings, search: rendered.search, samples: rendered.samples }),
    })
}

/// Markdown files in each directory, sorted by `order`, then title.
fn markdown_dirs(parsed: &[Parsed]) -> BTreeMap<PathBuf, Vec<usize>> {
    let mut dirs: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    for (i, f) in parsed.iter().enumerate() {
        if f.md.is_some() && f.classified {
            let dir = f.route_rel.parent().unwrap_or(Path::new("")).to_path_buf();
            dirs.entry(dir).or_default().push(i);
        }
    }
    for ids in dirs.values_mut() {
        ids.sort_by(|&a, &b| {
            let fa = parsed[a].md.as_ref().unwrap();
            let fb = parsed[b].md.as_ref().unwrap();
            let ta = fa.fields.get("title").map(String::as_str).unwrap_or("");
            let tb = fb.fields.get("title").map(String::as_str).unwrap_or("");
            (fa.order, ta).cmp(&(fb.order, tb)).then(parsed[a].rel.cmp(&parsed[b].rel))
        });
    }
    dirs
}

fn catalog_entry(f: &Parsed, md: &MdFile) -> CatalogEntry {
    let get = |k: &str| md.fields.get(k).cloned().unwrap_or_default();
    CatalogEntry {
        url: page_url(&f.pattern),
        slug: f.rel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        title: get("title"),
        description: get("description"),
        section: get("section"),
        order: md.order,
        level: get("level"),
        duration: get("duration"),
        source: format!("src/routes/{}", f.rel.display()),
        headings: md.headings.clone(),
        search: md.search.clone(),
    }
}

fn page_url(pattern: &str) -> String {
    if pattern == "/" { "/".into() } else { format!("{pattern}/") }
}

fn matter_keys(parsed: &[Parsed], ids: &[usize]) -> Vec<String> {
    let reserved = |k: &str| markdown::PAGE_DERIVED.contains(&k) || markdown::ITEM_DERIVED.contains(&k);
    let mut keys = BTreeSet::new();
    for &i in ids {
        for k in parsed[i].md.as_ref().unwrap().fields.keys() {
            if markdown::is_ident(k) && !reserved(k) {
                keys.insert(k.clone());
            }
        }
    }
    keys.into_iter().collect()
}

fn put(fields: &mut Vec<markdown::Field>, name: &str, value: impl AsRef<str>) {
    fields.push(markdown::Field { name: name.to_owned(), value: value.as_ref().to_owned() });
}

fn shared_fields(keys: &[String], matter: Option<&BTreeMap<String, String>>) -> Vec<markdown::Field> {
    let mut fields = Vec::new();
    for k in keys {
        let v = matter.and_then(|m| m.get(k)).cloned().unwrap_or_default();
        put(&mut fields, k, v);
    }
    fields
}

fn located(f: &Parsed, n: usize) -> (String, String, String, String) {
    let slug = f.rel.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (page_url(&f.pattern), slug, format!("src/routes/{}", f.rel.display()), format!("{:02}", n + 1))
}

fn item_fields(keys: &[String], f: &Parsed, n: usize, current: &str) -> Vec<markdown::Field> {
    let md = f.md.as_ref().unwrap();
    let mut fields = shared_fields(keys, Some(&md.fields));
    let (url, slug, source, num) = located(f, n);
    put(&mut fields, "url", url);
    put(&mut fields, "slug", slug);
    put(&mut fields, "source", source);
    put(&mut fields, "num", num);
    put(&mut fields, "current", current);
    fields
}

fn scope_for(parsed: &[Parsed], ids: &[usize], page: &Parsed) -> Scope {
    let keys = matter_keys(parsed, ids);
    let pos = ids.iter().position(|&i| parsed[i].rel == page.rel);
    let pages = ids
        .iter()
        .enumerate()
        .map(|(n, &i)| markdown::Item { fields: item_fields(&keys, &parsed[i], n, if pos == Some(n) { "page" } else { "" }) })
        .collect();
    let (item, headings) = if let Some(n) = pos {
        let f = &parsed[ids[n]];
        let md = f.md.as_ref().unwrap();
        let mut fields = shared_fields(&keys, Some(&md.fields));
        let (url, slug, source, num) = located(f, n);
        put(&mut fields, "url", url);
        put(&mut fields, "slug", slug);
        put(&mut fields, "source", source);
        put(&mut fields, "num", num);
        let prev = n.checked_sub(1).map(|j| &parsed[ids[j]]);
        let next = ids.get(n + 1).map(|&j| &parsed[j]);
        let link = |p: Option<&Parsed>| p.map(|p| (page_url(&p.pattern), p.md.as_ref().unwrap().fields.get("title").cloned().unwrap_or_default())).unwrap_or_default();
        let (prev_url, prev_title) = link(prev);
        let (next_url, next_title) = link(next);
        put(&mut fields, "prevUrl", prev_url);
        put(&mut fields, "prevTitle", prev_title);
        put(&mut fields, "nextUrl", next_url);
        put(&mut fields, "nextTitle", next_title);
        (markdown::Item { fields }, md.headings.clone())
    } else {
        let mut fields = shared_fields(&keys, None);
        for name in markdown::PAGE_DERIVED {
            put(&mut fields, name, "");
        }
        (markdown::Item { fields }, Vec::new())
    };
    Scope { page: item, headings, pages }
}

/// Resolve one screen without compiling unrelated pages or running an app build.
pub(crate) fn native_match(root: &Path, path: &str) -> Result<(PathBuf, BTreeMap<String,String>),String> {
    let mut files = Vec::new();
    collect(root, root, &mut files).map_err(|e|e.to_string())?;
    files.into_iter().filter(|f| native::is_native_file(f) && !f.ends_with("layout.native.perk"))
        .filter_map(|f| {
            let (pattern,params) = route_pattern(&native::route_rel(&f)).ok()?;
            let optional: Vec<_> = params.iter().filter(|p| p.kind == ParamKind::Optional).map(|p|p.name.as_str()).collect();
            let (score,pairs) = perk_config::routing::match_path(&pattern,&optional,path)?;
            let mut args:BTreeMap<_,_> = pairs.into_iter().collect();
            for key in optional {args.entry(key.to_string()).or_default();}
            Some((score,(f,args)))
        }).max_by_key(|(score,_)|score.clone()).map(|(_,v)|v)
        .ok_or_else(||format!("no native screen matches {path}"))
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
        } else if p.extension().is_some_and(|x| x == "perk" || x == "md") {
            out.push(p.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    Ok(())
}

fn shape_key(concrete: &str, client: Client) -> String {
    let shape = concrete.split('/').map(|part| {
        if part.starts_with("{*") { "{*}" }
        else if part.starts_with('{') { part.split_once('=').map_or("{}", |(_, kind)| kind) }
        else { part }
    }).collect::<Vec<_>>().join("/");
    format!("{}:{shape}", client.as_str())
}

fn group(name: &str) -> bool {
    name.strip_prefix('(').and_then(|n| n.strip_suffix(')')).is_some_and(|n|
        !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
}

fn route_pattern(rel: &Path) -> Result<(String, Vec<Param>), Diag> {
    let mut segs = stem_segs(rel);
    if let Some((stem, reset)) = segs.last().and_then(|s| s.split_once('@')) {
        if stem.is_empty() || stem == "layout" || (!reset.is_empty() && (!group(reset) || !segs[..segs.len()-1].iter().any(|dir| dir == reset))) {
            return Err(Diag::new(0, "a layout reset needs a page name and an ancestor group").help("use page@.perk or page@(group).perk"));
        }
        let stem = stem.to_string();
        *segs.last_mut().unwrap() = stem;
    }
    let mut params = Vec::new();
    let mut parts = Vec::new();
    let mut seen_rest = false;
    for (i, seg) in segs.iter().enumerate() {
        if i + 1 < segs.len() && (seg.starts_with('(') || seg.ends_with(')')) {
            if !group(seg) {
                return Err(Diag::new(0, format!("invalid route group `{seg}`")));
            }
            continue;
        }
        if i + 1 == segs.len() && seg == "index" {
            continue;
        }
        if seen_rest {
            return Err(Diag::new(0, "a rest parameter has to be the last segment").help("`[...slug]` matches the rest of the path, so nothing can follow it"));
        }
        if let Some(param) = dynamic_name(seg)? {
            if params.iter().any(|p: &Param| p.name == param.name) {
                return Err(Diag::new(0, format!("`{}` is already a parameter on this route", param.name)).help("each `[param]` needs its own name"));
            }
            if param.kind == ParamKind::Rest {
                seen_rest = true;
                parts.push(format!("{{*{}}}", param.name));
            } else {
                parts.push(format!("{{{}}}", seg.trim_matches(['[', ']'])));
            }
            params.push(param);
            if params.iter().filter(|p| p.kind == ParamKind::Optional).count() > 8 {
                return Err(Diag::new(0, "a route can have at most eight optional segments"));
            }
        } else {
            parts.push(seg.clone());
        }
    }
    let pattern = if parts.is_empty() { "/".to_owned() } else { format!("/{}", parts.join("/")) };
    Ok((pattern, params))
}

/// Every URL this pattern answers. An optional segment contributes the path
/// with that segment removed.
fn expand_patterns(pattern: &str, params: &[Param]) -> Vec<String> {
    let optional: Vec<&str> = params.iter().filter(|p| p.kind == ParamKind::Optional).map(|p| p.name.as_str()).collect();
    perk_config::routing::expand_optional(pattern, &optional)
}

fn stem_segs(rel: &Path) -> Vec<String> {
    rel.with_extension("").components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()
}

/// `Some` for a dynamic segment, `None` for a static one.
fn dynamic_name(seg: &str) -> Result<Option<Param>, Diag> {
    if seg.starts_with("[[") && seg.ends_with("]]") && seg.len() >= 4 {
        let name = &seg[2..seg.len() - 2];
        if name.starts_with("...") {
            return Err(Diag::new(0, format!("`{seg}` is not a parameter")).help("an optional segment is `[[slug]]`. A rest parameter is `[...slug]`"));
        }
        let name = matched_name(name)?;
        return Ok(Some(Param { name: name.to_owned(), kind: ParamKind::Optional }));
    }
    if seg.starts_with("[...") && seg.ends_with(']') && seg.len() >= 6 {
        let name = &seg[4..seg.len() - 1];
        param_name(name)?;
        return Ok(Some(Param { name: name.to_owned(), kind: ParamKind::Rest }));
    }
    if let Some(name) = seg.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let name = matched_name(name)?;
        return Ok(Some(Param { name: name.to_owned(), kind: ParamKind::Dynamic }));
    }
    if seg.contains('[') || seg.contains(']') {
        return Err(Diag::new(0, format!("`{seg}` is not a valid route segment")));
    }
    Ok(None)
}

fn matched_name(segment: &str) -> Result<&str, Diag> {
    let name = match segment.split_once('=') {
        Some((name, "int" | "alpha" | "uuid")) => name,
        Some((_, kind)) => return Err(Diag::new(0, format!("unknown parameter matcher `{kind}`")).help("choose int, alpha or uuid")),
        None => segment,
    };
    param_name(name)?;
    Ok(name)
}

fn param_name(name: &str) -> Result<(), Diag> {
    if is_param_name(name) {
        Ok(())
    } else {
        Err(Diag::new(0, format!("`[{name}]` is not a valid parameter name")).help("use a Rust identifier: letters, digits and `_`. `self`, `super`, `crate` and `Self` are not allowed"))
    }
}

fn is_param_name(name: &str) -> bool {
    if matches!(name, "self" | "super" | "crate" | "Self") {
        return false;
    }
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn check_layout(f: &Parsed) -> Result<(), Diag> {
    if let Some(pos) = named_slot_pos(&f.page.nodes) {
        return Err(Diag::new(pos, "a layout's `<slot>` has no name").help("named slots are for components; write `<slot />` once"));
    }
    match path_slots(&f.page.nodes) {
        Err(pos) => Err(Diag::new(pos, "a layout can have only one `<slot>`")),
        Ok(0) => Err(Diag::new(0, "`layout.perk` needs a `<slot>` where the page is rendered").help("write `<slot />` once; the pages in this folder are rendered there")),
        Ok(_) => Ok(()),
    }
}

/// How many `<slot>`s one render path can reach. Branches of `{#if}` are
/// alternatives, so a slot in each branch is one slot. Two slots that can
/// both render are an error at the second one's position.
fn path_slots(nodes: &[Node]) -> Result<usize, usize> {
    let mut count = 0;
    for n in nodes {
        let add = match n {
            Node::Slot { pos, .. } => {
                if count >= 1 {
                    return Err(*pos);
                }
                1
            }
            Node::Element(e) => path_slots(&e.children)?,
            Node::If { branches, els, .. } => {
                let mut max = 0;
                for (_, body) in branches {
                    max = max.max(path_slots(body)?);
                }
                if let Some(body) = els {
                    max = max.max(path_slots(body)?);
                }
                max
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => path_slots(body)?,
            _ => 0,
        };
        if count + add > 1 {
            return Err(first_slot_pos(n).unwrap_or(0));
        }
        count += add;
    }
    Ok(count)
}

fn first_slot_pos(n: &Node) -> Option<usize> {
    match n {
        Node::Slot { pos, .. } => Some(*pos),
        Node::Element(e) => e.children.iter().find_map(first_slot_pos),
        Node::If { branches, els, .. } => branches.iter().find_map(|(_, body)| body.iter().find_map(first_slot_pos)).or_else(|| els.as_ref().and_then(|body| body.iter().find_map(first_slot_pos))),
        Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => body.iter().find_map(first_slot_pos),
        _ => None,
    }
}

fn check_state(layouts: &[&Parsed], page: &Parsed, components: &Set, markdown: bool) -> Result<(), String> {
    if markdown {
        if let Some(name) = page.params.iter().find(|p| p.name == "page" || p.name == "pages").map(|p| p.name.as_str()) {
            let d = Diag::new(0, format!("`{name}` is the markdown page record, so it cannot also be a route parameter")).help("rename the `[param]` segment");
            return Err(d.render(&format!("src/routes/{}", page.display), &page.src));
        }
        for f in layouts.iter().copied().chain(std::iter::once(page)) {
            for name in ["page", "pages"] {
                if !f.state_names.iter().any(|n| n == name) {
                    continue;
                }
                let pos = f.page.script.as_ref().and_then(|(src, base)| src.find(&format!("let {name}")).map(|i| base + i)).unwrap_or(0);
                let d = Diag::new(pos, format!("`$state` `{name}` is the markdown page record")).help("this directory has a `.md` page, which provides `page` and `pages`");
                return Err(d.render(&format!("src/routes/{}", f.display), &f.src));
            }
        }
    }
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
                if page.params.iter().any(|p| p.name == *name) {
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
                if f.client == Client::Native { continue; }
                for name in &nested.state {
                    if let Some(prev) = seen.get(name) {
                        let pos = nested.src.find(&format!("let {name}")).unwrap_or(0);
                        let d = Diag::new(pos, format!("`$state` `{name}` is already declared in `{prev}`"));
                        return Err(d.render(&nested.display, &nested.src));
                    }
                    if page.params.iter().any(|p| p.name == *name) {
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
    if let Some((_, target)) = page.file_stem().and_then(|n| n.to_str()).and_then(|s| s.split_once('@')) {
        if target.is_empty() { return Vec::new(); }
        if let Some(i) = dirs.iter().rposition(|d| d.ends_with(target)) {
            dirs.truncate(i + 1);
        }
    }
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

fn link_matches(page: &PreparedPage, href: &str) -> bool {
    expand_optional(&page.pattern, &page.optional).iter().any(|pattern| native::matches_route(pattern, href))
}

/// Paths an optional pattern also answers, with those segments removed.
fn expand_optional(pattern: &str, optional: &[String]) -> Vec<String> {
    let names: Vec<&str> = optional.iter().map(String::as_str).collect();
    perk_config::routing::expand_optional(pattern, &names)
}

/// A static link to a route the other client has and this one does not.
fn check_links(pages: &[PreparedPage], spans: &[Span]) -> String {
    let routes: Vec<&PreparedPage> = pages.iter().filter(|p| !p.not_found && !p.error_page).collect();
    let mut errors = String::new();
    for page in &routes {
        for (href, pos) in native::static_hrefs(&page.page.nodes) {
            let here = routes.iter().any(|p| p.client == page.client && link_matches(p, &href));
            let other = routes.iter().any(|p| p.client != page.client && link_matches(p, &href));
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

fn compose(layouts: &[&Parsed], page: &Parsed, components: &Set, client: Client, buf: &mut String, spans: &mut Vec<Span>) -> Result<(PageFile, Vec<(String, String)>), String> {
    let mut env = crate::component_features::Names::new();
    let mut claimed = BTreeSet::new();
    let mut node_layers = Vec::new();
    let mut preludes = Vec::new();
    for f in layouts.iter().copied().chain(std::iter::once(page)) {
        let mut tree = f.page.nodes.clone();
        env.extend(f.providers.clone());
        if !f.component_imports.is_empty() {
            crate::component_features::connect(&mut tree,&env)
                .map_err(|msg| Diag::new(0,msg).render(&format!("src/routes/{}", f.display), &f.src))?;
        }
        let prelude = component::disambiguate(&mut tree, &f.instance_prelude, &f.component_imports, components, &mut claimed, &f.state_names);
        node_layers.push(tree);
        preludes.push(prelude);
    }
    let mut nodes = node_layers.pop().unwrap_or_default();
    let page_prelude = preludes.pop().unwrap_or_default();
    stamp_layer(&mut nodes, layouts.len());
    for (depth, mut tree) in node_layers.into_iter().enumerate().rev() {
        stamp_layer(&mut tree, depth);
        let child = std::mem::take(&mut nodes);
        fill_slot(&mut tree, &child);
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
                    if client == Client::Web && let Some(style) = &nested.style {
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
    let layer_prelude = preludes.iter().chain(std::iter::once(&page_prelude));
    for (f, prelude) in layouts.iter().copied().chain(std::iter::once(page)).zip(layer_prelude) {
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
            // Component tags are already inlined. Leaving the import lines in
            // would make a layout and its page fail when both import one name.
            let src = crate::script::without_components(src);
            if !src.trim().is_empty() {
                merged.push_str(&src);
                if !src.ends_with('\n') {
                    merged.push('\n');
                }
            }
        }
        if !prelude.trim().is_empty() {
            merged.push_str(prelude);
            if !prelude.ends_with('\n') {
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
        trailing_slash: page.page.trailing_slash.or_else(|| layouts.iter().rev().find_map(|l| l.page.trailing_slash)),
        navigate: page.page.navigate.or_else(|| layouts.iter().rev().find_map(|l| l.page.navigate)),
    };
    Ok((file, layout_css))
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
                    e.attrs.push(parse::Attr { pos: e.pos, name: LAYER_ATTR.into(), value: AttrValue::Static(layer.to_string()) });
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
            Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } | Node::Html(_) => {}
        }
    }
}

fn first_slot(nodes: &[Node]) -> Option<usize> {
    let mut slots = Vec::new();
    slot_positions_into(nodes, &mut slots);
    slots.into_iter().next()
}

fn slot_positions_into(nodes: &[Node], out: &mut Vec<usize>) {
    for n in nodes {
        match n {
            Node::Slot { pos, .. } => out.push(*pos),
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
            Node::Text(_) | Node::Expr { .. } | Node::Html(_) => {}
        }
    }
}

fn named_slot_pos(nodes: &[Node]) -> Option<usize> {
    for n in nodes {
        match n {
            Node::Slot { name: Some(_), pos } => return Some(*pos),
            Node::Element(e) => {
                if let Some(p) = named_slot_pos(&e.children) {
                    return Some(p);
                }
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    if let Some(p) = named_slot_pos(body) {
                        return Some(p);
                    }
                }
                if let Some(body) = els {
                    if let Some(p) = named_slot_pos(body) {
                        return Some(p);
                    }
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => {
                if let Some(p) = named_slot_pos(body) {
                    return Some(p);
                }
            }
            _ => {}
        }
    }
    None
}

fn fill_slot(nodes: &mut Vec<Node>, child: &[Node]) {
    let mut i = 0;
    while i < nodes.len() {
        if matches!(nodes[i], Node::Slot { name: None, .. }) {
            let kids = child.to_vec();
            let n = kids.len();
            let mut rest = nodes.split_off(i);
            rest.remove(0);
            nodes.extend(kids);
            nodes.extend(rest);
            i += n;
            continue;
        }
        match &mut nodes[i] {
            Node::Element(e) => fill_slot(&mut e.children, child),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    fill_slot(body, child);
                }
                if let Some(body) = els {
                    fill_slot(body, child);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => fill_slot(body, child),
            _ => {}
        }
        i += 1;
    }
}

pub(crate) fn renumber(nodes: &mut [Node], next: &mut usize) {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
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
            Node::Text(_) | Node::Html(_) => {}
            Node::Slot { pos, .. } => *pos += delta,
            Node::Use { children, pos, attrs, .. } => {
                *pos += delta;
                for a in attrs {
                    a.pos += delta;
                    match &mut a.value {
                        AttrValue::Handler { pos, .. } => *pos += delta,
                        AttrValue::Parts(parts) => {
                            for p in parts {
                                if let Part::Expr(e) = p {
                                    shift_expr(e, delta);
                                }
                            }
                        }
                        AttrValue::Object { entries } => entries.iter_mut().for_each(|(_, e)| shift_expr(e, delta)),
                        AttrValue::Bare | AttrValue::Static(_) => {}
                    }
                }
                shift_nodes(children, delta);
            }
            Node::Expr { expr, .. } => shift_expr(expr, delta),
            Node::Element(e) => {
                e.pos += delta;
                for a in &mut e.attrs {
                    a.pos += delta;
                    match &mut a.value {
                        AttrValue::Handler { pos, .. } => *pos += delta,
                        AttrValue::Parts(parts) => {
                            for p in parts {
                                if let Part::Expr(e) = p {
                                    shift_expr(e, delta);
                                }
                            }
                        }
                        AttrValue::Object { entries } => entries.iter_mut().for_each(|(_, e)| shift_expr(e, delta)),
                        AttrValue::Bare | AttrValue::Static(_) => {}
                    }
                }
                shift_nodes(&mut e.children, delta);
            }
            Node::If { branches, els, arm_positions, .. } => {
                for pos in arm_positions { *pos += delta; }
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
            Node::Source { body, pos, args, views, .. } => {
                if let Some(e) = &mut views.interval { shift_expr(e, delta); }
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
        Expr::Cond(test, yes, no) => {
            for e in [test, yes, no] { shift_expr(e, delta); }
        }
        Expr::Math(_, inner) | Expr::Optional(inner) | Expr::Not(inner) => shift_expr(inner, delta),
        Expr::List(xs) => xs.iter_mut().for_each(|e| shift_expr(e, delta)),
        Expr::Obj(fs) => fs.iter_mut().for_each(|(_, e)| shift_expr(e, delta)),
        Expr::Bin(_, a, b) => {
            shift_expr(a, delta);
            shift_expr(b, delta);
        }
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null => {}
    }
}

/// Public pattern and parameter names of a file relative to `src/routes`.
pub fn route_info(relative: &Path) -> Result<(String, Vec<String>), Diag> {
    let (pattern, params) = route_pattern(&native::route_rel(relative))?;
    Ok((pattern, params.into_iter().map(|p| p.name).collect()))
}
