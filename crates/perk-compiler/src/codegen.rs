//! Code generation for one page.
//!
//! The template is walked twice from the same tree. The Rust walk produces the
//! initial HTML. Any node that depends on browser state (or loads data in the
//! browser) becomes a *block*: Rust renders its initial contents between
//! `<!--perk:bN-->` markers, and the JavaScript walk produces a render function
//! the browser runtime calls when that block's state changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[path = "drafts.rs"]
mod drafts;
#[path = "streaming.rs"]
mod streaming;

use crate::Diag;
use crate::expr::{Expr, Op};
use crate::parse::{AttrValue, Element, Load, Node, PageFile, Part, ScopeMark};
use crate::route::LAYER_ATTR;
use crate::script::{self, Script};

#[derive(Clone, Debug, PartialEq)]
enum Binding {
    ServerSource(String),
    ClientSource(String),
    Loop,
    /// The index of an `{#each}`. The Rust variable is the enumerate index.
    Index,
    /// An `{#each}` item drawn from `$state`. The Rust variable is a [`perk::js::Val`].
    StateItem,
    KeyedState { list: String, key: String },
    /// A route `[param]`, a string in scope for the whole composed page.
    Param,
    /// `page` or `pages` from a Markdown directory. Server-rendered only.
    Markdown,
    /// `feedback.field`: the message from the action that re-rendered this page.
    Feedback,
    /// `values.field`: the text the visitor submitted.
    Values,
}

/// What a handler reads from one `{#each}` binding.
#[derive(Clone, Debug)]
enum RowRead {
    /// The handler reads the binding itself (`item`, or the index).
    Whole,
    /// The handler reads these fields (`item.id`).
    Fields(BTreeSet<String>),
}

fn note_row(row: &mut BTreeMap<String, RowRead>, name: &str, field: Option<&str>) {
    match field {
        None => {
            row.insert(name.to_owned(), RowRead::Whole);
        }
        Some(f) => match row.get_mut(name) {
            Some(RowRead::Whole) => {}
            Some(RowRead::Fields(fs)) => {
                fs.insert(f.to_owned());
            }
            None => {
                row.insert(name.to_owned(), RowRead::Fields([f.to_owned()].into()));
            }
        },
    }
}

fn merge_row(into: &mut BTreeMap<String, RowRead>, name: &str, read: &RowRead) {
    match read {
        RowRead::Whole => {
            into.insert(name.to_owned(), RowRead::Whole);
        }
        RowRead::Fields(more) => match into.get_mut(name) {
            Some(RowRead::Whole) => {}
            Some(RowRead::Fields(fs)) => fs.extend(more.iter().cloned()),
            None => {
                into.insert(name.to_owned(), RowRead::Fields(more.clone()));
            }
        },
    }
}

type Scope = Vec<(String, Binding)>;

/// The parts of a source's view that templates read. `whole` means the value
/// itself is rendered or handed to JavaScript. Otherwise only `fields` are,
/// and a list applies them to each item.
#[derive(Default, Clone, Debug)]
pub(crate) struct Shape {
    pub iterated: bool,
    pub whole: bool,
    pub fields: BTreeMap<String, Shape>,
}

impl Shape {
    /// Records a read of `path`; the value at its end is read whole.
    pub(crate) fn read(&mut self, path: &[String]) {
        if self.whole {
            return;
        }
        match path.split_first() {
            None => {
                self.whole = true;
                self.fields.clear();
            }
            Some((f, rest)) => self.fields.entry(f.clone()).or_default().read(rest),
        }
    }

    /// Records that `path` exists (it is iterated) without reading it whole.
    pub(crate) fn touch(&mut self, path: &[String]) {
        if path.is_empty() {
            self.iterated = true;
        }
        if self.whole {
            return;
        }
        if let Some((f, rest)) = path.split_first() {
            self.fields.entry(f.clone()).or_default().touch(rest);
        }
    }

    pub(crate) fn merge(&mut self, other: &Shape) {
        self.iterated |= other.iterated;
        if self.whole {
            return;
        }
        if other.whole {
            self.whole = true;
            self.fields.clear();
            return;
        }
        for (k, v) in &other.fields {
            self.fields.entry(k.clone()).or_default().merge(v);
        }
    }

    // Type only fields the compiler already selected for this client.
    fn ts(&self, types: &crate::resolvers::Resolvers, ty: Option<&crate::resolvers::Ty>) -> String {
        use crate::resolvers::Ty;
        // An explicitly opaque Rust value may have a custom wire shape.
        // Keep projection-only inference for pages with no source metadata.
        if matches!(ty, Some(Ty::Unknown)) { return "unknown".into(); }
        if let Some(Ty::Nullable(inner)) = ty {
            let value = self.ts(types, Some(inner));
            return if value == "unknown" || value.ends_with(" | null") { value } else { format!("{value} | null") };
        }
        if let Some(Ty::List(item)) = ty {
            if !self.whole && self.fields.keys().all(|name| name == "length") {
                return "Array<null>".into();
            }
            let mut element = self.clone();
            element.iterated = false;
            element.fields.remove("length");
            return format!("Array<{}>", element.ts(types, Some(item)));
        }
        let value = if self.whole || self.fields.is_empty() {
            ty.and_then(Ty::scalar).unwrap_or("unknown").to_owned()
        } else {
            let fields = self.fields.iter().filter(|(k, _)| !self.iterated || *k != "length")
                .map(|(k, shape)| {
                    let child = ty.and_then(|t| types.field(t, k));
                    format!("{}?: {}", js_str(k), shape.ts(types, child.map(|f| &f.ty)))
                }).collect::<Vec<_>>();
            format!("{{ {} }} | null", fields.join("; "))
        };
        if self.iterated { format!("Array<{value}>") } else { value }
    }

    /// A `::perk::Shape` constant expression.
    fn rust(&self) -> String {
        if self.whole {
            return "::perk::Shape::Whole".into();
        }
        let fields: Vec<String> = self.fields.iter().map(|(k, v)| format!("({}, {}, {})", rs_str(k), rs_str(&snake_plain(k)), v.rust())).collect();
        format!("::perk::Shape::Fields(&[{}])", fields.join(", "))
    }
}

/// How one source is loaded on a page: where, and with which `args`.
struct SourceUse {
    native_client: bool,
    args: Vec<(String, Expr)>,
    /// `args` with positions removed, to compare two uses.
    canon: String,
}

/// Every path an expression reads: (root, segments, position).
pub(crate) fn full_paths<'e>(e: &'e Expr, out: &mut Vec<(&'e str, &'e [String], usize)>) {
    match e {
        Expr::Path { root, segs, pos } => out.push((root, segs, *pos)),
        Expr::Cond(test, yes, no) => {
            for e in [test, yes, no] { full_paths(e, out); }
        }
        Expr::Math(_, x) | Expr::Optional(x) | Expr::Not(x) => full_paths(x, out),
        Expr::List(xs) => xs.iter().for_each(|e| full_paths(e, out)),
        Expr::Obj(fs) => fs.iter().for_each(|(_, e)| full_paths(e, out)),
        Expr::Bin(_, a, b) => {
            full_paths(a, out);
            full_paths(b, out);
        }
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null => {}
    }
}

fn canon(args: &[(String, Expr)]) -> String {
    fn strip(e: &Expr) -> Expr {
        match e {
            Expr::Path { root, segs, .. } => Expr::Path { root: root.clone(), segs: segs.clone(), pos: 0 },
            Expr::Cond(test, yes, no) => Expr::Cond(Box::new(strip(test)), Box::new(strip(yes)), Box::new(strip(no))),
            Expr::Optional(x) => Expr::Optional(Box::new(strip(x))),
            Expr::Math(op, x) => Expr::Math(*op, Box::new(strip(x))),
            Expr::Not(x) => Expr::Not(Box::new(strip(x))),
            Expr::List(xs) => Expr::List(xs.iter().map(strip).collect()),
            Expr::Obj(fs) => Expr::Obj(fs.iter().map(|(k, v)| (k.clone(), strip(v))).collect()),
            Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(strip(a)), Box::new(strip(b))),
            e => e.clone(),
        }
    }
    let mut v: Vec<(String, Expr)> = args.iter().map(|(n, e)| (n.clone(), strip(e))).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    format!("{v:?}")
}

/// A name bound in a template, and the source data it points into, if any.
type Aliases = Vec<(String, Option<(String, Vec<String>)>)>;

fn alias<'s>(aliases: &'s Aliases, name: &str) -> Option<&'s Option<(String, Vec<String>)>> {
    aliases.iter().rev().find(|(n, _)| n == name).map(|(_, a)| a)
}

/// Records, per source, every field `nodes` read through a binding.
pub(crate) fn reads(nodes: &[Node], aliases: &mut Aliases, out: &mut BTreeMap<String, Shape>) {
    for node in nodes {
        match node {
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
            Node::Expr { expr, .. } => expr_reads(expr, aliases, out),
            Node::Element(e) => {
                attr_reads(&e.attrs, aliases, out);
                reads(&e.children, aliases, out);
            }
            Node::Use { attrs, children, .. } => {
                attr_reads(attrs, aliases, out);
                reads(children, aliases, out);
            }
            Node::If { branches, els, .. } => {
                for (c, body) in branches {
                    expr_reads(c, aliases, out);
                    reads(body, aliases, out);
                }
                if let Some(body) = els {
                    reads(body, aliases, out);
                }
            }
            Node::Each { expr, item, index, key, body, .. } => {
                let n = aliases.len();
                let target = match expr {
                    Expr::Path { root, segs, .. } => match alias(aliases, root) {
                        Some(Some((src, prefix))) => {
                            let mut path = prefix.clone();
                            path.extend(segs.iter().cloned());
                            out.entry(src.clone()).or_default().touch(&path);
                            Some((src.clone(), path))
                        }
                        _ => None,
                    },
                    other => {
                        expr_reads(other, aliases, out);
                        None
                    }
                };
                aliases.push((item.clone(), target));
                if let Some(i) = index {
                    aliases.push((i.clone(), None));
                }
                if let Some(k) = key {
                    expr_reads(k, aliases, out);
                }
                reads(body, aliases, out);
                aliases.truncate(n);
            }
            Node::Source { source, bind, args, body, .. } => {
                for (_, e) in args {
                    expr_reads(e, aliases, out);
                }
                out.entry(source.clone()).or_default();
                aliases.push((bind.clone(), Some((source.clone(), Vec::new()))));
                reads(body, aliases, out);
                aliases.pop();
            }
        }
    }
}

fn expr_reads(e: &Expr, aliases: &Aliases, out: &mut BTreeMap<String, Shape>) {
    let mut paths = Vec::new();
    full_paths(e, &mut paths);
    for (root, segs, _) in paths {
        if let Some(Some((src, prefix))) = alias(aliases, root) {
            let mut path = prefix.clone();
            path.extend(segs.iter().cloned());
            out.entry(src.clone()).or_default().read(&path);
        }
    }
}

fn handler_reads(js: &str, aliases: &Aliases, out: &mut BTreeMap<String, Shape>) {
    for u in script::idents(js) {
        if let Some(Some((src, prefix))) = alias(aliases, &u.name) {
            // Assigning or sorting a list does not opt the entire source into the handoff.
            if src.strip_prefix('@') == Some(u.name.as_str()) {
                let shape = out.entry(src.clone()).or_default();
                if !shape.iterated && let Some(field) = u.field {
                    shape.read(&[field]);
                }
                continue;
            }
            let mut path = prefix.clone();
            path.extend(u.field);
            out.entry(src.clone()).or_default().read(&path);
        }
    }
}

fn attr_reads(attrs: &[crate::parse::Attr], aliases: &Aliases, out: &mut BTreeMap<String, Shape>) {
    for a in attrs {
        match &a.value {
            AttrValue::Parts(parts) => {
                for p in parts {
                    if let Part::Expr(x) = p {
                        expr_reads(x, aliases, out);
                    }
                }
            }
            AttrValue::Handler { js, .. } => handler_reads(js, aliases, out),
            // A native `<Button fields>` posts these values, so the screen's data must hold them.
            AttrValue::Object { entries } => entries.iter().for_each(|(_, e)| expr_reads(e, aliases, out)),
            AttrValue::Bare | AttrValue::Static(_) => {}
        }
    }
}

pub struct Options<'a> {
    pub state_type: &'a str,
    pub sources_module: &'a str,
}

/// The generated code for one page.
pub struct PageOutput {
    pub(crate) probes: Option<crate::testing::Probes>,
    pub declaration: String,
    pub projections: BTreeMap<String, Shape>,
    /// Body of the Rust `render` function's module.
    pub rust: String,
    /// The page's browser module, if it needs one.
    pub js: Option<String>,
    pub css: Option<String>,
    pub prerender: bool,
    pub server_sources: Vec<String>,
    pub client_sources: Vec<String>,
    pub streaming: bool,
    pub parallel: bool,
    /// The page loads a source other than stream, so it gets `__data.json`.
    pub has_data: bool,
    /// The page has a `<form method="post">`.
    pub post_form: bool,
}

struct Gen<'a> {
    probes: Option<crate::testing::Probes>,
    opts: &'a Options<'a>,
    state: Vec<(String, Expr)>,
    imported: Vec<script::SourceImport>,
    blocks: BTreeMap<String, String>,
    handlers: BTreeMap<String, String>,
    handler_keys: BTreeMap<(usize, usize), String>,
    ssr_scopes: BTreeMap<String, String>,
    /// Loop names a handler reads, written onto the element as `data-perk-row`.
    row_reads: BTreeMap<String, BTreeMap<String, RowRead>>,
    events: BTreeSet<String>,
    exits: bool,
    server_sources: Vec<String>,
    parallel: bool,
    streams: BTreeMap<String, String>,
    client_sources: BTreeSet<String>,
    /// Fields of server-loaded sources that browser code reads: the inline payload.
    browser_shapes: BTreeMap<String, Shape>,
    /// How each source is loaded, so two uses must agree on `args`.
    uses: BTreeMap<String, SourceUse>,
    draft_keys: BTreeMap<String, String>,
    dependencies: BTreeMap<String, BTreeSet<String>>,
    persistent_layout: bool,
    uses_reload: bool,
    csrf_in_js: bool,
    tmp: usize,
    /// The route's `[param]` names, in path order.
    params: &'a [String],
    /// A browser block or handler reads a route parameter.
    param_in_js: bool,
    /// A browser block reads `feedback` or `values`.
    form_in_js: bool,
    /// Component imports that were not inlined (snippet compilation).
    components: Vec<script::ComponentImport>,
    /// Inside a `<head>` block: the layer of the file it came from.
    head_layer: Option<usize>,
    /// Rendering one head element: nothing in it may depend on browser state.
    in_head_element: bool,
    post_form: bool,
    enhanced: bool,
    /// `page` and `pages` for a directory that contains Markdown.
    markdown: Option<crate::markdown::Scope>,
}

pub fn generate(page: &PageFile, opts: &Options) -> Result<PageOutput, Diag> {
    generate_routed(page, opts, &[], None)
}

/// `params` are the route's `[name]` segments, in path order.
pub(crate) fn generate_routed(page: &PageFile, opts: &Options, params: &[String], markdown: Option<&crate::markdown::Scope>) -> Result<PageOutput, Diag> {
    generate_typed(page, opts, params, markdown, &Default::default())
}

pub(crate) fn generate_typed(page: &PageFile, opts: &Options, params: &[String], markdown: Option<&crate::markdown::Scope>, types: &crate::resolvers::Resolvers) -> Result<PageOutput, Diag> {
    generate_probed(page, opts, params, markdown, types, None, None)
}

