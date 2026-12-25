//! Parses a page file: `<script>`, `<script context="module">`, `<style>`, and
//! the markup template with `{expr}`, `{#if}`, `{#each}` and `<DataSource>`.

use crate::Diag;
#[path = "source_views.rs"]
mod source_views;
#[path = "await_block.rs"]
mod await_block;
use source_views::SourceViews;
use crate::expr::{self, Expr};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Load {
    Server,
    Client,
}

#[derive(Debug, Clone)]
pub enum Node {
    Text(String),
    Expr {
        id: usize,
        expr: Expr,
        /// `{@html expr}`: written without escaping. Always a field path.
        raw: bool,
    },
    Element(Element),
    If {
        id: usize,
        /// Original template locations survive derived-expression expansion.
        arm_positions: Vec<usize>,
        branches: Vec<(Expr, Vec<Node>)>,
        els: Option<Vec<Node>>,
    },
    Each {
        id: usize,
        expr: Expr,
        item: String,
        index: Option<String>,
        /// `{#each list as item (item.id)}`. The browser keeps that node across updates.
        key: Option<Expr>,
        body: Vec<Node>,
        pos: usize,
    },
    Source {
        id: usize,
        source: String,
        views: Box<SourceViews>,
        load: Load,
        bind: String,
        /// `args={{ name: expr, … }}`, in written order.
        args: Vec<(String, Expr)>,
        body: Vec<Node>,
        pos: usize,
    },
    /// `<slot>` in a `layout.perk` or a component. Replaced when routes are composed.
    /// `name` is set for `<slot name="title" />`. A layout only has the default slot.
    Slot {
        name: Option<String>,
        pos: usize,
    },
    /// An imported component, `<Header …>`. Inlined when routes are compiled.
    Use {
        id: usize,
        name: String,
        attrs: Vec<Attr>,
        children: Vec<Node>,
        pos: usize,
    },
    /// HTML written as-is. A Markdown page's body: not parsed as a template,
    /// so `{…}` in the source stays text.
    Html(String),
}

/// Whether an element's `<style>` was scoped.
///
/// `Open` means the file that owns the element has not been visited yet.
/// Stamping a file sets `Plain` or `Scoped`, and a parent file leaves those
/// elements alone so its selectors do not leak in.
#[derive(Debug, Clone, PartialEq)]
pub enum ScopeMark {
    Open,
    Plain,
    Scoped(String),
}

#[derive(Debug, Clone)]
pub struct Element {
    pub id: usize,
    pub tag: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
    pub void: bool,
    pub scope: ScopeMark,
    /// Byte offset of the opening `<`.
    pub pos: usize,
}

#[derive(Debug, Clone)]
pub struct Attr {
    pub pos: usize,
    pub name: String,
    pub value: AttrValue,
}

#[derive(Debug, Clone)]
pub enum AttrValue {
    Bare,
    /// Written as-is by the author (entities included).
    Static(String),
    Parts(Vec<Part>),
    /// `on<event>={…}`: arbitrary JavaScript evaluating to a function.
    Handler {
        js: String,
        pos: usize,
    },
    /// `{{ name: expr, … }}`. `<DataSource args>` takes one, and so does a
    /// native `<Button fields>` or `<FilePicker fields>`.
    Object {
        entries: Vec<(String, Expr)>,
    },
}

#[derive(Debug, Clone)]
pub enum Part {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Default)]
pub struct PageFile {
    pub script: Option<(String, usize)>,
    pub module_script: Option<(String, usize)>,
    pub style: Option<String>,
    /// `<style global>`: copied through, and this file's elements are not scoped.
    pub style_global: bool,
    /// Byte offset of the style body, for diagnostics.
    pub style_at: Option<usize>,
    pub nodes: Vec<Node>,
    /// `export const prerender = true | false` in the module script.
    /// A page without one takes its nearest layout's.
    pub prerender: Option<bool>,
    /// `export const navigate = true` in the module script. Same-origin links
    /// swap the outlet instead of loading a new document.
    pub navigate: Option<bool>,
    pub trailing_slash: Option<&'static str>,
}

const VOID: [&str; 13] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];

enum Stop {
    Eof,
    Close(String, usize),
    Else(String, usize),
    EndIf(usize),
    EndEach(usize),
    Then(String, usize),
    Catch(String, usize),
    EndAwait(usize),
    EndSnippet(usize),
    EndKey(usize),
}

struct Parser<'a> {
    native: bool,
    src: &'a str,
    i: usize,
    next_id: usize,
    snippets: Vec<crate::composition::Snippet>,
    records: crate::composition::Records,
    entrances: std::collections::BTreeSet<crate::component_features::Transition>,
    depth: usize,
    regions: usize,
    /// Inside `<head>`: `<script>` is head content, not the page script.
    in_head: bool,
    /// Inside `<svg>`: `<title>` is the drawing's, not the document's.
    svg_depth: usize,
    page: PageFile,
}

pub fn parse(src: &str) -> Result<PageFile, Diag> {
    parse_target(src, false)
}