pub(crate) fn generate_probed(page: &PageFile, opts: &Options, params: &[String], markdown: Option<&crate::markdown::Scope>, types: &crate::resolvers::Resolvers, route: Option<&str>, registration: Option<&str>) -> Result<PageOutput, Diag> {
    let script = match &page.script {
        Some((src, pos)) => script::parse(src, *pos)?,
        None => Script::default(),
    };
    for name in params {
        if let Some((src, base)) = &page.script {
            if script.state.iter().any(|(n, _)| n == name) {
                let at = src.find(&format!("let {name}")).map_or(*base, |i| base + i);
                return Err(Diag::new(at, format!("`{name}` is the route parameter, so it cannot also be `$state`")));
            }
        }
    }
    // `<DataSource source={me}>` names the page-local import. Map every one to
    // its resolver (`import { account as me }` gives `account`) before
    // codegen, so data shapes, `__only` and the generated calls all use the
    // resolver name.
    let mut nodes = page.nodes.clone();
    resolve_sources(&mut nodes, &script.source_imports)?;
    let prerender = page.prerender.unwrap_or(false);
    let navigate = page.navigate.unwrap_or(false);

    let mut g = Gen {
        probes: None,
        opts,
        state: script.state.clone(),
        imported: script.source_imports.clone(),
        blocks: BTreeMap::new(),
        handlers: BTreeMap::new(),
        handler_keys: BTreeMap::new(),
        ssr_scopes: BTreeMap::new(),
        row_reads: BTreeMap::new(),
        events: BTreeSet::new(),
        exits: false,
        server_sources: Vec::new(),
        parallel: false,
        streams: BTreeMap::new(),
        client_sources: BTreeSet::new(),
        browser_shapes: BTreeMap::new(),
        uses: BTreeMap::new(),
        draft_keys: BTreeMap::new(),
        dependencies: BTreeMap::new(),
        persistent_layout: false,
        uses_reload: false,
        csrf_in_js: false,
        tmp: 0,
        params,
        param_in_js: false,
        form_in_js: false,
        components: script.components.clone(),
        head_layer: None,
        in_head_element: false,
        post_form: false,
        enhanced: false,
        markdown: markdown.cloned(),
    };

    let mut scope = Vec::new();
    for name in params {
        scope.push((name.clone(), Binding::Param));
    }
    if mentions_form(&nodes) {
        for (name, kind) in [("feedback", Binding::Feedback), ("values", Binding::Values)] {
            if !scope.iter().any(|(n, _)| n == name) && !g.state.iter().any(|(n, _)| n == name) {
                scope.push((name.into(), kind));
            }
        }
    }
    if markdown.is_some() {
        scope.push(("page".into(), Binding::Markdown));
        scope.push(("pages".into(), Binding::Markdown));
    }
    let mut body = String::new();
    if let Some(tag) = registration {
        let _ = writeln!(body, "__head.push(0, None, {}.into());", rs_str(tag));
    }
    if navigate {
        let marker = rs_str(r#"<meta name="perk-navigation" content="1">"#);
        let _ = writeln!(body, "__head.push(0, None, {marker}.into());");
    }
    if let Some(route) = route {
        let mut probes = crate::testing::Probes { route: route.into(), ..Default::default() };
        let id = probes.add("routes", "page", 0, route);
        crate::testing::emit(&mut body, &id, false);
        for (i, (name, _)) in g.state.iter().enumerate() {
            probes.add("state", &i.to_string(), usize::MAX, name);
        }
        g.probes = Some(probes);
    }
    g.rs_nodes(&nodes, &scope, &mut body)?;

    // Every field any template on the page reads, per source: what
    // `__data.json` sends.
    let mut data_shapes = BTreeMap::new();
    reads(&nodes, &mut params.iter().map(|p| (p.clone(), None)).collect(), &mut data_shapes);

    g.drafts(&nodes, &script.rest, &mut data_shapes)?;
    if g.parallel { streaming::validate_parallel(&nodes)?; }
    if g.parallel && navigate {
        return Err(Diag::new(0, "parallel streaming requires full document navigation"));
    }
    if !g.streams.is_empty() && prerender {
        return Err(Diag::new(0, "streamed sources require a request-rendered page").help("use load=\"server\" when prerendering"));
    }
    if let Some(source) = g.streams.keys().find(|name| g.uses.contains_key(*name)) {
        return Err(Diag::new(0, format!("streamed source `{source}` must be used once and cannot seed state")));
    }
    let state_names: Vec<String> = g.state.iter().map(|(n, _)| n.clone()).collect();
    let rewritten = script::rewrite_state(&script.rest, &state_names);
    let user_js = script::rename_free(&rewritten, "reload", "__perkReload");
    g.uses_reload |= user_js != rewritten;
    let needs_js = navigate || g.enhanced || !g.blocks.is_empty() || !g.handlers.is_empty() || !user_js.trim().is_empty();

    let rust = g.rust_module(&body, needs_js, &data_shapes)?;
    let js = needs_js.then(|| g.js_module(&user_js, navigate));
    let has_data = !g.uses.is_empty();
    let declaration = g.declaration(&data_shapes, types);
    if let Some(probes) = &mut g.probes {
        for name in g.server_sources.iter().chain(g.client_sources.iter()).chain(g.streams.keys()) {
            probes.add("sources", &crate::hash(name), usize::MAX, name);
        }
    }
    let mut projections = g.browser_shapes;
    for name in &g.client_sources {
        if let Some(shape) = data_shapes.get(name) { projections.insert(name.clone(), shape.clone()); }
    }
    Ok(PageOutput { probes: g.probes, declaration, projections, rust, js, streaming: !g.streams.is_empty(), parallel: g.parallel, css: page.style.clone().filter(|s| !s.trim().is_empty()), prerender, server_sources: g.server_sources.clone(), client_sources: g.client_sources.iter().cloned().collect(), has_data, post_form: g.post_form })
}

/// The phone screen: a state struct, a widget document, and the data
/// endpoint projected to what that screen reads. No HTML and no JavaScript.
pub struct NativeOutput {
    pub plan: crate::native::plan::Plan,
    pub rust: String,
    pub has_data: bool,
    /// The screen's document, as JSON. Also `DOCUMENT` in `rust`.
    pub document: String,
}

// A whole-page request would also load closed overlays. These reads use
// the ordinary source endpoint when their subtree first becomes visible.
// Collection screens must also be able to mount without the network.
fn defer_native_reads(nodes: &mut [Node], deferred: bool) {
    for node in nodes {
        match node {
            Node::Element(e) => {
                let lazy = matches!(e.tag.as_str(), "Sheet" | "Dialog" | "Disclosure")
                    || e.tag == "Screen" && e.attrs.iter().any(|a| a.name == "collection");
                defer_native_reads(&mut e.children, deferred || lazy);
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches { defer_native_reads(body, deferred); }
                if let Some(body) = els { defer_native_reads(body, deferred); }
            }
            Node::Each { body, .. } => defer_native_reads(body, deferred),
            Node::Source { load, body, .. } => {
                if deferred { *load = Load::Client; }
                defer_native_reads(body, deferred);
            }
            _ => {}
        }
    }
}

pub(crate) fn generate_native(page: &PageFile, opts: &Options, params: &[String], breakpoints: perk_config::NativeBreakpoints) -> Result<NativeOutput, Diag> {
    let mut page = page.clone();
    defer_native_reads(&mut page.nodes, false);
    let page = &page;
    let handlers = crate::native::check_view(page, params)?;
    let script = match &page.script {
        Some((src, pos)) => script::parse_native(src, *pos)?,
        None => Script::default(),
    };
    let mut nodes = page.nodes.clone();
    resolve_sources(&mut nodes, &script.source_imports)?;

    let mut g = Gen {
        probes: None,
        opts,
        state: script.state.clone(),
        imported: script.source_imports.clone(),
        blocks: BTreeMap::new(),
        handlers: BTreeMap::new(),
        handler_keys: BTreeMap::new(),
        ssr_scopes: BTreeMap::new(),
        row_reads: BTreeMap::new(),
        events: BTreeSet::new(),
        exits: false,
        server_sources: Vec::new(),
        parallel: false,
        streams: BTreeMap::new(),
        client_sources: BTreeSet::new(),
        browser_shapes: BTreeMap::new(),
        uses: BTreeMap::new(),
        draft_keys: BTreeMap::new(),
        dependencies: BTreeMap::new(),
        persistent_layout: false,
        uses_reload: false,
        csrf_in_js: false,
        tmp: 0,
        params,
        param_in_js: false,
        form_in_js: false,
        components: script.components.clone(),
        head_layer: None,
        in_head_element: false,
        post_form: false,
        enhanced: false,
        markdown: None,
    };
    let mut scope = Vec::new();
    for name in params {
        scope.push((name.clone(), Binding::Param));
    }
    // A runtime object with the same field access as a local item.
    scope.push(("viewport".into(), Binding::Loop));
    // Sources, arguments and names are checked here. Nothing is rendered: a
    // phone screen is not an HTML document, and the phone holds all of its
    // data, so the web's rules about what the browser can see do not apply.
    g.native_nodes(&nodes, &scope)?;

    let plan = crate::native::plan::resolve(&mut nodes, &handlers)?;
    let document = crate::native::document(&plan, &handlers, &nodes, &script.state, page.style.as_deref(), breakpoints)?;
    let rust = g.native_module(&script.state, &document, &plan.shapes)?;
    Ok(NativeOutput { plan, rust, has_data: !g.uses.is_empty(), document })
}

pub(crate) fn resolve_sources(nodes: &mut [Node], imports: &[script::SourceImport]) -> Result<(), Diag> {
    for node in nodes {
        match node {
            Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } | Node::Html(_) => {}
            Node::Element(e) => resolve_sources(&mut e.children, imports)?,
            Node::Use { children, .. } => resolve_sources(children, imports)?,
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    resolve_sources(body, imports)?;
                }
                if let Some(body) = els {
                    resolve_sources(body, imports)?;
                }
            }
            Node::Each { body, .. } => resolve_sources(body, imports)?,
            Node::Source { source, body, pos, .. } => {
                let Some(import) = imports.iter().find(|s| s.local == *source) else {
                    return Err(Diag::new(*pos, format!("`{source}` is not imported from \"$sources\"")).help(format!("add `import {{ {source} }} from \"$sources\";` to the page script")));
                };
                *source = import.name.clone();
                resolve_sources(body, imports)?;
            }
        }
    }
    Ok(())
}

fn mentions_form(nodes: &[Node]) -> bool {
    nodes.iter().any(node_mentions_form)
}

fn node_mentions_form(node: &Node) -> bool {
    match node {
        Node::Text(_) | Node::Slot { .. } | Node::Html(_) => false,
        Node::Expr { expr, .. } => expr_mentions_form(expr),
        Node::Element(e) => attr_mentions_form(&e.attrs) || mentions_form(&e.children),
        Node::Use { attrs, children, .. } => attr_mentions_form(attrs) || mentions_form(children),
        Node::If { branches, els, .. } => branches.iter().any(|(c, body)| expr_mentions_form(c) || mentions_form(body)) || els.as_ref().is_some_and(|body| mentions_form(body)),
        Node::Each { expr, body, .. } => expr_mentions_form(expr) || mentions_form(body),
        Node::Source { args, body, .. } => args.iter().any(|(_, e)| expr_mentions_form(e)) || mentions_form(body),
    }
}

fn attr_mentions_form(attrs: &[crate::parse::Attr]) -> bool {
    attrs.iter().any(|a| match &a.value {
        AttrValue::Parts(parts) => parts.iter().any(|p| matches!(p, Part::Expr(e) if expr_mentions_form(e))),
        AttrValue::Object { entries, .. } => entries.iter().any(|(_, e)| expr_mentions_form(e)),
        _ => false,
    })
}

fn expr_mentions_form(e: &Expr) -> bool {
    match e {
        Expr::Path { root, .. } => root == "feedback" || root == "values",
        Expr::Cond(test, yes, no) => expr_mentions_form(test) || expr_mentions_form(yes) || expr_mentions_form(no),
        Expr::Math(_, x) | Expr::Optional(x) | Expr::Not(x) => expr_mentions_form(x),
        Expr::List(xs) => xs.iter().any(expr_mentions_form),
        Expr::Obj(fs) => fs.iter().any(|(_, e)| expr_mentions_form(e)),
        Expr::Bin(_, a, b) => expr_mentions_form(a) || expr_mentions_form(b),
        _ => false,
    }
}

fn lookup<'s>(scope: &'s Scope, name: &str) -> Option<&'s Binding> {
    scope.iter().rev().find(|(n, _)| n == name).map(|(_, b)| b)
}

/// A parameter or field name that is a Rust keyword, written so it parses.
pub(crate) fn raw_ident(name: &str) -> String {
    const KW: [&str; 12] = ["type", "match", "move", "ref", "self", "struct", "use", "fn", "impl", "loop", "mod", "where"];
    if KW.contains(&name) { format!("r#{name}") } else { name.to_owned() }
}

fn snake(s: &str) -> String {
    raw_ident(&snake_plain(s))
}

/// `displayName` → `display_name`.
pub(crate) fn snake_plain(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A JavaScript string literal.
fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Joins runs of adjacent literal writes (`out.push_str("…");` or
/// `h += "…";`) into one, so the renderer makes fewer, larger writes.
fn coalesce(code: &str, prefix: &str, suffix: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut run: Option<String> = None;
    for line in code.lines() {
        if let Some(inner) = line.strip_prefix(prefix).and_then(|l| l.strip_suffix(suffix)) {
            run.get_or_insert_with(String::new).push_str(inner);
            continue;
        }
        if let Some(r) = run.take() {
            let _ = writeln!(out, "{prefix}{r}{suffix}");
        }
        out.push_str(line);
        out.push('\n');
    }
    if let Some(r) = run {
        let _ = writeln!(out, "{prefix}{r}{suffix}");
    }
    out
}

fn rs_str(s: &str) -> String {
    format!("{s:?}")
}

fn markdown_consts(scope: &crate::markdown::Scope) -> String {
    let mut out = String::from("struct MdHeading { level: u8, id: &'static str, text: &'static str }\n");
    out.push_str("struct MdPage {\n");
    for f in &scope.page.fields {
        let _ = writeln!(out, "    {}: &'static str,", snake(&f.name));
    }
    out.push_str("    headings: &'static [MdHeading],\n}\n");
    let item_fields = &scope.pages[0].fields;
    out.push_str("struct MdItem {\n");
    for f in item_fields {
        let _ = writeln!(out, "    {}: &'static str,", snake(&f.name));
    }
    out.push_str("}\n");
    out.push_str("const PAGE: MdPage = MdPage { ");
    for f in &scope.page.fields {
        let _ = write!(out, "{}: {}, ", snake(&f.name), rs_str(&f.value));
    }
    let heads: Vec<String> = scope.headings.iter().map(|h| format!("MdHeading {{ level: {}, id: {}, text: {} }}", h.level, rs_str(&h.id), rs_str(&h.text))).collect();
    let _ = writeln!(out, "headings: &[{}] }};", heads.join(", "));
    out.push_str("const PAGES: &[MdItem] = &[\n");
    for item in &scope.pages {
        out.push_str("    MdItem { ");
        for f in &item.fields {
            let _ = write!(out, "{}: {}, ", snake(&f.name), rs_str(&f.value));
        }
        out.push_str("},\n");
    }
    out.push_str("];\n");
    out
}

/// The initial value of a `$state` binding, as a `'static` [`perk::js::Val`].
fn state_val(expr: &Expr) -> String {
    match expr {
        Expr::Str(s) => format!("::perk::js::Val::str({})", rs_str(s)),
        Expr::Num(n) => format!("::perk::js::Val::Num({n:?})"),
        Expr::Bool(b) => format!("::perk::js::Val::Bool({b})"),
        Expr::Null => "::perk::js::Val::Null".into(),
        Expr::List(xs) => format!("::perk::js::Val::List(vec![{}])", xs.iter().map(state_val).collect::<Vec<_>>().join(", ")),
        Expr::Obj(fs) => {
            let fields = fs.iter().map(|(k, v)| format!("(::std::borrow::Cow::Borrowed({}), {})", rs_str(k), state_val(v))).collect::<Vec<_>>().join(", ");
            format!("::perk::js::Val::Obj(vec![{fields}])")
        }
        _ => "::perk::js::Val::Null".into(),
    }
}

fn is_post_form(e: &Element) -> bool {
    e.tag == "form" && e.attrs.iter().any(|a| a.name == "method" && matches!(&a.value, AttrValue::Static(v) if v.eq_ignore_ascii_case("post")))
}

/// The layer a `<head>`, `<html />` or `<body />` was stamped with when its
/// file was composed into the page; 0 for a page compiled on its own.
fn layer_of(e: &Element) -> usize {
    e.attrs.iter().find(|a| a.name == LAYER_ATTR).and_then(|a| if let AttrValue::Static(v) = &a.value { v.parse().ok() } else { None }).unwrap_or(0)
}

/// A position to report an element's error at: its first expression or
/// handler, else 0.
fn attr_pos(e: &Element) -> usize {
    for a in &e.attrs {
        match &a.value {
            AttrValue::Handler { pos, .. } => return *pos,
            AttrValue::Parts(parts) => {
                if let Some(Part::Expr(Expr::Path { pos, .. })) = parts.iter().find(|p| matches!(p, Part::Expr(Expr::Path { .. }))) {
                    return *pos;
                }
            }
            _ => {}
        }
    }
    e.children.iter().map(node_pos).find(|p| *p > 0).unwrap_or(0)
}

fn head_is_static(node: &Node) -> Diag {
    Diag::new(node_pos(node), "`<head>` content is written once, by the server").help("it cannot depend on `$state` or on a `load=\"client\"` source")
}

fn node_pos(n: &Node) -> usize {
    match n {
        Node::Expr { expr: Expr::Path { pos, .. }, .. } => *pos,
        Node::Each { pos, .. } | Node::Source { pos, .. } | Node::Use { pos, .. } | Node::Slot { pos, .. } => *pos,
        Node::If { branches, .. } => branches.first().and_then(|(c, _)| if let Expr::Path { pos, .. } = c { Some(*pos) } else { None }).unwrap_or(0),
        Node::Element(e) => attr_pos(e),
        _ => 0,
    }
}

fn static_attr(name: &str, raw: &str) -> String {
    format!(" {name}=\"{}\"", raw.replace('"', "&quot;"))
}

impl Gen<'_> {
    fn is_state(&self, name: &str, scope: &Scope) -> bool {
        lookup(scope, name).is_none() && self.state.iter().any(|(n, _)| n == name)
    }

    fn uses_state(&self, e: &Expr, scope: &Scope) -> bool {
        e.roots().iter().any(|r| self.is_state(r, scope))
    }

    fn state_deps(&self, exprs: &[&Expr], scope: &Scope) -> Vec<String> {
        let mut deps: Vec<String> = exprs.iter().flat_map(|e| e.roots()).filter(|r| self.is_state(r, scope)).collect();
        deps.sort();
        deps.dedup();
        deps
    }

    /// Expressions whose state dependencies make `node` a block of its own.
    fn own_exprs<'n>(node: &'n Node) -> Vec<&'n Expr> {
        match node {
            Node::Expr { expr, .. } => vec![expr],
            Node::If { branches, .. } => branches.iter().map(|(c, _)| c).collect(),
            Node::Each { expr, key, .. } => {
                let mut v = vec![expr];
                if let Some(k) = key {
                    v.push(k);
                }
                v
            }
            Node::Element(e) => e
                .attrs
                .iter()
                .flat_map(|a| match &a.value {
                    AttrValue::Parts(p) => p.iter().filter_map(|p| if let Part::Expr(e) = p { Some(e) } else { None }).collect(),
                    _ => vec![],
                })
                .collect(),
            _ => vec![],
        }
    }

    fn is_dynamic(&self, node: &Node, scope: &Scope) -> bool {
        match node {
            Node::Source { load: Load::Client, .. } => true,
            Node::Slot { .. } | Node::Source { .. } | Node::Text(_) | Node::Use { .. } | Node::Html(_) => false,
            n => Self::own_exprs(n).iter().any(|e| self.uses_state(e, scope)),
        }
    }

    fn node_id(node: &Node) -> usize {
        match node {
            Node::Expr { id, .. } | Node::If { id, .. } | Node::Each { id, .. } | Node::Source { id, .. } => *id,
            Node::Element(e) => e.id,
            Node::Use { id, .. } => *id,
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => unreachable!(),
        }
    }

    /// The resolver a `source={name}` refers to, through any `as` rename.
    fn check_source(&self, name: &str, pos: usize) -> Result<String, Diag> {
        if let Some(s) = self.imported.iter().find(|s| s.name == name) { Ok(s.name.clone()) } else { Err(Diag::new(pos, format!("`{name}` is not imported from \"$sources\"")).help(format!("add `import {{ {name} }} from \"$sources\";` to the page script"))) }
    }

    /// `{@html}` writes server-loaded data only: never `$state`, and never a
    /// route parameter, which the visitor controls.
    fn check_raw(&self, root: &str, pos: usize, scope: &Scope) -> Result<(), Diag> {
        match lookup(scope, root) {
            Some(Binding::ServerSource(_) | Binding::Loop | Binding::Index) => Ok(()),
            Some(Binding::StateItem | Binding::KeyedState { .. }) => Err(Diag::new(pos, "`{@html}` cannot write `$state`").help("raw HTML is written by the server only; build it in a resolver")),
            Some(Binding::ClientSource(_)) => Err(Diag::new(pos, "`{@html}` cannot appear inside a region the browser renders").help("raw HTML is written by the server only; load this source with `load=\"server\"`")),
            Some(Binding::Param) => Err(Diag::new(pos, format!("`{{@html}}` cannot write the route parameter `{root}`")).help("the visitor chooses the URL, so writing it unescaped would let anyone inject HTML. Use `{…}` instead")),
            Some(Binding::Markdown) => Err(Diag::new(pos, format!("`{{@html}}` cannot write `{root}`")).help("the markdown body is the page in the layout's `<slot />`. Use `{{…}}` for a field")),
            Some(Binding::Feedback | Binding::Values) => Err(Diag::new(pos, "`{@html}` cannot write submitted form text").help("use `{…}`, which escapes it")),
            None if self.is_state(root, scope) => Err(Diag::new(pos, "`{@html}` cannot write `$state`").help("raw HTML is written by the server only; build it in a resolver")),
            None => Err(self.unknown(root, pos)),
        }
    }

    fn unknown(&self, name: &str, pos: usize) -> Diag {
        Diag::new(pos, format!("`{name}` is not defined here")).help("template expressions can read `$state` variables, a `<DataSource let:…>` binding, an `{#each}` item, or the route's `[param]`")
    }

    /// Checks a `<DataSource args>` and records it. Arguments can read
    /// literals and route parameters. Native client loads can also use state,
    /// enclosing data and row bindings, with distinct arguments per instance.
    fn use_source(&mut self, source: &str, load: Load, args: &[(String, Expr)], pos: usize, scope: &Scope, native_client: bool) -> Result<(), Diag> {
        self.check_source(source, pos)?;
        for (_, e) in args {
            let mut paths = Vec::new();
            full_paths(e, &mut paths);
            for (root, segs, at) in paths {
                if self.is_state(root, scope) {
                    if load == Load::Server {
                        return Err(Diag::new(at, format!("`{root}` is `$state`, and a `load=\"server\"` source is loaded once, before any state changes"))
                            .help("use `load=\"client\"` to load it again in the browser when the state changes"));
                    }
                    continue;
                }
                match lookup(scope, root) {
                    Some(Binding::Loop | Binding::Index | Binding::StateItem | Binding::ServerSource(_) | Binding::ClientSource(_)) if native_client => {}
                    Some(Binding::Param) if segs.is_empty() => {}
                    Some(Binding::Param) => return Err(Diag::new(at, "a route parameter is a string and has no fields")),
                    _ => {
                        return Err(Diag::new(at, format!("`{root}` cannot be a source argument")).help("`args` can read literals, the route's `[param]`s and, for `load=\"client\"`, `$state`. Data from another source is not available when this one loads"));
                    }
                }
            }
        }
        let c = canon(args);
        // A phone sends evaluated arguments with each __only request. Preserve
        // shared literal/route defaults, but never bake a sibling's values or
        // client-only bindings into the server argument builder.
        let defaults = || args.iter().filter(|(_,e)| !native_client || e.roots().iter().all(|n|
            self.is_state(n, scope) || matches!(lookup(scope, n), Some(Binding::Param))
        )).cloned().collect::<Vec<_>>();
        let common = defaults();
        match self.uses.get_mut(source) {
            Some(prev) if native_client && prev.native_client => {
                // A later server use must agree with *all* client uses,
                // even if it happens to match the first one.
                if prev.canon != c { prev.canon.clear(); }
                prev.args.retain(|a| common.iter().any(|b| canon(std::slice::from_ref(a)) == canon(std::slice::from_ref(b))));
                Ok(())
            }
            Some(prev) if prev.canon != c => Err(Diag::new(pos, format!("`{source}` is loaded twice on this page with different `args`")).help("a page loads each source once; give both `<DataSource>`s the same `args`, or split the source")),
            Some(prev) => { prev.native_client = false; Ok(()) }
            None => {
                self.uses.insert(source.to_owned(), SourceUse { native_client, args: common, canon: c });
                Ok(())
            }
        }
    }

    /// The `args` entries that read `$state`: the browser sends these.
    fn state_args<'x>(&self, args: &'x [(String, Expr)]) -> Vec<&'x (String, Expr)> {
        args.iter().filter(|(_, e)| e.roots().iter().any(|r| self.state.iter().any(|(n, _)| n == r))).collect()
    }

    fn unknown_component(&self, name: &str, pos: usize) -> Diag {
        if let Some(c) = self.components.iter().find(|c| c.name == name) {
            return Diag::new(pos, format!("`{name}` is imported from `{}`, which is not loaded here", c.spec)).help("component files are read when compiling a routes directory");
        }
        let help = if self.components.is_empty() {
            format!("add `import {name} from \"$lib/{name}.perk\"`")
        } else {
            let known: Vec<&str> = self.components.iter().map(|c| c.name.as_str()).collect();
            format!("this file imports {}. Add `import {name} from \"$lib/{name}.perk\"`, or use one of those tags", known.join(", "))
        };
        Diag::new(pos, format!("unknown component `<{name}>`")).help(help)
    }

    /// The call that loads `name` for this request, with its arguments.
    fn source_call(&self, name: &str) -> String {
        let sm = self.opts.sources_module;
        format!("::perk::resolve({sm}::{name}, {}, ctx, args_{name}(__input, &params))", rs_str(name))
    }

    /// `fn args_<name>`: the request's arguments plus the page's `args`.
    fn args_fn(&self, name: &str) -> Result<String, Diag> {
        let mut out = format!("fn args_{name}(__input: &::perk::RouteInput, params: &Params) -> ::perk::Args {{\nlet mut a = __input.args();\n");
        let scope: Scope = self.params.iter().map(|p| (p.clone(), Binding::Param)).collect();
        if let Some(u) = self.uses.get(name) {
            let state = self.state_args(&u.args);
            for (arg, e) in &u.args {
                if e.roots().iter().any(|root| self.state.iter().any(|(n, v)| root == n && matches!(v, Expr::Path { .. }))) {
                    // Server data doesn't exist yet when the resolver args are built.
                    continue;
                }
                // `$state` arguments come from the browser; the initial value applies otherwise.
                let method = if state.iter().any(|(n, _)| n == arg) { "set_default" } else { "set" };
                let _ = writeln!(out, "a.{method}({}, ::perk::arg_value(&{}));", rs_str(arg), self.rs_val(e, &scope)?);
            }
        }
        out.push_str("a\n}\n");
        Ok(out)
    }

    // ---------------------------------------------------------------- Rust

    // Never infer a whole source or loop row from a helper. Membership
    // operates on a local list, so it cannot request an array of server records.
    fn check_operand(&self, arg: &Expr, scope: &Scope) -> Result<(), Diag> {
        let mut paths = Vec::new();
        full_paths(arg, &mut paths);
        for (root, fields, pos) in paths {
            if fields.is_empty() && matches!(lookup(scope, root), Some(Binding::ServerSource(_) | Binding::ClientSource(_) | Binding::Loop)) {
                return Err(Diag::new(pos, "a helper needs a specific field, not a whole data binding"));
            }
        }
        Ok(())
    }

    fn check_helper(&self, op: Op, a: &Expr, b: &Expr, scope: &Scope) -> Result<(), Diag> {
        if !matches!(op, Op::Min | Op::Max | Op::Includes) { return Ok(()); }
        self.check_operand(a, scope)?;
        self.check_operand(b, scope)?;
        if op == Op::Includes {
            let list = matches!(a, Expr::Path { root, segs, .. } if segs.is_empty() && self.is_state(root, scope)
                && self.state.iter().any(|(name, value)| name == root && matches!(value, Expr::List(_))));
            if !list {
                let pos = match a { Expr::Path { pos, .. } => *pos, _ => 0 };
                return Err(Diag::new(pos, "includes needs a local $state array").help("declare a list such as let methods = $state(['post', 'pickup'])"));
            }
        }
        Ok(())
    }

    fn rs_val(&self, e: &Expr, scope: &Scope) -> Result<String, Diag> {
        const J: &str = "::perk::js";
        Ok(match e {
            Expr::Str(s) => format!("{J}::Val::str({})", rs_str(s)),
            Expr::Num(n) => format!("{J}::Val::Num({n:?})"),
            Expr::Bool(b) => format!("{J}::Val::Bool({b})"),
            Expr::Null => format!("{J}::Val::Null"),
            Expr::List(xs) => {
                let parts = xs.iter().map(|x| self.rs_val(x, scope)).collect::<Result<Vec<_>, _>>()?;
                format!("{J}::Val::List(vec![{}])", parts.join(", "))
            }
            Expr::Obj(fs) => {
                let mut parts = Vec::new();
                for (k, v) in fs {
                    parts.push(format!("(::std::borrow::Cow::Borrowed({}), {})", rs_str(k), self.rs_val(v, scope)?));
                }
                format!("{J}::Val::Obj(vec![{}])", parts.join(", "))
            }
            Expr::Cond(test, yes, no) => format!("(if ({}).truthy() {{ {} }} else {{ {} }})", self.rs_val(test, scope)?, self.rs_val(yes, scope)?, self.rs_val(no, scope)?),
            Expr::Optional(inner) => {
                if let Expr::Path { root, segs, .. } = &**inner {
                    if self.is_state(root, scope) || matches!(lookup(scope, root), Some(Binding::StateItem | Binding::KeyedState { .. })) {
                        let mut code = self.rs_val(&Expr::Path { root: root.clone(), segs: vec![], pos: 0 }, scope)?;
                        for s in segs {
                            code = format!("({code}).optional_get({})", rs_str(s));
                        }
                        return Ok(code);
                    }
                    if matches!(lookup(scope, root), Some(Binding::ServerSource(_) | Binding::Loop)) {
                        // Keep optional paths type checked and borrowed on the server.
                        if let Some((last, parents)) = segs.split_last() {
                            let mut path = format!("v_{root}.perk_optional()");
                            for s in parents {
                                let _ = write!(path, ".and_then(|v| (&v.{}).perk_optional())", snake(s));
                            }
                            let read = if last == "length" {
                                format!("{J}::length(v)")
                            } else {
                                format!("{J}::ToJs::to_js(&v.{})", snake(last))
                            };
                            return Ok(format!("{{ use {J}::OptionalField as _; {path}.map_or({J}::Val::Undefined, |v| {read}) }}"));
                        }
                    }
                }
                self.rs_val(inner, scope)?
            }
            Expr::Math(op, x) => {
                self.check_operand(x, scope)?;
                let n = format!("({}).to_number()", self.rs_val(x, scope)?);
                if *op == crate::expr::MathFn::Round {
                    format!("{J}::Val::Num({J}::round({n}))")
                } else {
                    format!("{J}::Val::Num({n}.{}())", op.name())
                }
            }
            Expr::Not(x) => format!("{J}::Val::Bool(!({}).truthy())", self.rs_val(x, scope)?),
            Expr::Bin(op, a, b) => {
                self.check_helper(*op, a, b, scope)?;
                let (a, b) = (self.rs_val(a, scope)?, self.rs_val(b, scope)?);
                match op {
                    Op::Min | Op::Max => format!("{J}::extreme(&({a}), &({b}), {})", *op == Op::Max),
                    Op::Includes => format!("{J}::includes(&({a}), &({b}))"),
                    Op::Add => format!("{J}::add(&({a}), &({b}))"),
                    Op::Sub => format!("{J}::Val::Num(({a}).to_number() - ({b}).to_number())"),
                    Op::Mul => format!("{J}::Val::Num(({a}).to_number() * ({b}).to_number())"),
                    Op::Div => format!("{J}::Val::Num(({a}).to_number() / ({b}).to_number())"),
                    Op::Rem => format!("{J}::Val::Num(({a}).to_number() % ({b}).to_number())"),
                    Op::Coalesce => format!("(match {a} {{ {J}::Val::Null | {J}::Val::Undefined => {b}, value => value }})"),
                    Op::And => format!("(match {a} {{ value if value.truthy() => {b}, value => value }})"),
                    Op::Or => format!("(match {a} {{ value if value.truthy() => value, _ => {b} }})"),
                    Op::Eq => format!("{J}::Val::Bool({J}::strict_eq(&({a}), &({b})))"),
                    Op::Ne => format!("{J}::Val::Bool(!{J}::strict_eq(&({a}), &({b})))"),
                    Op::Lt => format!("{J}::Val::Bool({J}::lt(&({a}), &({b})))"),
                    Op::Le => format!("{J}::Val::Bool({J}::le(&({a}), &({b})))"),
                    Op::Gt => format!("{J}::Val::Bool({J}::gt(&({a}), &({b})))"),
                    Op::Ge => format!("{J}::Val::Bool({J}::ge(&({a}), &({b})))"),
                }
            }
            Expr::Path { root, segs, pos } => {
                if self.is_state(root, scope) {
                    let lit = self.state.iter().find(|(n, _)| n == root).unwrap().1.clone();
                    let mut code = if matches!(lit, Expr::Path { .. }) { format!("__initial_{root}.clone()") } else { state_val(&lit) };
                    for s in segs {
                        if s == "length" {
                            code = format!("{J}::Val::from_len(({code}).len())");
                        } else {
                            code = format!("({code}).get({})", rs_str(s));
                        }
                    }
                    return Ok(code);
                }
                let (segs, length) = match segs.split_last() {
                    Some((last, init)) if last == "length" => (init, true),
                    _ => (segs.as_slice(), false),
                };
                let path = match lookup(scope, root) {
                    Some(Binding::Param) => {
                        if !segs.is_empty() {
                            return Err(Diag::new(*pos, "a route parameter is a string and has no fields"));
                        }
                        format!("params.{}", raw_ident(root))
                    }
                    Some(Binding::Feedback | Binding::Values) => {
                        let error = matches!(lookup(scope, root), Some(Binding::Feedback));
                        // These expressions already produce owned Val instances. Borrowing
                        // a temporary via ToJs would outlive a ternary branch.
                        let value = if segs.is_empty() {
                            let method = if error { "form_errors" } else { "form_values" };
                            format!("{J}::Val::Bool(!ctx.{method}().is_empty())")
                        } else if segs.len() == 1 {
                            let which = if error { "error" } else { "value" };
                            format!("{J}::Val::Str(::std::borrow::Cow::Owned(ctx.form_field({which:?}, {})))", rs_str(&segs[0]))
                        } else {
                            return Err(Diag::new(*pos, format!("`{root}` has one field, the form control's name")));
                        };
                        return Ok(if length { format!("{J}::Val::from_len(({value}).len())") } else { value });
                    }
                    Some(Binding::StateItem | Binding::KeyedState { .. }) => {
                        let mut code = format!("v_{root}.clone()");
                        for s in segs {
                            code = format!("({code}).get({})", rs_str(s));
                        }
                        if length {
                            code = format!("{J}::Val::from_len(({code}).len())");
                        }
                        return Ok(code);
                    }
                    Some(_) => {
                        let mut path = format!("v_{root}");
                        for s in segs {
                            path.push('.');
                            path.push_str(&snake(s));
                        }
                        path
                    }
                    None => return Err(self.unknown(root, *pos)),
                };
                if length { format!("{J}::length(&{path})") } else { format!("{J}::ToJs::to_js(&{path})") }
            }
        })
    }

    /// Checks a native screen: every name an expression reads is in scope,
    /// and every `<DataSource>` is imported and takes arguments it can have.
    fn native_nodes(&mut self, nodes: &[Node], scope: &Scope) -> Result<(), Diag> {
        for node in nodes {
            match node {
                Node::Text(_) | Node::Html(_) => {}
                Node::Slot { pos, .. } => return Err(Diag::new(*pos, "`<slot>` belongs in `layout.native.perk` or a native component")),
                Node::Use { name, pos, .. } => return Err(self.unknown_component(name, *pos)),
                Node::Expr { expr, .. } => {
                    self.rs_val(expr, scope)?;
                }
                Node::Element(e) => {
                    for a in &e.attrs {
                        match &a.value {
                            AttrValue::Parts(parts) => {
                                for p in parts {
                                    if let Part::Expr(x) = p {
                                        self.rs_val(x, scope)?;
                                    }
                                }
                            }
                            AttrValue::Object { entries } => {
                                for (_, x) in entries {
                                    self.rs_val(x, scope)?;
                                }
                            }
                            // `native::check_view` checked the assignment and its names.
                            AttrValue::Handler { .. } | AttrValue::Bare | AttrValue::Static(_) => {}
                        }
                    }
                    self.native_nodes(&e.children, scope)?;
                }
                Node::If { branches, els, .. } => {
                    for (cond, body) in branches {
                        self.rs_val(cond, scope)?;
                        self.native_nodes(body, scope)?;
                    }
                    if let Some(body) = els {
                        self.native_nodes(body, scope)?;
                    }
                }
                Node::Each { expr, item, index, key, body, pos, .. } => {
                    let Expr::Path { root, pos: ppos, .. } = expr else {
                        return Err(Diag::new(*pos, "`{#each}` needs a list field, such as `data.items`"));
                    };
                    let from_state = self.is_state(root, scope);
                    if !from_state && lookup(scope, root).is_none() {
                        return Err(self.unknown(root, *ppos));
                    }
                    let mut inner = scope.clone();
                    inner.push((item.clone(), if from_state { Binding::StateItem } else { Binding::Loop }));
                    if let Some(i) = index {
                        inner.push((i.clone(), Binding::Index));
                    }
                    if let Some(k) = key {
                        self.rs_val(k, &inner)?;
                    }
                    self.native_nodes(body, &inner)?;
                }
                Node::Source { views, pos, .. } if views.stream => return Err(Diag::new(*pos, "native screens cannot stream HTML")),
                Node::Source { source, load, bind, body, pos, args, views, .. } => {
                    self.use_source(source, *load, args, *pos, scope, *load == Load::Client)?;
                    let binding = match load {
                        Load::Server => {
                            if !self.server_sources.contains(source) {
                                self.server_sources.push(source.clone());
                            }
                            Binding::ServerSource(source.clone())
                        }
                        Load::Client => {
                            self.client_sources.insert(source.clone());
                            Binding::ClientSource(source.clone())
                        }
                    };
                    let mut inner = scope.clone();
                    inner.push((bind.clone(), binding));
                    if let Some(interval) = &views.interval {
                        self.rs_val(interval, &inner)?;
                    }
                    self.native_nodes(body, &inner)?;
                }
            }
        }
        Ok(())
    }

    fn rs_nodes(&mut self, nodes: &[Node], scope: &Scope, out: &mut String) -> Result<(), Diag> {
        for n in nodes {
            self.rs_node(n, scope, out)?;
        }
        Ok(())
    }

    fn rs_node(&mut self, node: &Node, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        if let Some(layer) = self.head_layer {
            return self.rs_head_node(node, layer, scope, out);
        }
        if self.in_head_element && !matches!(node, Node::Text(_)) && self.is_dynamic(node, scope) {
            return Err(head_is_static(node));
        }
        if let Node::Text(t) = node {
            if crate::testing::component_marker(t, &mut self.probes, out, false) { return Ok(()); }
            let _ = writeln!(out, "out.push_str({});", rs_str(t));
            return Ok(());
        }
        if let Node::Html(html) = node {
            let _ = writeln!(out, "out.push_str({});", rs_str(html));
            return Ok(());
        }
        if let Node::Slot { pos, .. } = node {
            return Err(Diag::new(*pos, "`<slot>` belongs in `layout.perk` or a component"));
        }
        if let Node::Use { name, pos, .. } = node {
            return Err(self.unknown_component(name, *pos));
        }
        if let Node::Expr { expr: Expr::Path { root, pos, .. }, raw: true, .. } = node {
            self.check_raw(root, *pos, scope)?;
        }
        if !self.is_dynamic(node, scope) {
            return self.rs_inner(node, scope, out);
        }
        let key = self.js_block(node, scope)?;
        self.ssr_scope(&key, node, scope, out)?;
        let _ = writeln!(out, "out.push_str(\"<!--perk:{key}-->\");");
        self.rs_inner(node, scope, out)?;
        let _ = writeln!(out, "out.push_str(\"<!--/perk:{key}-->\");");
        Ok(())
    }

    /// Renders a node's initial HTML, ignoring whether the node itself is a block.
    fn rs_inner(&mut self, node: &Node, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        match node {
            Node::Text(_) | Node::Slot { .. } | Node::Use { .. } | Node::Html(_) => unreachable!(),
            Node::Expr { expr, raw, .. } => {
                let f = if *raw { "raw" } else { "text" };
                let _ = writeln!(out, "::perk::js::{f}(&mut out, &{});", self.rs_val(expr, scope)?);
            }
            Node::Element(e) => self.rs_element(e, scope, out)?,
            Node::If { id, branches, els, arm_positions } => {
                for (i, (cond, body)) in branches.iter().enumerate() {
                    let kw = if i == 0 { "if" } else { "} else if" };
                    let _ = writeln!(out, "{kw} ({}).truthy() {{", self.rs_val(cond, scope)?);
                    if let Some(probes) = &mut self.probes {
                        let key = format!("{id}.{}", i);
                        let point = probes.add("branches", &key, arm_positions[i], if i == 0 { "if" } else { "else if" });
                        crate::testing::emit(out, &point, false);
                    }
                    self.rs_nodes(body, scope, out)?;
                }
                if let Some(body) = els {
                    out.push_str("} else {\n");
                    if let Some(probes) = &mut self.probes {
                        let key = format!("{id}.{}", branches.len());
                        let point = probes.add("branches", &key, arm_positions[branches.len()], "else");
                        crate::testing::emit(out, &point, false);
                    }
                    self.rs_nodes(body, scope, out)?;
                }
                out.push_str("}\n");
            }
            Node::Each { id, expr, item, index, key, body, pos, .. } => {
                if self.probes.is_some() {
                    out.push_str("{ let mut __perk_rows = false;\n");
                }
                let Expr::Path { root, segs, pos: ppos } = expr else {
                    return Err(Diag::new(*pos, "`{#each}` needs a list field, such as `data.items`"));
                };
                let from_state = self.is_state(root, scope);
                if !from_state && lookup(scope, root).is_none() {
                    return Err(self.unknown(root, *ppos));
                }
                let idx = index.as_deref().map_or("_".to_owned(), |i| format!("v_{i}"));
                let mut inner = scope.clone();
                if from_state {
                    let val = self.rs_val(expr, scope)?;
                    let _ = writeln!(out, "for ({idx}, v_{item}) in ({val}).items().iter().enumerate() {{");
                    let binding = drafts::row_binding(expr, item, key.as_ref());
                    if let Binding::KeyedState { list, key } = &binding {
                        if let Some(previous) = self.draft_keys.insert(list.clone(), key.clone())
                            && previous != *key && self.state.iter().any(|(n, e)| n == list && matches!(e, Expr::Path { .. })) {
                            return Err(Diag::new(*pos, format!("use the same stable key for each view of `{list}`")));
                        }
                    }
                    inner.push((item.clone(), binding));
                } else {
                    let mut path = format!("v_{root}");
                    for s in segs {
                        path.push('.');
                        path.push_str(&snake(s));
                    }
                    let _ = writeln!(out, "for ({idx}, v_{item}) in (&{path}).into_iter().enumerate() {{");
                    inner.push((item.clone(), Binding::Loop));
                }
                if let Some(i) = index {
                    inner.push((i.clone(), Binding::Index));
                }
                if let Some(k) = key {
                    let _ = writeln!(out, "out.push_str(\"<span data-perk-key=\\\"\");");
                    let _ = writeln!(out, "::perk::js::text(&mut out, &{});", self.rs_val(k, &inner)?);
                    out.push_str("out.push_str(\"\\\" style=\\\"display:contents\\\">\");\n");
                }
                if self.probes.is_some() {
                    out.push_str("__perk_rows = true;\n");
                }
                self.rs_nodes(body, &inner, out)?;
                if key.is_some() {
                    out.push_str("out.push_str(\"</span>\");\n");
                }
                out.push_str("}\n");
                if let Some(probes) = &mut self.probes {
                    let rows = probes.add("loops", &format!("{id}.rows"), *pos, "populated");
                    let empty = probes.add("loops", &format!("{id}.empty"), *pos, "empty");
                    out.push_str("if __perk_rows {\n");
                    crate::testing::emit(out, &rows, false);
                    out.push_str("} else {\n");
                    crate::testing::emit(out, &empty, false);
                    out.push_str("} }\n");
                }
            }
            Node::Source { views, .. } if views.stream => self.stream_section(node, scope, out)?,
            Node::Source { source, load: Load::Server, bind, body, pos, args, views, .. } => {
                for key in &views.depends {
                    self.dependencies.entry(key.clone()).or_default().insert(source.clone());
                }
                self.use_source(source, Load::Server, args, *pos, scope, false)?;
                if !self.server_sources.contains(source) {
                    self.server_sources.push(source.clone());
                }
                let _ = writeln!(out, "{{ let v_{bind} = &src_{source};");
                let mut inner = scope.clone();
                inner.push((bind.clone(), Binding::ServerSource(source.clone())));
                self.rs_nodes(body, &inner, out)?;
                out.push_str("}\n");
            }
            Node::Source { id, pos, load: Load::Client, views, .. } => {
                if let Some(nodes) = &views.pending {
                    if let Some(probes) = &mut self.probes {
                        let point = probes.add("loading", &id.to_string(), *pos, "pending");
                        crate::testing::emit(out, &point, false);
                    }
                    return self.rs_nodes(nodes, scope, out);
                }
                // The browser fills this region after it fetches the source.
                out.push_str("out.push_str(\"<p class=\\\"perk-loading\\\" aria-busy=\\\"true\\\">Loading…</p>\");\n");
            }
        }
        Ok(())
    }

    fn binding<'e>(&self, e: &'e Element, scope: &Scope) -> Result<Option<&'e Expr>, Diag> {
        let Some(a) = e.attrs.iter().find(|a| a.name.starts_with("bind:")) else { return Ok(None) };
        if let AttrValue::Parts(parts) = &a.value
            && let [Part::Expr(expr @ Expr::Path { root, segs, .. })] = parts.as_slice()
        {
            if segs.is_empty() && self.is_state(root, scope) { return Ok(Some(expr)); }
            if let Some(Binding::KeyedState { key, .. }) = lookup(scope, root)
                && segs.len() == 1 && segs[0] != *key {
                return Ok(Some(expr));
            }
            if !segs.is_empty() {
                return Err(Diag::new(e.pos, "bind to a single $state name or a non-key field of a keyed state row"));
            }
        }
        Err(Diag::new(e.pos, format!("{} needs a writable `$state` variable", a.name)))
    }

    fn record_form(&mut self, e: &Element) {
        self.post_form = true;
        if let Some(a) = e.attrs.iter().find(|a| a.name == "data-perk-enhance") {
            self.enhanced = true;
            self.uses_reload |= matches!(a.value, AttrValue::Static(_));
        }
    }

    // Resolve dynamic keys only from a local state object. Never project
    // a whole resolver result just to discover its keys at runtime.
    fn element_spread<'e>(&self, e: &'e Element, scope: &Scope) -> Result<(&'e Expr, Vec<String>), Diag> {
        let mut spreads = e.attrs.iter().filter(|a| a.name == "...");
        let a = spreads.next().unwrap();
        if let Some(extra) = spreads.next() {
            return Err(Diag::new(extra.pos, "use one dynamic attribute spread per element"));
        }
        if let AttrValue::Parts(parts) = &a.value
            && let [Part::Expr(expr @ Expr::Path {root, ..})] = parts.as_slice()
            && self.is_state(root, scope)
            && self.state.iter().any(|(name, initial)| name == root && matches!(initial, Expr::Obj(_) | Expr::Null))
        {
            let taken = e.attrs.iter().filter(|a| a.name != "...")
                .map(|a| a.name.strip_prefix("bind:").unwrap_or(&a.name).to_ascii_lowercase()).collect();
            return Ok((expr, taken));
        }
        Err(Diag::new(a.pos, "dynamic attributes need a local $state object")
            .help("spread a literal object to select specific resolver fields"))
    }

    fn rs_element(&mut self, e: &Element, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        self.persistent_layout |= e.attrs.iter().any(|a| a.name == "data-perk-persist");
        match e.tag.as_str() {
            "head" => {
                let saved = self.head_layer.replace(layer_of(e));
                let r = self.rs_nodes(&e.children, scope, out);
                self.head_layer = saved;
                return r;
            }
            "html" | "body" => {
                let layer = layer_of(e);
                for a in e.attrs.iter().filter(|a| a.name != LAYER_ATTR) {
                    out.push_str("{ let mut out = ::std::string::String::new();\n");
                    self.rs_attr(&a.name, &a.value, scope, out)?;
                    let _ = writeln!(out, "__head.{}_attr({layer}, {}, out); }}", e.tag, rs_str(&a.name));
                }
                return Ok(());
            }
            _ => {}
        }
        let _ = writeln!(out, "out.push_str(\"<{}\");", e.tag);
        if let ScopeMark::Scoped(id) = &e.scope {
            let _ = writeln!(out, "out.push_str({});", rs_str(&format!(" data-perk=\"{id}\"")));
        }
        let binding = self.binding(e, scope)?;
        if binding.is_some() && (matches!(binding, Some(Expr::Path { segs, .. }) if !segs.is_empty()) || e.attrs.iter().filter(|a| matches!(a.value, AttrValue::Parts(_))).count() > 1) {
            out.push_str("out.push_str(\" data-perk-bound\");\n");
        }
        let mut handlers = Vec::new();
        let mut handler_keys = Vec::new();
        for (ai, a) in e.attrs.iter().enumerate() {
            match &a.value {
                _ if a.name == "..." => {
                    let (expr, taken) = self.element_spread(e, scope)?;
                    let names = taken.iter().map(|n| rs_str(n)).collect::<Vec<_>>().join(",");
                    let _ = writeln!(out, "::perk::js::spread_attrs(&mut out, &{}, &[{names}]);", self.rs_val(expr, scope)?);
                }
                AttrValue::Handler { js, pos } => {
                    let key = self.handler(e.id, ai, &a.name, js, *pos, scope)?;
                    self.ssr_scope_handler(&key, js, *pos, scope)?;
                    handlers.push(format!("{}:{key}", &a.name[2..]));
                    handler_keys.push(key);
                }
                _ if e.tag == "textarea" && a.name == "bind:value" => {}
                v => self.rs_attr(a.name.strip_prefix("bind:").unwrap_or(&a.name), v, scope, out)?,
            }
        }
        if !handlers.is_empty() {
            let _ = writeln!(out, "out.push_str({});", rs_str(&format!(" data-perk-on=\"{}\"", handlers.join(" "))));
            if let Some(probes) = &self.probes {
                let _ = writeln!(out, "out.push_str({});", rs_str(&probes.attribute(&handler_keys)));
            }
            self.write_row(out, &handler_keys, scope);
        }
        out.push_str("out.push_str(\">\");\n");
        if is_post_form(e) {
            self.record_form(e);
            out.push_str("out.push_str(\"<input type=\\\"hidden\\\" name=\\\"_csrf\\\" value=\\\"\");\n");
            out.push_str("::perk::js::escape_into(&mut out, &ctx.csrf_token());\n");
            out.push_str("out.push_str(\"\\\">\");\n");
        }
        if e.tag == "textarea" && let Some(expr) = binding {
            let _ = writeln!(out, "::perk::js::text(&mut out, &{});", self.rs_val(expr, scope)?);
        }
        if !e.void {
            self.rs_nodes(&e.children, scope, out)?;
            let _ = writeln!(out, "out.push_str(\"</{}>\");", e.tag);
        }
        Ok(())
    }

    /// Writes one attribute that is not an event handler.
    fn rs_attr(&self, name: &str, value: &AttrValue, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        match value {
            AttrValue::Bare => {
                let _ = writeln!(out, "out.push_str({});", rs_str(&format!(" {name}")));
            }
            AttrValue::Static(v) => {
                let _ = writeln!(out, "out.push_str({});", rs_str(&static_attr(name, v)));
            }
            AttrValue::Parts(parts) => {
                if let [Part::Expr(x)] = parts.as_slice() {
                    let _ = writeln!(out, "::perk::js::attr(&mut out, {}, &{});", rs_str(name), self.rs_val(x, scope)?);
                } else {
                    let _ = writeln!(out, "out.push_str({});", rs_str(&format!(" {name}=\"")));
                    for p in parts {
                        match p {
                            Part::Text(t) => {
                                let _ = writeln!(out, "out.push_str({});", rs_str(&t.replace('"', "&quot;")));
                            }
                            Part::Expr(x) => {
                                let _ = writeln!(out, "::perk::js::text(&mut out, &{});", self.rs_val(x, scope)?);
                            }
                        }
                    }
                    out.push_str("out.push_str(\"\\\"\");\n");
                }
            }
            AttrValue::Handler { pos, .. } => return Err(Diag::new(*pos, format!("`{name}` cannot go here"))),
            // Only a native `<Button fields>` reaches here, and a web page cannot use one.
            AttrValue::Object { .. } => {}
        }
        Ok(())
    }

    /// A node inside `<head>`: each element is rendered on its own and handed
    /// to the page's `Head`, which keeps one per key.
    fn rs_head_node(&mut self, node: &Node, layer: usize, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        if matches!(node, Node::Text(_)) {
            return Ok(());
        }
        if self.is_dynamic(node, scope) {
            return Err(head_is_static(node));
        }
        let Node::Element(e) = node else {
            return self.rs_inner(node, scope, out);
        };
        if let Some(a) = e.attrs.iter().find(|a| matches!(a.value, AttrValue::Handler { .. })) {
            let AttrValue::Handler { pos, .. } = &a.value else { unreachable!() };
            return Err(Diag::new(*pos, format!("`<{}>` in `<head>` cannot take an event handler", e.tag)));
        }
        let saved = self.head_layer.take();
        self.in_head_element = true;
        let r = self.rs_head_element(e, layer, scope, out);
        self.in_head_element = false;
        self.head_layer = saved;
        r
    }

    fn rs_head_element(&mut self, e: &Element, layer: usize, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        let static_value = |name: &str| {
            e.attrs.iter().find(|a| a.name == name).and_then(|a| match &a.value {
                AttrValue::Static(v) => Some(v.as_str()),
                _ => None,
            })
        };
        out.push_str("{ let mut out = ::std::string::String::new();\n");
        if e.tag == "title" {
            let template = match e.attrs.iter().find(|a| a.name == "template") {
                None => None,
                Some(a) => match &a.value {
                    AttrValue::Static(v) if v.contains("%s") => Some(v.clone()),
                    _ => return Err(Diag::new(attr_pos(e), "`template` is written out and holds `%s`, such as `template=\"%s · My site\"`")),
                },
            };
            if let Some(a) = e.attrs.iter().find(|a| a.name != "template") {
                return Err(Diag::new(attr_pos(e), format!("`<title>` takes no `{}` attribute", a.name)));
            }
            self.rs_nodes(&e.children, scope, out)?;
            let template = template.map_or("None".to_owned(), |t| format!("Some({})", rs_str(&t)));
            let _ = writeln!(out, "__head.title({layer}, {template}, out); }}");
            return Ok(());
        }
        let key = static_value("key").map(|k| format!("key:{k}")).or_else(|| match e.tag.as_str() {
            "base" => Some("base".into()),
            "meta" if e.attrs.iter().any(|a| a.name == "charset") => Some("charset".into()),
            "meta" => ["name", "property", "http-equiv"].iter().find_map(|n| static_value(n).map(|v| format!("meta:{n}:{v}"))),
            "link" if !e.attrs.iter().any(|a| a.name == "sizes") => match static_value("rel") {
                Some(rel @ ("canonical" | "icon" | "manifest")) => Some(format!("link:{rel}")),
                _ => None,
            },
            _ => None,
        });
        let mut el = e.clone();
        el.attrs.retain(|a| a.name != "key");
        el.scope = ScopeMark::Plain;
        self.rs_element(&el, scope, out)?;
        let key = key.map_or("None".to_owned(), |k| format!("Some({})", rs_str(&k)));
        let _ = writeln!(out, "__head.push({layer}, {key}, out); }}");
        Ok(())
    }

    // ------------------------------------------------- server → browser handoff

    /// Collects the names a subtree reads from outside itself, with the first
    /// field read on each (`data.displayName` → (`data`, `displayName`)).
    fn free_refs(&self, nodes: &[&Node], bound: &mut Vec<String>, out: &mut Vec<(String, Option<String>, usize)>) {
        let push_expr = |e: &Expr, bound: &Vec<String>, out: &mut Vec<(String, Option<String>, usize)>| {
            let mut v = Vec::new();
            e.paths(&mut v);
            let pos = match e {
                Expr::Path { pos, .. } => *pos,
                _ => 0,
            };
            for (r, f) in v {
                if !bound.contains(&r) {
                    out.push((r, f, pos));
                }
            }
        };
        for node in nodes {
            match node {
                Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
                Node::Use { attrs, children, .. } => {
                    for a in attrs {
                        match &a.value {
                            AttrValue::Parts(parts) => {
                                for p in parts {
                                    if let Part::Expr(x) = p {
                                        push_expr(x, bound, out);
                                    }
                                }
                            }
                            AttrValue::Handler { js, pos } => {
                                for u in script::idents(js) {
                                    if !bound.contains(&u.name) {
                                        out.push((u.name, u.field, *pos));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    self.free_refs(&children.iter().collect::<Vec<_>>(), bound, out);
                }
                Node::Expr { expr, .. } => push_expr(expr, bound, out),
                Node::Element(e) => {
                    for a in &e.attrs {
                        match &a.value {
                            AttrValue::Parts(parts) => {
                                for p in parts {
                                    if let Part::Expr(x) = p {
                                        push_expr(x, bound, out);
                                    }
                                }
                            }
                            AttrValue::Handler { js, pos } => {
                                for u in script::idents(js) {
                                    if !bound.contains(&u.name) {
                                        out.push((u.name, u.field, *pos));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    self.free_refs(&e.children.iter().collect::<Vec<_>>(), bound, out);
                }
                Node::If { branches, els, .. } => {
                    for (c, body) in branches {
                        push_expr(c, bound, out);
                        self.free_refs(&body.iter().collect::<Vec<_>>(), bound, out);
                    }
                    if let Some(body) = els {
                        self.free_refs(&body.iter().collect::<Vec<_>>(), bound, out);
                    }
                }
                Node::Each { expr, item, index, body, .. } => {
                    push_expr(expr, bound, out);
                    let n = bound.len();
                    bound.push(item.clone());
                    bound.extend(index.clone());
                    self.free_refs(&body.iter().collect::<Vec<_>>(), bound, out);
                    bound.truncate(n);
                }
                Node::Source { bind, body, args, .. } => {
                    for (_, e) in args {
                        push_expr(e, bound, out);
                    }
                    let n = bound.len();
                    bound.push(bind.clone());
                    self.free_refs(&body.iter().collect::<Vec<_>>(), bound, out);
                    bound.truncate(n);
                }
            }
        }
    }

    /// Records how the browser rebuilds the scope of a server-rendered block or
    /// handler, and which server-loaded fields it must therefore receive.
    fn handoff(&mut self, key: &str, refs: Vec<(String, Option<String>, usize)>, scope: &Scope, row: bool) -> Result<(), Diag> {
        let mut entries = Vec::new();
        if row { entries.push("...JSON.parse(n.previousSibling.data)".into()); }
        for (root, _field, pos) in refs {
            match lookup(scope, &root) {
                Some(Binding::ServerSource(src)) => {
                    self.browser_shapes.entry(src.clone()).or_default();
                    let entry = format!("{root}: P.s[{}]", js_str(src));
                    if !entries.contains(&entry) {
                        entries.push(entry);
                    }
                }
                Some(Binding::Param) => {
                    self.param_in_js = true;
                    let entry = format!("{root}: P.params[{}]", js_str(&root));
                    if !entries.contains(&entry) {
                        entries.push(entry);
                    }
                }
                Some(Binding::Loop | Binding::StateItem | Binding::KeyedState { .. } | Binding::Index) => {
                    debug_assert!(row, "missing loop scope");
                }
                Some(Binding::Markdown) => {
                    return Err(Diag::new(pos, format!("`{root}` is written when the page is rendered, so the browser cannot see it here"))
                        .help("markdown fields are server-rendered; move this interaction outside the block"));
                }
                Some(Binding::Feedback | Binding::Values) => {
                    self.form_in_js = true;
                    let entry = format!("{root}: P.{root}");
                    if !entries.contains(&entry) {
                        entries.push(entry);
                    }
                }
                Some(Binding::ClientSource(_)) | None => {}
            }
        }
        let args = if row { "P,n" } else { "P" };
        // Browser adoption already defaults to an empty block scope.
        if entries.is_empty() && key.starts_with('b') {
            return Ok(());
        }
        self.ssr_scopes.insert(key.to_owned(), format!("({args}) => ({{ {} }})", entries.join(", ")));
        Ok(())
    }

    fn ssr_scope(&mut self, key: &str, node: &Node, scope: &Scope, out: &mut String) -> Result<(), Diag> {
        let mut refs = Vec::new();
        self.free_refs(&[node], &mut Vec::new(), &mut refs);
        // A block key identifies compiled code, not a particular iteration.
        // Capture only the fields read by this occurrence next to its marker.
        let mut locals: Aliases = scope.iter().map(|(name, kind)| {
            let local = matches!(kind, Binding::Loop | Binding::StateItem | Binding::KeyedState { .. } | Binding::Index);
            (name.clone(), local.then(|| (format!("@row:{name}"), Vec::new())))
        }).collect();
        let mut rows = BTreeMap::new();
        if locals.iter().any(|(_, path)| path.is_some()) {
            reads(std::slice::from_ref(node), &mut locals, &mut rows);
            // A nested client DataSource also records its own projection.
            // It has no Rust local and may share a name with a loop binding.
            rows.retain(|name, _| name.starts_with("@row:"));
        }
        self.handoff(key, refs, scope, !rows.is_empty())?;
        if !rows.is_empty() {
            let mut parts = Vec::new();
            for (alias, shape) in rows {
                let name = alias.trim_start_matches("@row:");
                let value = match lookup(scope, name) {
                    Some(Binding::Index) => format!("::perk::__private::serde_json::json!(v_{name})"),
                    Some(Binding::StateItem | Binding::KeyedState { .. }) => format!("::perk::js::json_val(v_{name})"),
                    _ => format!("::perk::__private::serde_json::to_value(v_{name}).unwrap_or_default()"),
                };
                parts.push(format!("({}, ::perk::project(&{value}, &{}))", rs_str(name), shape.rust()));
            }
            let _ = writeln!(out, "out.push_str(&::perk::js::row_comment(&[{}]));", parts.join(", "));
        }
        let mut shapes = BTreeMap::new();
        reads(std::slice::from_ref(node), &mut Self::server_aliases(scope), &mut shapes);
        self.add_browser_shapes(shapes);
        Ok(())
    }

    fn ssr_scope_handler(&mut self, key: &str, js: &str, pos: usize, scope: &Scope) -> Result<(), Diag> {
        let refs: Vec<(String, Option<String>, usize)> = script::idents(js).into_iter().map(|u| (u.name, u.field, pos)).collect();
        let mut row = BTreeMap::new();
        let mut page_refs = Vec::new();
        for (root, field, pos) in refs {
            match lookup(scope, &root) {
                Some(Binding::KeyedState { key, .. }) => note_row(&mut row, &root, Some(key)),
                Some(Binding::Loop | Binding::StateItem | Binding::Index) => note_row(&mut row, &root, field.as_deref()),
                _ => page_refs.push((root, field, pos)),
            }
        }
        if !row.is_empty() {
            self.row_reads.insert(key.to_owned(), row);
        }
        self.handoff(key, page_refs, scope, false)?;
        let mut shapes = BTreeMap::new();
        handler_reads(js, &Self::server_aliases(scope), &mut shapes);
        self.add_browser_shapes(shapes);
        Ok(())
    }

    /// `data-perk-row` is the loop values this element's handlers read, so one
    /// shared function can tell the rows apart when the click arrives.
    fn write_row(&self, out: &mut String, keys: &[String], scope: &Scope) {
        let mut merged = BTreeMap::new();
        for key in keys {
            if let Some(reads) = self.row_reads.get(key) {
                for (name, read) in reads {
                    merge_row(&mut merged, name, read);
                }
            }
        }
        if merged.is_empty() {
            return;
        }
        let mut parts = Vec::new();
        for (name, read) in &merged {
            let fields = match read {
                RowRead::Whole => "&[]".to_owned(),
                RowRead::Fields(fs) => {
                    let listed = fs.iter().map(|f| rs_str(f)).collect::<Vec<_>>().join(", ");
                    format!("&[{listed}]")
                }
            };
            let value = match lookup(scope, name) {
                Some(Binding::Index) => format!("::perk::__private::serde_json::json!(v_{name})"),
                Some(Binding::StateItem | Binding::KeyedState { .. }) => format!("::perk::js::row_fields(&::perk::js::json_val(v_{name}), {fields})"),
                _ => format!("::perk::js::row_fields(&::perk::__private::serde_json::to_value(v_{name}).unwrap_or(::perk::__private::serde_json::Value::Null), {fields})"),
            };
            parts.push(format!("({}, {value})", rs_str(name)));
        }
        out.push_str("out.push_str(\" data-perk-row=\\\"\");\n");
        let _ = writeln!(out, "::perk::js::escape_into(&mut out, &::perk::js::row_json(&[{}]));", parts.join(", "));
        out.push_str("out.push_str(\"\\\"\");\n");
    }

    /// The bindings in `scope` that hold server-loaded data.
    fn server_aliases(scope: &Scope) -> Aliases {
        scope
            .iter()
            .map(|(n, b)| match b {
                Binding::ServerSource(src) => (n.clone(), Some((src.clone(), Vec::new()))),
                _ => (n.clone(), None),
            })
            .collect()
    }

    /// Keeps the shapes of server-loaded sources a browser block reads.
    fn add_browser_shapes(&mut self, shapes: BTreeMap<String, Shape>) {
        for (src, shape) in shapes {
            if let Some(mine) = self.browser_shapes.get_mut(&src) {
                mine.merge(&shape);
            }
        }
    }

    // ----------------------------------------------------------- JavaScript

    // Read locals from the block's scope object. A row named c, r or h
    // must not shadow the render parameters, accumulator or patch helpers.
    fn js_val(&self, e: &Expr, scope: &Scope, cvar: &str) -> Result<String, Diag> {
        Ok(match e {
            Expr::Str(s) => js_str(s),
            Expr::Num(n) => format!("{n}"),
            Expr::Bool(b) => b.to_string(),
            Expr::Null => "null".into(),
            Expr::List(xs) => {
                let parts = xs.iter().map(|x| self.js_val(x, scope, cvar)).collect::<Result<Vec<_>, _>>()?;
                format!("[{}]", parts.join(", "))
            }
            Expr::Obj(fs) => {
                let mut parts = Vec::new();
                for (k, v) in fs {
                    parts.push(format!("{}: {}", js_str(k), self.js_val(v, scope, cvar)?));
                }
                format!("{{{}}}", parts.join(", "))
            }
            Expr::Cond(test, yes, no) => format!("(({}) ? ({}) : ({}))", self.js_val(test, scope, cvar)?, self.js_val(yes, scope, cvar)?, self.js_val(no, scope, cvar)?),
            Expr::Optional(x) => self.js_val(x, scope, cvar)?,
            Expr::Math(op, x) => {
                self.check_operand(x, scope)?;
                format!("globalThis.Math.{}({})", op.name(), self.js_val(x, scope, cvar)?)
            }
            Expr::Not(x) => format!("!({})", self.js_val(x, scope, cvar)?),
            Expr::Bin(op, a, b) => {
                self.check_helper(*op, a, b, scope)?;
                let (a, b) = (self.js_val(a, scope, cvar)?, self.js_val(b, scope, cvar)?);
                match op {
                    Op::Min => format!("globalThis.Math.min({a}, {b})"),
                    Op::Max => format!("globalThis.Math.max({a}, {b})"),
                    Op::Includes => format!("({a}).includes({b})"),
                    Op::Add => format!("(({a}) + ({b}))"),
                    Op::Sub => format!("(({a}) - ({b}))"),
                    Op::Mul => format!("(({a}) * ({b}))"),
                    Op::Div => format!("(({a}) / ({b}))"),
                    Op::Rem => format!("(({a}) % ({b}))"),
                    Op::Coalesce => format!("(({a}) ?? ({b}))"),
                    Op::And => format!("(({a}) && ({b}))"),
                    Op::Or => format!("(({a}) || ({b}))"),
                    Op::Eq => format!("(({a}) === ({b}))"),
                    Op::Ne => format!("(({a}) !== ({b}))"),
                    Op::Lt => format!("(({a}) < ({b}))"),
                    Op::Le => format!("(({a}) <= ({b}))"),
                    Op::Gt => format!("(({a}) > ({b}))"),
                    Op::Ge => format!("(({a}) >= ({b}))"),
                }
            }
            Expr::Path { root, segs, pos } => {
                if lookup(scope, root).is_some_and(|b| matches!(b, Binding::Markdown)) {
                    return Err(Diag::new(*pos, format!("`{root}` is written when the page is rendered, so the browser cannot see it here"))
                        .help("markdown fields are server-rendered; move this interaction outside the block"));
                }
                let base = if self.is_state(root, scope) {
                    format!("$s.{root}")
                } else if lookup(scope, root).is_some() {
                    format!("{cvar}.{root}")
                } else {
                    return Err(self.unknown(root, *pos));
                };
                // Optional chaining keeps a missing intermediate value as `undefined`,
                // which renders as empty text, as on the server.
                std::iter::once(base).chain(segs.iter().cloned()).collect::<Vec<_>>().join("?.")
            }
        })
    }

    fn destructure(scope: &Scope, cvar: &str) -> String {
        let mut names: Vec<&str> = Vec::new();
        for (n, _) in scope.iter().rev() {
            if !names.contains(&n.as_str()) {
                names.push(n);
            }
        }
        if names.is_empty() { String::new() } else { format!("const {{ {} }} = {cvar}; ", names.join(", ")) }
    }

    // Keep nested blocks and handler registrations alive. Form properties,
    // composed attributes and framework-owned metadata need reconciliation.
    fn attribute_patch(&self, e: &Element, scope: &Scope) -> Result<String, Diag> {
        let mut calls = String::new();
        let mut seen = BTreeSet::new();
        for a in &e.attrs {
            if !seen.insert(a.name.to_ascii_lowercase()) || a.name.starts_with("bind:") {
                return Ok(String::new());
            }
            let AttrValue::Parts(parts) = &a.value else { continue };
            let [Part::Expr(expr)] = parts.as_slice() else { return Ok(String::new()) };
            let name = a.name.as_str();
            if !matches!(name, "title" | "alt" | "placeholder" | "disabled" | "readonly" | "required" | "hidden" | "inert" | "role" | "tabindex")
                && !name.starts_with("aria-") && !(name.starts_with("data-") && !name.starts_with("data-perk")) {
                return Ok(String::new());
            }
            if self.uses_state(expr, scope) {
                let _ = write!(calls, "$a({},{},$e);", js_str(name), self.js_val(expr, scope, "c")?);
            }
        }
        if calls.is_empty() { return Ok(String::new()); }
        Ok(format!("patch:($e,c,$a)=>{{{calls}}}, "))
    }

    /// Registers the browser render function for a block and returns its key.
    fn js_block(&mut self, node: &Node, scope: &Scope) -> Result<String, Diag> {
        let key = format!("b{}", Self::node_id(node));
        if self.blocks.contains_key(&key) {
            return Ok(key);
        }
        self.blocks.insert(key.clone(), String::new());
        let mut body = String::new();
        let entry = match node {
            Node::Source { source, load: Load::Client, bind, body: children, pos, args, views, .. } => {
                for key in &views.depends {
                    self.dependencies.entry(key.clone()).or_default().insert(source.clone());
                }
                self.use_source(source, Load::Client, args, *pos, scope, false)?;
                self.client_sources.insert(source.clone());
                // Arguments that read `$state` are sent by the browser, so the
                // block loads again when that state changes.
                let state_args = self.state_args(args);
                let arg_exprs: Vec<&Expr> = state_args.iter().map(|(_, e)| e).collect();
                let deps = self.state_deps(&arg_exprs, scope);
                let mut args_js = String::new();
                for (slot, nodes) in [("pending", &views.pending), ("failure", &views.failure)] {
                    if let Some(nodes) = nodes {
                        let mut html = String::new();
                        if let Some(probes) = &mut self.probes {
                            let kind = if slot == "pending" { "loading" } else { "errors" };
                            let point = probes.add(kind, &Self::node_id(node).to_string(), *pos, slot);
                            crate::testing::emit(&mut html, &point, true);
                        }
                        self.js_nodes(nodes, scope, "c", &mut html)?;
                        let _ = write!(args_js, "{slot}: () => {{ let h = \"\";\n{html}return h; }}, ");
                    }
                }
                if !state_args.is_empty() {
                    let mut fields = Vec::new();
                    for (n, e) in &state_args {
                        fields.push(format!("{}: {}", js_str(n), self.js_val(e, scope, "c")?));
                    }
                    let _ = write!(args_js, "args: (c) => {{ return {{ {} }}; }}, ", fields.join(", "));
                }
                let mut inner = scope.clone();
                inner.push((bind.clone(), Binding::ClientSource(source.clone())));
                self.js_nodes(children, &inner, "c", &mut body)?;
                format!(
                    "{{ deps: [{}], source: {}, bind: {}, {args_js}render: (c, r) => {{ let h = \"\";\n{body}return h; }} }}",
                    deps.iter().map(|d| js_str(d)).collect::<Vec<_>>().join(", "),
                    js_str(source),
                    js_str(bind)
                )
            }
            Node::Expr { expr, raw: false, .. } => {
                let deps = self.state_deps(&[expr], scope);
                format!("{{ deps: [{}], patch:\"text\", render:(c,r)=>r.esc({})}}",
                    deps.iter().map(|d| js_str(d)).collect::<Vec<_>>().join(","), self.js_val(expr, scope, "c")?)
            }
            _ => {
                let deps = self.state_deps(&Self::own_exprs(node), scope);
                self.js_inner(node, scope, "c", &mut body)?;
                // Replacing an editing control destroys IME composition, the
                // caret and partial numbers ("12."). Patch plain bindings in place.
                let mut patch = String::new();
                if let Node::Element(e) = node
                    && let Some(value) = self.binding(e, scope)?
                    && Self::own_exprs(node).len() == 1 {
                    let state = self.js_val(value, scope, "c")?;
                    patch = if e.attrs.iter().any(|a| a.name == "bind:checked") {
                        format!("patch: el => {{ el.checked = !!{state}; }}, ")
                    } else {
                        format!("patch: el => {{ const v = String({state} ?? \"\"); if (el.value !== v) el.value = v; }}, ")
                    };
                } else if let Node::Element(e) = node {
                    patch = self.attribute_patch(e, scope)?;
                }
                let mut args = "c, r";
                if let Node::Each { expr, item, key, .. } = node
                    && let Binding::KeyedState { list, key } = drafts::row_binding(expr, item, key.as_ref())
                    && self.is_state(&list, scope) {
                    let _ = write!(patch, "keyed: [{}, {}], ", js_str(&list), js_str(&key));
                    args = "c, r, only";
                }
                format!("{{ deps: [{}], {patch}render: ({args}) => {{ let h = \"\";\n{body}return h; }} }}", deps.iter().map(|d| js_str(d)).collect::<Vec<_>>().join(", "))
            }
        };
        self.blocks.insert(key.clone(), entry);
        Ok(key)
    }

    fn handler(&mut self, el: usize, attr: usize, name: &str, js: &str, _pos: usize, scope: &Scope) -> Result<String, Diag> {
        if let Some(k) = self.handler_keys.get(&(el, attr)) {
            return Ok(k.clone());
        }
        let key = format!("h{}", self.handlers.len());
        let names: Vec<String> = self.state.iter().map(|(n, _)| n.clone()).collect();
        let shadowed: Vec<String> = names.into_iter().filter(|n| lookup(scope, n).is_none()).collect();
        let rewritten = script::rewrite_state(js.trim(), &shadowed);
        let body = script::rename_free(&rewritten, "reload", "__perkReload");
        self.uses_reload |= body != rewritten;
        // The initial HTML carries only a row key. Resolve it to the live
        // proxy so editing a field also updates the surrounding list.
        // Handler bodies still use the author's local identifiers.
        let fresh = |base: &str| {
            let mut name = base.to_owned();
            while lookup(scope, &name).is_some() { name.push('_'); }
            name
        };
        let context = fresh("c");
        let ssr = fresh("__ssr");
        let mut live = String::new();
        for (name, kind) in scope {
            if let Binding::KeyedState { list, key } = kind
                && lookup(scope, name) == Some(kind)
                && script::idents(js).iter().any(|id| id.name == *name && id.field.as_ref() != Some(key)) {
                let _ = write!(live, "if ({ssr} && {context}.{name}) {context}.{name} = {ssr}({}, {}, {context}.{name}.{key}) ?? {context}.{name}; ", js_str(list), js_str(key));
            }
        }
        let args = if live.is_empty() { context.clone() } else { format!("{context}, {ssr}") };
        let body = if let Some(probes) = &mut self.probes {
            let point = probes.add("handlers", &key, _pos, name);
            format!("((fn) => function(...args) {{ globalThis.__perkHit?.('{point}'); return fn.apply(this, args); }})({body})")
        } else { body };
        self.handlers.insert(key.clone(), format!("({args}) => {{ {live}{}return ({body}); }}", Self::destructure(scope, &context)));
        self.handler_keys.insert((el, attr), key.clone());
        self.events.insert(name[2..].to_owned());
        Ok(key)
    }

    fn js_nodes(&mut self, nodes: &[Node], scope: &Scope, cvar: &str, out: &mut String) -> Result<(), Diag> {
        for n in nodes {
            self.js_node(n, scope, cvar, out)?;
        }
        Ok(())
    }

    fn js_node(&mut self, node: &Node, scope: &Scope, cvar: &str, out: &mut String) -> Result<(), Diag> {
        if let Node::Text(t) = node {
            if crate::testing::component_marker(t, &mut self.probes, out, true) { return Ok(()); }
            let _ = writeln!(out, "h += {};", js_str(t));
            return Ok(());
        }
        if let Node::Html(html) = node {
            let _ = writeln!(out, "h += {};", js_str(html));
            return Ok(());
        }
        if let Node::Slot { pos, .. } = node {
            return Err(Diag::new(*pos, "`<slot>` belongs in `layout.perk` or a component"));
        }
        if let Node::Use { name, pos, .. } = node {
            return Err(self.unknown_component(name, *pos));
        }
        if let Node::Source { load: Load::Server, pos, .. } = node {
            return Err(
                Diag::new(*pos, "a `load=\"server\"` source cannot appear inside a region the browser renders").help("this region depends on browser state, so it may first appear after the HTTP response; use `load=\"client\"` here")
            );
        }
        if self.is_dynamic(node, scope) {
            let key = self.js_block(node, scope)?;
            let _ = writeln!(out, "h += r.block(\"{key}\", {cvar});");
            return Ok(());
        }
        self.js_inner(node, scope, cvar, out)
    }

    fn js_inner(&mut self, node: &Node, scope: &Scope, cvar: &str, out: &mut String) -> Result<(), Diag> {
        match node {
            Node::Text(_) | Node::Source { .. } | Node::Slot { .. } | Node::Use { .. } | Node::Html(_) => {
                unreachable!()
            }
            Node::Expr { expr, raw: true, .. } => {
                let pos = if let Expr::Path { pos, .. } = expr { *pos } else { 0 };
                return Err(Diag::new(pos, "`{@html}` cannot appear inside a region the browser renders")
                    .help("this region depends on `$state` or loads with `load=\"client\"`; raw HTML is written by the server only. Move the `{@html}` outside it"));
            }
            Node::Expr { expr, .. } => {
                let _ = writeln!(out, "h += r.esc({});", self.js_val(expr, scope, cvar)?);
            }
            Node::Element(e) => self.js_element(e, scope, cvar, out)?,
            Node::If { id, branches, els, arm_positions } => {
                for (i, (cond, body)) in branches.iter().enumerate() {
                    let kw = if i == 0 { "if" } else { "} else if" };
                    let _ = writeln!(out, "{kw} ({}) {{", self.js_val(cond, scope, cvar)?);
                    if let Some(probes) = &mut self.probes {
                        let key = format!("{id}.{}", i);
                        let point = probes.add("branches", &key, arm_positions[i], if i == 0 { "if" } else { "else if" });
                        crate::testing::emit(out, &point, true);
                    }
                    self.js_nodes(body, scope, cvar, out)?;
                }
                if let Some(body) = els {
                    out.push_str("} else {\n");
                    if let Some(probes) = &mut self.probes {
                        let key = format!("{id}.{}", branches.len());
                        let point = probes.add("branches", &key, arm_positions[branches.len()], "else");
                        crate::testing::emit(out, &point, true);
                    }
                    self.js_nodes(body, scope, cvar, out)?;
                }
                out.push_str("}\n");
            }
            Node::Each { id, expr, item, index, key, body, pos, .. } => {
                if self.probes.is_some() {
                    out.push_str("{ let __perk_rows = false;\n");
                }
                if !matches!(expr, Expr::Path { .. }) {
                    return Err(Diag::new(*pos, "`{#each}` needs a list field, such as `data.items`"));
                }
                self.tmp += 1;
                let c2 = format!("c{}", self.tmp);
                let i = format!("i{}", self.tmp);
                let row = format!("v{}", self.tmp);
                let mut inner = scope.clone();
                let kind = match expr {
                    Expr::Path { root, .. } if self.is_state(root, scope) => drafts::row_binding(expr, item, key.as_ref()),
                    _ => Binding::Loop,
                };
                // A direct keyed state loop always owns a block. A point edit
                // supplies its original index and live row to the same template.
                let subset = if matches!(kind, Binding::KeyedState { .. }) { "only ?? " } else { "" };
                let _ = writeln!(out, "for (const [{i}, {row}] of {subset}Array.from({} ?? []).entries()) {{", self.js_val(expr, scope, cvar)?);
                inner.push((item.clone(), kind));
                let mut bound = vec![format!("{item}: {row}")];
                if let Some(ix) = index {
                    inner.push((ix.clone(), Binding::Index));
                    bound.push(format!("{ix}: {i}"));
                }
                let _ = writeln!(out, "const {c2} = {{ ...{cvar}, {} }};", bound.join(", "));
                if let Some(k) = key {
                    let _ = writeln!(out, "h += `<span data-perk-key=\"${{r.esc({})}}\" style=\"display:contents\">`;", self.js_val(k, &inner, &c2)?);
                }
                if self.probes.is_some() {
                    out.push_str("__perk_rows = true;\n");
                }
                self.js_nodes(body, &inner, &c2, out)?;
                if key.is_some() {
                    out.push_str("h += `</span>`;\n");
                }
                out.push_str("}\n");
                if let Some(probes) = &mut self.probes {
                    let rows = probes.add("loops", &format!("{id}.rows"), *pos, "populated");
                    let empty = probes.add("loops", &format!("{id}.empty"), *pos, "empty");
                    out.push_str("if (__perk_rows) {\n");
                    crate::testing::emit(out, &rows, true);
                    out.push_str("} else {\n");
                    crate::testing::emit(out, &empty, true);
                    out.push_str("} }\n");
                }
            }
        }
        Ok(())
    }

    fn js_element(&mut self, e: &Element, scope: &Scope, cvar: &str, out: &mut String) -> Result<(), Diag> {
        self.exits |= e.attrs.iter().any(|a| a.name == "data-perk-out");
        if matches!(e.tag.as_str(), "head" | "html" | "body") {
            return Err(Diag::new(attr_pos(e), format!("`<{}>` cannot appear inside a region the browser renders", e.tag))
                .help("the document head is written once, by the server; move it outside any `{#if}` or `{#each}` that reads `$state`, and outside `load=\"client\"`"));
        }
        let _ = writeln!(out, "h += \"<{}\";", e.tag);
        if let ScopeMark::Scoped(id) = &e.scope {
            let _ = writeln!(out, "h += {};", js_str(&format!(" data-perk=\"{id}\"")));
        }
        let binding = self.binding(e, scope)?;
        if binding.is_some() && (matches!(binding, Some(Expr::Path { segs, .. }) if !segs.is_empty()) || e.attrs.iter().filter(|a| matches!(a.value, AttrValue::Parts(_))).count() > 1) {
            out.push_str("h += \" data-perk-bound\";\n");
        }
        let mut handler_keys = Vec::new();
        let mut handlers = Vec::new();
        for (ai, a) in e.attrs.iter().enumerate() {
            match &a.value {
                _ if a.name == "..." => {
                    let (expr, taken) = self.element_spread(e, scope)?;
                    let value = self.js_val(expr, scope, cvar)?;
                    let names = taken.iter().map(|n| js_str(n)).collect::<Vec<_>>().join(",");
                    // Keep the allowlist in sync with perk::js::spread_attrs.
                    let _ = writeln!(out, r#"for(const [k,v] of globalThis.Object.entries({value}??{{}}))if(/^(title|role|placeholder|hidden|disabled|required|readonly|inert|tabindex|alt|(?:aria-|data-(?!perk))[a-z0-9-]+)$/.test(k)&&![{names}].includes(k)&&["string","number","boolean"].includes(typeof v))h+=r.attr(k,v);"#);
                }
                AttrValue::Bare => {
                    let _ = writeln!(out, "h += {};", js_str(&format!(" {}", a.name)));
                }
                AttrValue::Static(v) => {
                    let _ = writeln!(out, "h += {};", js_str(&static_attr(&a.name, v)));
                }
                AttrValue::Parts(_) if e.tag == "textarea" && a.name == "bind:value" => {}
                AttrValue::Parts(parts) => {
                    if let [Part::Expr(x)] = parts.as_slice() {
                        let _ = writeln!(out, "h += r.attr({}, {});", js_str(a.name.strip_prefix("bind:").unwrap_or(&a.name)), self.js_val(x, scope, cvar)?);
                    } else {
                        let _ = writeln!(out, "h += {};", js_str(&format!(" {}=\"", a.name)));
                        for p in parts {
                            match p {
                                Part::Text(t) => {
                                    let _ = writeln!(out, "h += {};", js_str(&t.replace('"', "&quot;")));
                                }
                                Part::Expr(x) => {
                                    let _ = writeln!(out, "h += r.esc({});", self.js_val(x, scope, cvar)?);
                                }
                            }
                        }
                        out.push_str("h += '\"';\n");
                    }
                }
                AttrValue::Handler { js, pos } => {
                    let key = self.handler(e.id, ai, &a.name, js, *pos, scope)?;
                    handlers.push(format!("r.on({}, \"{key}\", {cvar})", js_str(&a.name[2..])));
                    if self.probes.is_some() { handler_keys.push(key); }
                }
                AttrValue::Object { .. } => {}
            }
        }
        if !handlers.is_empty() {
            if let Some(probes) = &self.probes {
                let _ = writeln!(out, "h += {};", js_str(&probes.attribute(&handler_keys)));
            }
            let _ = writeln!(out, "h += ' data-perk-on=\"' + [{}].join(\" \") + '\"';", handlers.join(", "));
        }
        out.push_str("h += \">\";\n");
        if is_post_form(e) {
            self.record_form(e);
            self.csrf_in_js = true;
            out.push_str("h += '<input type=\"hidden\" name=\"_csrf\" value=\"' + r.esc(r.csrf()) + '\">';\n");
        }
        if e.tag == "textarea" && let Some(expr) = binding {
            let _ = writeln!(out, "h += r.esc({});", self.js_val(expr, scope, cvar)?);
        }
        if !e.void {
            self.js_nodes(&e.children, scope, cvar, out)?;
            let _ = writeln!(out, "h += \"</{}>\";", e.tag);
        }
        Ok(())
    }

    // -------------------------------------------------------------- output

    fn rust_module(&self, body: &str, needs_js: bool, data_shapes: &BTreeMap<String, Shape>) -> Result<String, Diag> {
        let st = self.opts.state_type;
        let ctx_ty = format!("::perk::RequestContext<{st}>");
        let mut out = String::new();
        if let Some(md) = &self.markdown {
            out.push_str(&markdown_consts(md));
        }
        let fields: Vec<String> = self.params.iter().map(|p| format!("    pub {}: ::std::string::String,\n", raw_ident(p))).collect();
        if !self.streams.is_empty() { out.push_str("#[derive(Clone)]\n"); }
        let _ = writeln!(out, "pub struct Params {{\n{}}}\n", fields.concat());
        let init: Vec<String> = self.params.iter().map(|p| format!("{}: __input.param({}).to_owned()", raw_ident(p), rs_str(p))).collect();
        let params_init = format!("let params = Params {{ {} }};\n", init.join(", "));
        for function in self.streams.values() { out.push_str(function); }
        for name in self.uses.keys() {
            out.push_str(&self.args_fn(name)?);
        }
        for (name, shape) in &self.browser_shapes {
            let _ = writeln!(out, "static BROWSER_{name}: ::perk::Shape = {};", shape.rust());
        }

        let _ = writeln!(out, "pub async fn render(ctx: &{ctx_ty}, __input: &::perk::RouteInput) -> ::std::result::Result<::perk::Page, ::perk::Error> {{");
        out.push_str(&params_init);
        if self.markdown.is_some() {
            out.push_str("let v_page = &PAGE;\nlet v_pages = PAGES;\n");
        }
        out.push_str("let __t0 = ::std::time::Instant::now();\n");
        if !self.server_sources.is_empty() {
            let names: Vec<String> = self.server_sources.iter().map(|s| format!("src_{s}")).collect();
            let calls: Vec<String> = self.server_sources.iter().map(|s| self.source_call(s)).collect();
            // Independent reads start together; each source is read once per request.
            let _ = writeln!(out, "let ({},) = ::perk::__private::try_join!({})?;", names.join(", "), calls.join(", "));
        }
        out.push_str("let __sources_time = __t0.elapsed();\nlet __t1 = ::std::time::Instant::now();\n");
        out.push_str("let mut out = ::std::string::String::with_capacity(4096);\nlet mut __head = ::perk::Head::new();\n");
        if !self.streams.is_empty() {
            out.push_str("let mut __sections: Vec<(usize, ::perk::BoxFut<'static, String>)> = Vec::new();\n");
        }
        self.seed_rust(&mut out);
        out.push_str(&coalesce(body, "out.push_str(\"", "\");"));

        let param_payload = !self.params.is_empty() && self.param_in_js;
        if needs_js && (!self.browser_shapes.is_empty() || self.csrf_in_js || param_payload || self.form_in_js) {
            out.push_str("let __payload = {\nuse ::perk::__private::serde_json::{Map, Value, to_value};\nfn __form(m: &::std::collections::HashMap<::std::string::String, ::std::string::String>) -> Value { let mut o = Map::new(); for (k, v) in m { o.insert(k.clone(), Value::String(v.clone())); } Value::Object(o) }\nlet mut s = Map::new();\n");
            for src in self.browser_shapes.keys() {
                if self.seeded(src) {
                    let _ = writeln!(out, "s.insert({}.into(), __seed_{src});", rs_str(src));
                    continue;
                }
                // Only the fields browser code reads leave the server.
                let _ = writeln!(out, "s.insert({}.into(), ::perk::project(&to_value(&src_{src})?, &BROWSER_{src}));", rs_str(src));
            }
            out.push_str("let mut p = Map::new();\np.insert(\"s\".into(), Value::Object(s));\n");
            if self.csrf_in_js {
                out.push_str("p.insert(\"csrf\".into(), Value::String(ctx.csrf_token()));\n");
            }
            if param_payload {
                out.push_str("p.insert(\"params\".into(), { let mut m = Map::new();");
                for name in self.params {
                    let _ = write!(out, " m.insert({}.into(), Value::String(params.{}.clone()));", rs_str(name), raw_ident(name));
                }
                out.push_str(" Value::Object(m) });\n");
            }
            if self.form_in_js {
                out.push_str("p.insert(\"feedback\".into(), __form(&ctx.form_errors()));\np.insert(\"values\".into(), __form(&ctx.form_values()));\n");
            }
            out.push_str("Some(::perk::js::html_safe_json(&Value::Object(p)))\n};\n");
        } else {
            out.push_str("let __payload: Option<String> = None;\n");
        }
        if self.streams.is_empty() {
            out.push_str("let html = ::perk::document_with(&__head, CSS, &out, __payload.as_deref(), JS);\nlet stream = None;\n");
        } else if self.parallel {
            out.push_str(r#"if !__sections.is_empty() { __head.push(0, None, format!("<script async src=\"/_perk/assets/{}\"></script>", PARALLEL_JS)); }
let (shell, offset) = ::perk::document_parts(&__head, CSS, &out, __payload.as_deref(), JS);
let html = String::new();
let stream = Some(::perk::HtmlStream::parallel(shell, offset + out.len(), __sections));
"#);
        } else {
            out.push_str("let (shell, offset) = ::perk::document_parts(&__head, CSS, &out, __payload.as_deref(), JS);\nlet html = String::new();\nlet stream = Some(::perk::HtmlStream::new(shell, offset, __sections));\n");
        }
        out.push_str("Ok(::perk::Page { html, stream, sources_time: __sources_time, render_time: __t1.elapsed() })\n}\n");
        let _ = writeln!(
            out,
            "pub fn render_boxed<'a>(ctx: &'a {ctx_ty}, __input: &'a ::perk::RouteInput) -> ::perk::BoxFut<'a, ::std::result::Result<::perk::Page, ::perk::Error>> {{ Box::pin(render(ctx, __input)) }}"
        );

        self.write_data(&mut out, &ctx_ty, &params_init, data_shapes);
        Ok(out)
    }

    /// `{route}/__data.json`, projected through `data_shapes`. Shared by the
    /// web view and the native screen; each module has its own shapes.
    fn write_data(&self, out: &mut String, ctx_ty: &str, params_init: &str, data_shapes: &BTreeMap<String, Shape>) {
        if self.uses.is_empty() {
            return;
        }
        for name in self.uses.keys() {
            let shape = data_shapes.get(name).cloned().unwrap_or_default();
            let _ = writeln!(out, "static DATA_{name}: ::perk::Shape = {};", shape.rust());
        }
        let all: Vec<&String> = self.uses.keys().collect();
        let _ = writeln!(out, "const SOURCES: &[&str] = &{all:?};\nconst SERVER_SOURCES: &[&str] = &{:?};", self.server_sources);
        let _ = writeln!(out, "pub async fn data(ctx: &{ctx_ty}, __input: &::perk::RouteInput) -> ::std::result::Result<::perk::Data, ::perk::Error> {{");
        out.push_str("use ::perk::__private::serde_json::{Map, Value, to_value};\n");
        out.push_str("let __only = __input.only();\nif let Some(o) = &__only { if let Some(n) = o.iter().find(|n| !SOURCES.contains(n)) { return Err(::perk::Error::BadRequest(format!(\"this page has no source `{n}`\"))); } }\n");
        out.push_str("let __want = |n: &str| match &__only { Some(o) => o.contains(&n), None => SERVER_SOURCES.contains(&n) };\n");
        out.push_str(params_init);
        out.push_str("let __t0 = ::std::time::Instant::now();\n");
        let names: Vec<String> = all.iter().map(|s| format!("d_{s}")).collect();
        let calls: Vec<String> = all
            .iter()
            .map(|s| format!("async {{ if __want({}) {{ let v = {}.await?; Ok::<_, ::perk::Error>(Some(::perk::project(&to_value(&v)?, &DATA_{s}))) }} else {{ Ok(None) }} }}", rs_str(s), self.source_call(s)))
            .collect();
        let _ = writeln!(out, "let ({},) = ::perk::__private::try_join!({})?;", names.join(", "), calls.join(", "));
        out.push_str("let sources_time = __t0.elapsed();\nlet mut s = Map::new();\n");
        for n in &all {
            let _ = writeln!(out, "if let Some(v) = d_{n} {{ s.insert({}.into(), v); }}", rs_str(n));
        }
        out.push_str("let mut p = Map::new();\np.insert(\"s\".into(), Value::Object(s));\nOk(::perk::Data { value: Value::Object(p), sources_time })\n}\n");
        let _ = writeln!(
            out,
            "pub fn data_boxed<'a>(ctx: &'a {ctx_ty}, __input: &'a ::perk::RouteInput) -> ::perk::BoxFut<'a, ::std::result::Result<::perk::Data, ::perk::Error>> {{ Box::pin(data(ctx, __input)) }}"
        );
    }

    fn native_module(&self, state: &[(String, Expr)], document: &str, data_shapes: &BTreeMap<String, Shape>) -> Result<String, Diag> {
        let st = self.opts.state_type;
        let ctx_ty = format!("::perk::RequestContext<{st}>");
        let mut out = String::new();
        let fields: Vec<String> = self.params.iter().map(|p| format!("    pub {}: ::std::string::String,\n", raw_ident(p))).collect();
        let _ = writeln!(out, "pub struct Params {{\n{}}}\n", fields.concat());
        let init: Vec<String> = self.params.iter().map(|p| format!("{}: __input.param({}).to_owned()", raw_ident(p), rs_str(p))).collect();
        let params_init = format!("let params = Params {{ {} }};\n", init.join(", "));
        for name in self.uses.keys() {
            out.push_str(&self.args_fn(name)?);
        }
        let _ = writeln!(out, "pub const DOCUMENT: &str = {};", rs_str(document));
        out.push_str("pub struct State {\n");
        for (name, _) in state {
            let _ = writeln!(out, "    pub {}: ::perk::js::Val<'static>,", raw_ident(name));
        }
        out.push_str("}\npub fn initial_state() -> State {\n    State {\n");
        for (name, expr) in state {
            let _ = writeln!(out, "        {}: {},", raw_ident(name), state_val(expr));
        }
        out.push_str("    }\n}\n");
        self.write_data(&mut out, &ctx_ty, &params_init, data_shapes);
        Ok(out)
    }

    fn declaration(&self, shapes: &BTreeMap<String, Shape>, types: &crate::resolvers::Resolvers) -> String {
        fn fields(entries: impl Iterator<Item = String>) -> String {
            let parts = entries.collect::<Vec<_>>();
            if parts.is_empty() { "Record<never, never>".into() }
            else { format!("{{ {} }}", parts.join("; ")) }
        }
        let params = fields(self.params.iter().map(|name| format!("{}: string", js_str(name))));
        let client = fields(self.client_sources.iter().map(|name| {
            let value = shapes.get(name).map_or_else(|| "unknown".into(), |shape| shape.ts(types, types.functions.get(name).map(|f| &f.ty)));
            format!("{}: {value}", js_str(name))
        }));
        let handoff = if self.browser_shapes.is_empty() && !self.csrf_in_js && !self.param_in_js && !self.form_in_js {
            "null".into()
        } else {
            let sources = fields(self.browser_shapes.iter().map(|(name, shape)| format!("{}: {}", js_str(name), shape.ts(types, types.functions.get(name).map(|f| &f.ty)))));
            let mut body = format!("{{ s: {sources}");
            if self.csrf_in_js { body.push_str("; csrf: string"); }
            if self.param_in_js { let _ = write!(body, "; params: {params}"); }
            body.push_str(" }");
            if self.form_in_js { body.push_str(" & Validation"); }
            body
        };
        format!("{{ params: {params}; handoff: {handoff}; client: {client} }}")
    }

    fn js_module(&self, user_js: &str, navigate: bool) -> String {
        let mut out = String::new();
        // A static form can enhance POSTs without state, DOM reconciliation
        // or the loader. Preserve the page teardown contract for navigation.
        if self.enhanced && !self.uses_reload && !navigate && self.handlers.is_empty()
            && self.blocks.is_empty() && user_js.trim().is_empty() {
            return concat!(
                "import { enhance } from \"./__FORMS__\";\n",
                "globalThis.__perkStop?.();\n",
                "const events = new AbortController();\n",
                "globalThis.__perkStop = () => events.abort();\n",
                "enhance(events.signal);\n",
            ).into();
        }
        const HISTORY: &str = "import { extensions as __perkHistory } from \"./__HISTORY__\";\n";
        if navigate && !self.enhanced && self.handlers.is_empty() && self.blocks.is_empty() && user_js.trim().is_empty() {
            if self.persistent_layout {
                return format!("{HISTORY}import {{ startNav }} from \"./__NAVIGATION__\";\nstartNav(undefined, __perkHistory);\n");
            }
            return "import { startNav } from \"./__NAVIGATION__\";\nstartNav();\n".into();
        }
        out.push_str("import { state, start } from \"./__RUNTIME__\";\n");
        let loading = !self.client_sources.is_empty() || self.uses_reload;
        if loading {
            out.push_str("import { loading as __perkLoading } from \"./__LOADING__\";\n");
        }
        if navigate {
            out.push_str("import { startNav } from \"./__NAVIGATION__\";\n");
        }
        if self.enhanced {
            out.push_str("import { enhance as __perkEnhance } from \"./__FORMS__\";\n");
        }
        let hooks = ["$effect", "onMount", "onDestroy", "tick", "useModule"];
        let mut used = BTreeSet::new();
        let mut navigation = BTreeSet::new();
        let mut routes = false;
        let history_api = ["pushState", "replaceState", "snapshot", "layoutCache", "onLayoutMount", "clearNavigation"];
        let api = ["goto", "beforeNavigate", "afterNavigate", "preloadData", "page", "navigating"];
        for body in std::iter::once(user_js).chain(self.handlers.values().map(String::as_str)) {
            for id in script::idents(body) {
                if hooks.contains(&id.name.as_str()) {
                    used.insert(id.name);
                } else if navigate && (api.contains(&id.name.as_str()) || history_api.contains(&id.name.as_str())) {
                    routes |= id.name == "page" && id.field.as_deref() == Some("routes");
                    navigation.insert(id.name);
                }
            }
        }
        // Respect module-level helpers that deliberately use the same names.
        used.retain(|name| crate::javascript::references(user_js, Some(name)).is_empty());
        let lifecycle = self.events.contains("@mount") || !used.is_empty();
        navigation.retain(|name| crate::javascript::references(user_js, Some(name)).is_empty());
        let history = navigate && (self.persistent_layout || routes || navigation.iter().any(|name| history_api.contains(&name.as_str())));
        if history {
            out.push_str(HISTORY);
        }
        let layout_mount = navigation.remove("onLayoutMount");
        if layout_mount {
            out.push_str("import { layoutMount as __perkLayoutMount } from \"./__LAYOUT__\";\n");
            navigation.insert("layout: __perkLayout".into());
        }
        let modules = used.remove("useModule");
        if modules {
            out.push_str("import { browserModules as __perkModules } from \"./__MODULES__\";\n");
            if navigate {
                navigation.insert("goto: __perkNavigate".into());
            }
        }
        if lifecycle {
            out.push_str("import { lifecycle as __perkLifecycle } from \"./__LIFECYCLE__\";\nconst __life = __perkLifecycle();\n");
            if !used.is_empty() {
                let _ = writeln!(out, "const {{ {} }} = __life;", used.into_iter().collect::<Vec<_>>().join(", "));
            }
        }
        if navigate {
            if !navigation.is_empty() {
                let _ = write!(out, "const {{ {} }} = ", navigation.into_iter().collect::<Vec<_>>().join(", "));
            }
            out.push_str(match (lifecycle, history) {
                (true, true) => "startNav(__life, __perkHistory);\n",
                (false, true) => "startNav(undefined, __perkHistory);\n",
                (true, false) => "startNav(__life);\n",
                (false, false) => "startNav();\n",
            });
        }
        if layout_mount {
            out.push_str("const onLayoutMount = __perkLayoutMount(__perkLayout);\n");
        }
        if modules {
            let nav = if navigate { ", __perkNavigate" } else { "" };
            let _ = writeln!(out, "const useModule = __perkModules(__life{nav});");
        }
        self.initial_js(&mut out, self.uses_reload);
        if !user_js.trim().is_empty() {
            out.push_str(user_js.trim());
            out.push('\n');
        }
        if self.probes.is_some() {
            out.push_str("globalThis.__perkState = $s;\n");
        }
        out.push_str("start($s, {\n");
        if self.enhanced {
            out.push_str("enhance: __perkEnhance,\n");
        }
        if loading {
            out.push_str("loading: __perkLoading,\n");
            if !self.dependencies.is_empty() {
                out.push_str("dependencies: new Map([");
                for (key, names) in &self.dependencies {
                    let names = names.iter().map(|s| js_str(s)).collect::<Vec<_>>().join(", ");
                    let _ = write!(out, "[{}, [{names}]],", js_str(key));
                }
                out.push_str("]),\n");
            }
            if self.uses_reload && self.state.iter().any(|(_, e)| matches!(e, Expr::Path { .. })) {
                out.push_str("refreshDrafts: __refreshDrafts,\n");
            }
        }
        if self.exits {
            out.push_str(concat!("remove: ", include_str!("exit.js"), ",\n"));
        }
        if lifecycle {
            out.push_str("life: __life,\n");
        }
        let _ = writeln!(out, "events: [{}],", self.events.iter().filter(|e| *e != "@mount").map(|e| js_str(e)).collect::<Vec<_>>().join(", "));
        out.push_str("blocks: {\n");
        for (k, v) in &self.blocks {
            let _ = writeln!(out, "{k}: {},", coalesce(v, "h += \"", "\";").trim_end());
        }
        out.push_str("},\nhandlers: {\n");
        for (k, v) in &self.handlers {
            let _ = writeln!(out, "{k}: {v},");
        }
        out.push_str("},\nssr: {\n");
        for (k, v) in &self.ssr_scopes {
            let _ = writeln!(out, "{k}: {v},");
        }
        out.push_str("},\n});\n");
        out
    }
}