pub(crate) fn parse_file(path: &std::path::Path, src: &str) -> Result<PageFile, Diag> {
    parse_target(src, crate::native::is_native_file(path))
}

fn parse_target(src: &str, native: bool) -> Result<PageFile, Diag> {
    let mut p = Parser { src, native, i: 0, next_id: 0, snippets: vec![], entrances: Default::default(), records: Default::default(), depth: 0, regions: 0, in_head: false, svg_depth: 0, page: PageFile::default() };
    let (nodes, stop) = p.nodes()?;
    match stop {
        Stop::Eof => {}
        Stop::Then(_, pos) | Stop::Catch(_, pos) | Stop::EndAwait(pos) => return Err(Diag::new(pos, "unexpected promise branch outside `{#await}`")),
        Stop::Close(tag, pos) => {
            return Err(Diag::new(pos, format!("unexpected closing tag `</{tag}>`")));
        }
        Stop::Else(_, pos) => return Err(Diag::new(pos, "`{:else}` outside `{#if}`")),
        Stop::EndIf(pos) => return Err(Diag::new(pos, "`{/if}` without `{#if}`")),
        Stop::EndKey(pos) => return Err(Diag::new(pos, "`{/key}` without `{#key}`")),
        Stop::EndSnippet(pos) => return Err(Diag::new(pos, "`{/snippet}` without `{#snippet}`")),
        Stop::EndEach(pos) => return Err(Diag::new(pos, "`{/each}` without `{#each}`")),
    }
    let mut page = p.page;
    page.nodes = nodes;
    crate::component_features::styles(&mut page.style, p.entrances);
    p.records.finish(&mut page)?;
    crate::lower::derived(&mut page)?;
    if let Some((src, pos)) = &page.module_script {
        // Inspect literal exports only. Strings and comments in module scripts
        // must not silently change a route's canonical URL or rendering mode.
        use oxc_ast::ast::{BindingPatternKind, Declaration, Expression, Statement, VariableDeclarationKind};
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, src, oxc_span::SourceType::mjs()).parse();
        if let Some(error) = parsed.errors.first() {
            let offset = error.labels.as_ref().and_then(|labels| labels.first()).map_or(0, |label| label.offset());
            return Err(Diag::new(*pos + offset.min(src.len()), format!("invalid module script: {error}")));
        }
        for statement in &parsed.program.body {
            let Statement::ExportNamedDeclaration(export) = statement else { continue };
            let Some(Declaration::VariableDeclaration(decl)) = &export.declaration else { continue };
            if decl.kind != VariableDeclarationKind::Const { continue; }
            for item in &decl.declarations {
                let BindingPatternKind::BindingIdentifier(id) = &item.id.kind else { continue };
                let name = id.name.as_str();
                let at = *pos + id.span.start as usize;
                match (name, &item.init) {
                    ("prerender", Some(Expression::BooleanLiteral(v))) => page.prerender = Some(v.value),
                    ("navigate", Some(Expression::BooleanLiteral(v))) => page.navigate = Some(v.value),
                    ("prerender" | "navigate", _) => return Err(Diag::new(at, format!("`{name}` must be `true` or `false`"))),
                    ("trailingSlash", value) => {
                        let options = ["always", "never", "ignore"];
                        page.trailing_slash = match value {
                            Some(Expression::StringLiteral(v)) => options.into_iter().find(|s| *s == v.value.as_str()),
                            _ => None,
                        };
                        if page.trailing_slash.is_none() {
                            return Err(Diag::new(at, "`trailingSlash` must be \"always\", \"never\" or \"ignore\""));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(page)
}

/// Elements a `<head>` block may hold.
pub const HEAD_TAGS: [&str; 6] = ["title", "meta", "link", "script", "noscript", "base"];

/// Checks a `<head>` block's content and drops the whitespace between its
/// elements. `{#if}`, `{#each}` and `<DataSource>` may wrap head elements.
fn check_head(nodes: &mut Vec<Node>, pos: usize) -> Result<(), Diag> {
    nodes.retain(|n| !matches!(n, Node::Text(t) if t.trim().is_empty()));
    for n in nodes.iter_mut() {
        match n {
            Node::Element(e) if HEAD_TAGS.contains(&e.tag.as_str()) => {}
            Node::Element(e) => {
                return Err(Diag::new(pos, format!("`<{}>` cannot go in `<head>`", e.tag)).help("a `<head>` block holds `<title>`, `<meta>`, `<link>`, `<script>`, `<noscript>` and `<base>`"));
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    check_head(body, pos)?;
                }
                if let Some(body) = els {
                    check_head(body, pos)?;
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } => check_head(body, pos)?,
            Node::Text(_) | Node::Expr { .. } | Node::Html(_) => return Err(Diag::new(pos, "`<head>` holds elements, not text").help("put text in a `<title>` or a `<meta content=…>`")),
            Node::Slot { .. } | Node::Use { .. } => return Err(Diag::new(pos, "`<head>` cannot hold a component or a `<slot>`")),
        }
    }
    Ok(())
}

/// A `<title>` holds text and `{…}`; nothing else.
fn check_title(children: &[Node], pos: usize) -> Result<(), Diag> {
    for c in children {
        match c {
            Node::Text(_) | Node::Expr { raw: false, .. } => {}
            _ => return Err(Diag::new(pos, "`<title>` holds text and `{…}` only").help("for a title that changes with data, put the `<title>` inside the `<DataSource>`")),
        }
    }
    Ok(())
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.i..]
    }

    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    fn skip_ws(&mut self) {
        while self.rest().starts_with(|c: char| c.is_whitespace()) {
            self.i += self.rest().chars().next().unwrap().len_utf8();
        }
    }

    fn region(&mut self) -> Result<(Vec<Node>, Stop), Diag> {
        self.regions += 1;
        let result = self.nodes();
        self.regions -= 1;
        result
    }

    fn nodes(&mut self) -> Result<(Vec<Node>, Stop), Diag> {
        let mut constants = Vec::new();
        let outer = self.snippets.len();
        let (mut nodes, stop) = self.siblings(&mut constants)?;
        self.snippets.truncate(outer);
        crate::lower::constants(&mut nodes, constants)?;
        Ok((nodes, stop))
    }

    fn siblings(&mut self, constants: &mut Vec<crate::lower::Local>) -> Result<(Vec<Node>, Stop), Diag> {
        let mut nodes = Vec::new();
        loop {
            let r = self.rest();
            if r.is_empty() {
                return Ok((nodes, Stop::Eof));
            }
            if r.starts_with("<!--") {
                let end = r.find("-->").ok_or_else(|| Diag::new(self.i, "unterminated comment"))?;
                self.i += end + 3;
            } else if r.starts_with("</") {
                let pos = self.i;
                let end = r.find('>').ok_or_else(|| Diag::new(pos, "unterminated closing tag"))?;
                let tag = r[2..end].trim().to_owned();
                self.i += end + 1;
                return Ok((nodes, Stop::Close(tag, pos)));
            } else if r.starts_with('<') && r[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                if let Some(n) = self.element()? {
                    nodes.push(n);
                }
            } else if r.starts_with('{') {
                let pos = self.i;
                let (inner, inner_pos) = self.braced()?;
                let t = inner.trim_start();
                let lead = inner.len() - t.len();
                let t = t.trim_end();
                if let Some(cond) = t.strip_prefix("#if ") {
                    nodes.push(self.if_block(cond, inner_pos + lead + 4)?);
                } else if let Some(task) = t.strip_prefix("#await ") {
                    nodes.push(self.await_block(task.trim(), pos)?);
                } else if t == ":then" || t.starts_with(":then ") {
                    return Ok((nodes, Stop::Then(t[5..].trim().into(), pos)));
                } else if t == ":catch" || t.starts_with(":catch ") {
                    return Ok((nodes, Stop::Catch(t[6..].trim().into(), pos)));
                } else if t == "/await" {
                    return Ok((nodes, Stop::EndAwait(pos)));
                } else if let Some(rest) = t.strip_prefix("#each ") {
                    nodes.push(self.each_block(rest, inner_pos + lead + 6, pos)?);
                } else if let Some(rest) = t.strip_prefix("#key ") {
                    let expr = expr::parse(rest, inner_pos + lead + 5)?;
                    let (children, end) = self.region()?;
                    if !matches!(end, Stop::EndKey(_)) {
                        return Err(Diag::new(pos, "`{#key}` is not closed with `{/key}`"));
                    }
                    let attrs = vec![
                        Attr { pos, name: "data-perk-reset".into(), value: AttrValue::Parts(vec![Part::Expr(expr)]) },
                        Attr { pos, name: "style".into(), value: AttrValue::Static("display:contents".into()) },
                    ];
                    nodes.push(Node::Element(Element { id: self.id(), tag: "span".into(), attrs, children, void: false, scope: ScopeMark::Plain, pos }));
                } else if t == "/key" {
                    return Ok((nodes, Stop::EndKey(pos)));
                } else if let Some(rest) = t.strip_prefix(":else") {
                    return Ok((nodes, Stop::Else(rest.trim().to_owned(), inner_pos + lead + 5)));
                } else if t == "/if" {
                    return Ok((nodes, Stop::EndIf(pos)));
                } else if t == "/each" {
                    return Ok((nodes, Stop::EndEach(pos)));
                } else if let Some(spec) = t.strip_prefix("#snippet ") {
                    let (body, end) = self.region()?;
                    if !matches!(end, Stop::EndSnippet(_)) {
                        return Err(Diag::new(pos, "expected `{/snippet}`"));
                    }
                    let snippet = crate::composition::Snippet::new(spec, body, pos)?;
                    if self.snippets.iter().any(|s| s.name == snippet.name) {
                        return Err(Diag::new(pos, format!("duplicate snippet `{}`", snippet.name)));
                    }
                    self.snippets.push(snippet);
                } else if t == "/snippet" {
                    return Ok((nodes, Stop::EndSnippet(pos)));
                } else if let Some(call) = t.strip_prefix("@render ") {
                    let mut body = crate::composition::render(&self.snippets, call, inner_pos + lead + 8)?;
                    crate::route::renumber(&mut body, &mut self.next_id);
                    nodes.extend(body);
                } else if let Some(rest) = t.strip_prefix("@const ") {
                    let Some((name, value)) = rest.split_once('=') else {
                        return Err(Diag::new(pos, "expected `{@const name = expression}`"));
                    };
                    let name = name.trim();
                    if !is_ident(name) {
                        return Err(Diag::new(pos, "expected a constant name"));
                    }
                    let expr = expr::parse(value, inner_pos + lead + t.len() - value.len())?;
                    constants.push(crate::lower::Local { name: name.into(), expr, pos, start: nodes.len() });
                } else if let Some(rest) = t.strip_prefix("@html").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
                    let at = inner_pos + lead + 5;
                    if rest.trim().is_empty() {
                        return Err(Diag::new(pos, "`{@html}` needs a value, such as `{@html data.body}`"));
                    }
                    let lead_ws = rest.len() - rest.trim_start().len();
                    let expr = expr::parse(rest, at)?;
                    if !matches!(expr, Expr::Path { .. }) {
                        return Err(Diag::new(at + lead_ws, "`{@html}` takes a field, such as `{@html data.body}`").help("the HTML comes from a server-loaded source; build it in the resolver"));
                    }
                    let id = self.id();
                    nodes.push(Node::Expr { id, expr, raw: true });
                } else if t.starts_with(['#', '/', ':', '@']) {
                    return Err(Diag::new(pos, format!("unknown block `{{{t}}}`")));
                } else {
                    let id = self.id();
                    nodes.push(Node::Expr { id, expr: expr::parse(&inner, inner_pos)?, raw: false });
                }
            } else {
                let end = r.find(['<', '{']).unwrap_or(r.len());
                let end = if end == 0 { 1 } else { end };
                nodes.push(Node::Text(r[..end].to_owned()));
                self.i += end;
            }
        }
    }

    /// Reads `{…}` with balanced braces, skipping JS strings. Returns the inner
    /// text and its byte offset.
    fn braced(&mut self) -> Result<(String, usize), Diag> {
        let start = self.i;
        let b = self.src.as_bytes();
        let mut depth = 0usize;
        let mut j = self.i;
        while j < b.len() {
            match b[j] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.i = j + 1;
                        return Ok((self.src[start + 1..j].to_owned(), start + 1));
                    }
                }
                q @ (b'"' | b'\'' | b'`') => {
                    j += 1;
                    while j < b.len() && b[j] != q {
                        if b[j] == b'\\' {
                            j += 1;
                        }
                        j += 1;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        Err(Diag::new(start, "unclosed `{`"))
    }

    fn if_block(&mut self, cond: &str, cond_pos: usize) -> Result<Node, Diag> {
        let id = self.id();
        let mut arm_positions = vec![cond_pos];
        let mut branches = vec![(expr::parse(cond, cond_pos)?, Vec::new())];
        let mut els = None;
        loop {
            let (body, stop) = self.region()?;
            match stop {
                Stop::Else(rest, pos) if els.is_none() => {
                    arm_positions.push(pos.saturating_sub(5));
                    let target = branches.last_mut().unwrap();
                    target.1 = body;
                    if let Some(c) = rest.strip_prefix("if ") {
                        branches.push((expr::parse(c, pos + 4)?, Vec::new()));
                    } else if rest.is_empty() {
                        els = Some(Vec::new());
                    } else {
                        return Err(Diag::new(pos, "expected `{:else}` or `{:else if …}`"));
                    }
                }
                Stop::EndIf(_) => {
                    match els.as_mut() {
                        Some(e) => *e = body,
                        None => branches.last_mut().unwrap().1 = body,
                    }
                    return Ok(Node::If { id, arm_positions, branches, els });
                }
                _ => return Err(Diag::new(cond_pos, "`{#if}` is not closed with `{/if}`")),
            }
        }
    }

    fn each_block(&mut self, spec: &str, spec_pos: usize, pos: usize) -> Result<Node, Diag> {
        let id = self.id();
        let (list, binding) = spec.rsplit_once(" as ").ok_or_else(|| Diag::new(spec_pos, "expected `{#each list as item}`"))?;
        let expr = expr::parse(list, spec_pos)?;
        let (binding, key) = match binding.rsplit_once('(') {
            Some((b, k)) if k.trim().ends_with(')') => {
                let key = k.trim().trim_end_matches(')').trim();
                if key.is_empty() {
                    return Err(Diag::new(spec_pos, "`{#each}` key is empty").help("write `{#each list as item (item.id)}`"));
                }
                (b.trim(), Some(expr::parse(key, spec_pos + spec.len() - k.trim_start().len())?))
            }
            _ => (binding, None),
        };
        let mut names = binding.split(',').map(|s| s.trim().to_owned());
        let item = names.next().filter(|s| is_ident(s)).ok_or_else(|| Diag::new(spec_pos, "invalid item name"))?;
        let index = names.next();
        if index.as_deref().is_some_and(|s| !is_ident(s)) {
            return Err(Diag::new(spec_pos, "invalid index name"));
        }
        let (body, stop) = self.region()?;
        if let Stop::Else(ref rest, at) = stop {
            if !rest.is_empty() {
                return Err(Diag::new(at, "expected `{:else}` in an each block"));
            }
            let (fallback, end) = self.region()?;
            if !matches!(end, Stop::EndEach(_)) {
                return Err(Diag::new(pos, "`{#each}` is not closed with `{/each}`"));
            }
            let mut length = expr.clone();
            let Expr::Path { segs, .. } = &mut length else {
                return Err(Diag::new(spec_pos, "`{#each}` needs a list field"));
            };
            segs.push("length".into());
            let rows = Node::Each { id, expr, item, index, key, body, pos };
            return Ok(Node::If { id: self.id(), arm_positions: vec![pos, pos], branches: vec![(length, vec![rows])], els: Some(fallback) });
        }
        if !matches!(stop, Stop::EndEach(_)) {
            return Err(Diag::new(pos, "`{#each}` is not closed with `{/each}`"));
        }
        Ok(Node::Each { id, expr, item, index, key, body, pos })
    }

    fn element(&mut self) -> Result<Option<Node>, Diag> {
        let pos = self.i;
        self.i += 1;
        let r = self.rest();
        let name_len = r.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(r.len());
        let tag = r[..name_len].to_owned();
        self.i += name_len;

        let widget = self.native && crate::native::is_widget(&tag);
        let component = tag == "svelte:component" || tag.starts_with(|c: char| c.is_ascii_uppercase());
        let mut attrs = Vec::new();
        let mut spread_attrs: Vec<Attr> = Vec::new();
        let self_closing;
        loop {
            self.skip_ws();
            let r = self.rest();
            if r.starts_with("/>") {
                self.i += 2;
                self_closing = true;
                break;
            }
            if r.starts_with('>') {
                self.i += 1;
                self_closing = false;
                break;
            }
            if r.is_empty() {
                return Err(Diag::new(pos, format!("unterminated `<{tag}>`")));
            }
            if r.starts_with('{') {
                let (inner, at) = self.braced()?;
                let short = inner.trim();
                if let Some(spread) = short.strip_prefix("...") {
                    let spread = spread.trim();
                    let offset = at + inner.trim_end().len() - spread.len();
                    let fields = self.records.spread(&self.page, spread, offset, !component)?;
                    if let Some(fields) = fields {
                        for (name, value) in fields {
                            if name.to_ascii_lowercase().starts_with("on") || name.eq_ignore_ascii_case("style") {
                                return Err(Diag::new(offset, "pass events and styles explicitly outside a spread"));
                            }
                            if name.eq_ignore_ascii_case("srcdoc") {
                                return Err(Diag::new(offset, "srcdoc cannot be supplied by a spread"));
                            }
                            spread_attrs.retain(|a| if component { a.name != name } else { !a.name.eq_ignore_ascii_case(&name) });
                            spread_attrs.push(Attr { pos: offset, name, value: AttrValue::Parts(vec![Part::Expr(value)]) });
                        }
                    } else if (component && tag != "DataSource" && !widget)
                        || (!component && !matches!(tag.as_str(), "html" | "head" | "body" | "script" | "style")) {
                        let path = expr::parse(spread, offset)?;
                        if !matches!(path, Expr::Path {..}) {
                            return Err(Diag::new(offset, "a spread needs a field path or object literal"));
                        }
                        attrs.push(Attr { pos: offset, name: "...".into(), value: AttrValue::Parts(vec![Part::Expr(path)]) });
                    } else {
                        return Err(Diag::new(offset, "use a literal object to spread known attributes on an element"));
                    }
                } else if is_ident(short) {
                    let value = if is_event_name(short, component) {
                        AttrValue::Handler { js: short.into(), pos: at }
                    } else {
                        AttrValue::Parts(vec![Part::Expr(expr::parse(&inner, at)?)])
                    };
                    attrs.push(Attr {pos: at, name: short.into(), value});
                } else {
                    return Err(Diag::new(at, "expected a shorthand name or a spread"));
                }
            } else {
                attrs.push(self.attr(component)?);
            }
        }

        // Resolve before lowering directives so a binding owns its property.
        // Explicit names take priority in either order, including false/null.
        spread_attrs.retain(|spread| !attrs.iter().any(|a| {
            let name = a.name.strip_prefix("bind:").unwrap_or(&a.name);
            if component { name == spread.name } else { name.eq_ignore_ascii_case(&spread.name) }
        }));
        attrs.extend(spread_attrs);

        if tag == "script" && self.in_head && !self_closing {
            let close = "</script>";
            let end = self.rest().find(close).ok_or_else(|| Diag::new(pos, "unclosed `<script>`"))?;
            let body = self.rest()[..end].to_owned();
            self.i += end + close.len();
            if let Some(a) = attrs.iter().find(|a| !matches!(a.value, AttrValue::Static(_) | AttrValue::Bare)) {
                return Err(Diag::new(pos, format!("`{}` on a `<head>` script must be written out, not computed", a.name)));
            }
            let id = self.id();
            // Passed through as written: not the page script, and `{…}` is text.
            return Ok(Some(Node::Element(Element { id, tag, attrs, children: vec![Node::Text(body)], void: false, scope: ScopeMark::Plain, pos })));
        }
        if tag == "style" && self.in_head {
            return Err(Diag::new(pos, "`<style>` cannot go in `<head>`").help("write it as the file's own `<style>` block"));
        }
        if (tag == "script" || tag == "style") && !self_closing {
            let close = format!("</{tag}>");
            let end = self.rest().find(&close).ok_or_else(|| Diag::new(pos, format!("unclosed `<{tag}>`")))?;
            let body = self.rest()[..end].to_owned();
            let body_pos = self.i;
            let body = if tag == "script" && attrs.iter().any(|a| a.name == "lang" && matches!(&a.value, AttrValue::Static(lang) if lang == "ts")) {
                crate::typescript::erase(&body, body_pos)?
            } else {
                body
            };
            self.i += end + close.len();
            if self.depth > 0 {
                return Err(Diag::new(pos, format!("`<{tag}>` must be at the top level of a page")));
            }
            let module = attrs.iter().any(|a| a.name == "context" && matches!(&a.value, AttrValue::Static(v) if v == "module"));
            let slot = match (tag.as_str(), module) {
                ("style", _) => {
                    self.page.style = Some(body);
                    self.page.style_global = attrs.iter().any(|a| a.name == "global" && matches!(a.value, AttrValue::Bare));
                    self.page.style_at = Some(body_pos);
                    return Ok(None);
                }
                (_, true) => &mut self.page.module_script,
                (_, false) => &mut self.page.script,
            };
            if slot.is_some() {
                return Err(Diag::new(pos, "a page can have only one script of each kind"));
            }
            *slot = Some((body, body_pos));
            return Ok(None);
        }

        if tag == "head" && (self.in_head || self.svg_depth > 0) {
            return Err(Diag::new(pos, "`<head>` cannot go inside another `<head>` or an `<svg>`"));
        }
        if (tag == "html" || tag == "body") && (self.in_head || self.svg_depth > 0) {
            return Err(Diag::new(pos, format!("`<{tag} />` sets the document's attributes, so it cannot go inside `<head>` or `<svg>`")));
        }
        let void = VOID.contains(&tag.as_str());
        let children = if self_closing || void {
            Vec::new()
        } else {
            self.depth += 1;
            let was_head = self.in_head;
            if tag == "head" {
                self.in_head = true;
            }
            if tag == "svg" {
                self.svg_depth += 1;
            }
            let parsed = self.nodes();
            if tag == "svg" {
                self.svg_depth -= 1;
            }
            self.in_head = was_head;
            let (children, stop) = parsed?;
            self.depth -= 1;
            match stop {
                Stop::Close(t, _) if t == tag => children,
                Stop::Close(t, p) => {
                    return Err(Diag::new(p, format!("`</{t}>` does not match `<{tag}>`")));
                }
                _ => return Err(Diag::new(pos, format!("`<{tag}>` is not closed"))),
            }
        };

        if tag == "slot" {
            if !children.is_empty() {
                return Err(Diag::new(pos, "`<slot>` cannot wrap content").help("a `<slot>` is where a layout's page, or a component's children, are rendered"));
            }
            if attrs.len() > 1 || attrs.iter().any(|a| a.name != "name") {
                return Err(Diag::new(pos, "`<slot>` takes only `name`").help("write `<slot />` or `<slot name=\"title\" />`"));
            }
            let name = if let Some(a) = attrs.first() {
                match &a.value {
                    AttrValue::Static(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) => Some(s.clone()),
                    AttrValue::Static(_) => return Err(Diag::new(pos, "`<slot name>` needs a name").help("write `<slot name=\"title\" />`")),
                    _ => return Err(Diag::new(pos, "`<slot name>` must be a string").help("write `<slot name=\"title\" />`")),
                }
            } else {
                None
            };
            return Ok(Some(Node::Slot { name, pos }));
        }
        if tag != "DataSource" {
            // Native action widgets accept a form field object.
            if let Some(a) = attrs.iter().find(|a| matches!(a.value, AttrValue::Object { .. }) && !(widget && matches!(tag.as_str(), "Button" | "FilePicker" | "Checkbox" | "Toggle" | "Camera" | "PhotoPicker") && a.name == "fields")
                && !(!component && a.name.split_once(':').is_some_and(|(d, _)| matches!(d, "in" | "out" | "transition")))) {
                let takers = if widget { "only native action fields and `<DataSource args>` take one" } else { "only `<DataSource args>` takes one" };
                return Err(Diag::new(pos, format!("`{}={{{{ … }}}}` is an object, and {takers}", a.name)));
            }
        }
        if widget {
            if tag == "Preference" && !attrs.iter().any(|a| a.name == "bind:value") {
                return Err(Diag::new(pos, "`<Preference>` requires `bind:value` to restore local state"));
            }
            crate::native::lower_binding(&tag, &mut attrs, pos)?;
        }
        if tag == "svelte:component" {
            return crate::component_features::dynamic(attrs, children, pos, || self.id()).map(Some);
        }
        if component {
            return self.component(tag, attrs, children, pos).map(Some);
        }
        if (tag == "html" || tag == "body") && children.iter().any(|c| !matches!(c, Node::Text(t) if t.trim().is_empty())) {
            return Err(Diag::new(pos, format!("`<{tag}>` takes attributes only, such as `<{tag} lang=\"en\" />`")).help("the page itself is the body; this tag only sets attributes on the document"));
        }
        if matches!(tag.as_str(), "html" | "body" | "head")
            && let Some(a) = attrs.iter().find(|a| matches!(a.value, AttrValue::Handler { .. }))
        {
            return Err(Diag::new(pos, format!("`<{tag}>` cannot take an event handler (`{}`)", a.name)));
        }
        if tag == "head" && !attrs.is_empty() {
            return Err(Diag::new(pos, "`<head>` takes no attributes"));
        }
        let mut children = children;
        if tag == "head" {
            check_head(&mut children, pos)?;
        }
        if tag == "title" && self.svg_depth == 0 {
            check_title(&children, pos)?;
        }
        let id = self.id();
        crate::component_features::entrance(&mut attrs, pos, &mut self.entrances)?;
        crate::lower::directives(&tag, &mut attrs, pos)?;
        if tag == "textarea" && attrs.iter().any(|a| a.name == "bind:value") && !children.is_empty() {
            return Err(Diag::new(pos,"a bound textarea cannot also have content"));
        }
        let el = Node::Element(Element { id, tag, attrs, children, void, scope: ScopeMark::Open, pos });
        // A `<title>` outside `<head>` is shorthand for `<head><title>…</title></head>`.
        if let Node::Element(e) = &el
            && e.tag == "title"
            && self.svg_depth == 0
            && !self.in_head
        {
            let id = self.id();
            return Ok(Some(Node::Element(Element { id, tag: "head".into(), attrs: Vec::new(), children: vec![el], void: false, scope: ScopeMark::Open, pos })));
        }
        Ok(Some(el))
    }

    fn component(&mut self, tag: String, attrs: Vec<Attr>, body: Vec<Node>, pos: usize) -> Result<Node, Diag> {
        if self.native && crate::native::is_widget(&tag) {
            let id = self.id();
            return Ok(Node::Element(Element { id, tag, attrs, children: body, void: false, scope: ScopeMark::Open, pos }));
        }
        if tag != "DataSource" {
            let id = self.id();
            return Ok(Node::Use { id, name: tag, attrs, children: body, pos });
        }
        let mut source = None;
        let mut load = None;
        let mut bind = "data".to_owned();
        let mut views = Box::<SourceViews>::default();
        let mut empty_when = None;
        let mut args = Vec::new();
        for a in attrs {
            match (a.name.as_str(), a.value) {
                ("source", AttrValue::Parts(p)) => match p.as_slice() {
                    [Part::Expr(Expr::Path { root, segs, .. })] if segs.is_empty() => source = Some(root.clone()),
                    _ => {
                        return Err(Diag::new(pos, "`source` must name an import from \"$sources\""));
                    }
                },
                ("load", AttrValue::Static(v)) => {
                    load = Some(match v.as_str() {
                        "stream" | "parallel" => { views.parallel = v == "parallel"; views.stream = true; Load::Server }
                        "server" => Load::Server,
                        "client" => Load::Client,
                        _ => return Err(Diag::new(pos, "`load` must be \"server\", \"stream\", \"parallel\" or \"client\"")),
                    })
                }
                (n, AttrValue::Bare) if n.starts_with("let:") => bind = n[4..].to_owned(),
                ("hideStale", AttrValue::Bare) if self.native => views.hide_stale = true,
                ("status", AttrValue::Static(v)) if self.native && is_ident(&v) => views.status = Some(v),
                ("as", AttrValue::Static(v)) if self.native && is_ident(&v) => views.alias = Some(v),
                ("poll", AttrValue::Parts(mut parts)) if self.native && parts.len() == 1 => {
                    let Some(Part::Expr(e)) = parts.pop() else { return Err(Diag::new(pos, "poll needs an interval expression")); };
                    views.interval = Some(e);
                }
                ("debounce", AttrValue::Static(v)) if self.native => {
                    views.debounce = Some(v.parse::<u32>().ok().filter(|ms| (1..=60000).contains(ms))
                        .ok_or_else(|| Diag::new(pos, "debounce must be 1 to 60000 milliseconds"))?);
                }
                ("poll", AttrValue::Static(v)) if self.native => {
                    views.poll = Some(v.parse::<u32>().ok().filter(|s| (1..=86400).contains(s))
                        .ok_or_else(|| Diag::new(pos, "poll must be a whole number of seconds from 1 to 86400"))?);
                }
                ("depends", AttrValue::Static(v)) if !v.trim().is_empty() => {
                    views.depends.extend(v.split_whitespace().map(String::from));
                }
                ("emptyWhen", AttrValue::Parts(mut parts)) if parts.len() == 1 => {
                    let Some(Part::Expr(path)) = parts.pop() else {
                        return Err(Diag::new(pos, "emptyWhen needs a list path"));
                    };
                    empty_when = Some(path);
                }
                ("args", AttrValue::Object { entries, .. }) => args = entries,
                ("args", _) => {
                    return Err(Diag::new(pos, "`args` takes an object, such as `args={{ page: 1, slug }}`"));
                }
                (n, _) => {
                    return Err(Diag::new(pos, format!("unexpected attribute `{n}` on <DataSource>")));
                }
            }
        }
        let source = source.ok_or_else(|| Diag::new(pos, "<DataSource> needs `source={…}`"))?;
        let load = load.ok_or_else(|| Diag::new(pos, "<DataSource> needs `load=\"server\"` or `load=\"client\"`"))?;
        if !is_ident(&bind) {
            return Err(Diag::new(pos, "invalid `let:` name"));
        }
        let id = self.id();
        let branch = if empty_when.is_some() { self.id() } else { id };
        let body = views.extract(body, load, &bind, empty_when, branch, pos)?;
        Ok(Node::Source { id, source, views, load, bind, args, body, pos })
    }

    fn attr(&mut self, component: bool) -> Result<Attr, Diag> {
        let pos = self.i;
        let r = self.rest();
        let len = r.find(|c: char| c.is_whitespace() || c == '=' || c == '>' || c == '/').unwrap_or(r.len());
        if len == 0 {
            return Err(Diag::new(pos, "expected an attribute name"));
        }
        let name = r[..len].to_owned();
        self.i += len;
        let is_handler = is_event_name(&name, component);
        if !self.rest().starts_with('=') {
            return Ok(Attr { pos, name, value: AttrValue::Bare });
        }
        self.i += 1;
        let r = self.rest();
        let value = if r.starts_with('{') {
            let (inner, p) = self.braced()?;
            if is_handler || (component && !inner.trim_start().starts_with('{') && (inner.contains("=>") || inner.trim_start().starts_with("function "))) {
                crate::javascript::validate(&inner, p, true)?;
                AttrValue::Handler { js: inner, pos: p }
            } else if inner.trim_start().starts_with('{') {
                AttrValue::Object { entries: object(&inner, p)? }
            } else {
                AttrValue::Parts(vec![Part::Expr(expr::parse(&inner, p)?)])
            }
        } else if let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let end = r[1..].find(q).ok_or_else(|| Diag::new(pos, "unterminated attribute value"))?;
            let raw = r[1..=end].to_owned();
            let base = self.i + 1;
            self.i += end + 2;
            let parts = split_parts(&raw, base)?;
            match parts.as_slice() {
                [] => AttrValue::Static(String::new()),
                [Part::Text(t)] => AttrValue::Static(t.clone()),
                _ if is_handler => {
                    return Err(Diag::new(pos, "event handlers take a single `{…}` value"));
                }
                _ => AttrValue::Parts(parts),
            }
        } else {
            let len = r.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(r.len());
            self.i += len;
            AttrValue::Static(r[..len].to_owned())
        };
        if is_handler && !matches!(value, AttrValue::Handler { .. }) {
            return Err(Diag::new(pos, format!("`{name}` needs a function, for example `{name}={{() => …}}`")));
        }
        Ok(Attr { pos, name, value })
    }
}

/// Parses `{ name: expr, short, … }`, the inside of `args={{ … }}`.
/// `short` is `short: short`. `src` starts at byte offset `base`.
pub(crate) fn object(src: &str, base: usize) -> Result<Vec<(String, Expr)>, Diag> {
    expr::arguments(src, base)
}

fn split_parts(raw: &str, base: usize) -> Result<Vec<Part>, Diag> {
    let mut parts = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let r = &raw[i..];
        if r.starts_with('{') {
            let end = r.find('}').ok_or_else(|| Diag::new(base + i, "unclosed `{` in attribute"))?;
            parts.push(Part::Expr(expr::parse(&r[1..end], base + i + 1)?));
            i += end + 1;
        } else {
            let end = r.find('{').unwrap_or(r.len());
            parts.push(Part::Text(r[..end].to_owned()));
            i += end;
        }
    }
    Ok(parts)
}

/// HTML keeps the historical rule: any `on…` attribute is a handler.
/// Component tags only treat well-known events that way, so a prop can be
/// named `open`.
fn is_event_name(name: &str, component: bool) -> bool {
    if name.len() <= 2 || !name.starts_with("on") {
        return false;
    }
    if !component {
        return true;
    }
    const EVENTS: &[&str] = &[
        "onclick",
        "ondblclick",
        "oninput",
        "onchange",
        "onsubmit",
        "onreset",
        "oninvalid",
        "onkeydown",
        "onkeyup",
        "onkeypress",
        "onfocus",
        "onblur",
        "onmouseenter",
        "onmouseleave",
        "onmouseover",
        "onmouseout",
        "onmousedown",
        "onmouseup",
        "onpointerdown",
        "onpointerup",
        "oncontextmenu",
        "onscroll",
        "onwheel",
        "ondragstart",
        "ondrop",
    ];
    EVENTS.contains(&name)
}

pub fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_' || f == '$') && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
}
