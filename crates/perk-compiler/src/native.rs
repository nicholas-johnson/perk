//! Native screens.
//!
//! A `.native.perk` file is a second view of the same route, not a third
//! rendering of the web template. The web file is still compiled twice — Rust
//! for the first HTML, JavaScript for the blocks that change — and those two
//! stay in lockstep. This module checks the phone view and describes it: a
//! widget tree, a state struct's initial values, and the fields that view
//! reads. Android and iOS share that description. Nothing here draws a pixel.

use std::path::{Path, PathBuf};

use crate::Diag;
use crate::expr::{self, Expr, Op};
use crate::parse::{AttrValue, Node, PageFile, Part};
use crate::script;

/// Which client a view file is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Client {
    Web,
    Native,
}

impl Client {
    pub fn as_str(self) -> &'static str {
        match self {
            Client::Web => "web",
            Client::Native => "native",
        }
    }
}

/// Widgets a native screen may use. These names are reserved: the parser
/// treats them as elements, not as components, on every client.
pub const WIDGETS: &[&str] = &["Button", "Image", "List", "Row", "Screen", "Scroll", "Stack", "Text", "TextField"];

pub fn is_widget(name: &str) -> bool {
    WIDGETS.contains(&name)
}

/// `account.native.perk` is a native view. `account.perk` is not.
pub fn is_native_file(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".native.perk"))
}

/// The route path a view file belongs to.
///
/// `blog/[slug].native.perk` is the same route as `blog/[slug].perk`.
pub fn route_rel(rel: &Path) -> PathBuf {
    let Some(name) = rel.file_name().and_then(|n| n.to_str()) else {
        return rel.to_path_buf();
    };
    let Some(stem) = name.strip_suffix(".native.perk") else {
        return rel.to_path_buf();
    };
    let mut out = rel.to_path_buf();
    out.set_file_name(format!("{stem}.perk"));
    out
}

/// A web page cannot import a native component, and the reverse.
pub fn client_mismatch(from: &Path, component: &Path, spec: &str, pos: usize) -> Option<Diag> {
    if is_native_file(from) == is_native_file(component) {
        return None;
    }
    if is_native_file(from) {
        Some(Diag::new(pos, format!("`{spec}` is a web component, so a native view cannot import it")).help("native views import `$lib/Name.native.perk`"))
    } else {
        Some(Diag::new(pos, format!("`{spec}` is a native component, so a web page cannot import it")).help("web pages import `$lib/Name.perk`"))
    }
}

/// One assignment a native handler is allowed to perform.
#[derive(Debug)]
pub struct Assign {
    pub name: String,
    pub op: &'static str,
    pub expr: Option<Expr>,
}

/// `onclick={() => sort = "title"}` and `() => count += 1`.
///
/// Anything else is free JavaScript, which a phone screen cannot run.
pub fn parse_handler(js: &str, pos: usize) -> Result<Assign, Diag> {
    let js = js.trim();
    let body = if let Some(arrow) = js.find("=>") {
        let params = js[..arrow].trim();
        if params != "()" && !is_param_list(params) {
            return Err(handler_diag(pos));
        }
        js[arrow + 2..].trim()
    } else {
        js
    };
    let body = body.strip_suffix(';').unwrap_or(body).trim();
    if body.is_empty() {
        return Err(handler_diag(pos));
    }
    for op in ["++", "--"] {
        if let Some(name) = body.strip_suffix(op) {
            let name = name.trim();
            if is_ident(name) && !name.contains('.') {
                return Ok(Assign { name: name.to_owned(), op, expr: None });
            }
        }
    }
    let (name, rest) = split_ident(body).ok_or_else(|| handler_diag(pos))?;
    let rest = rest.trim_start();
    let op = ["+=", "-=", "*=", "/=", "="].into_iter().find(|op| rest.starts_with(op)).ok_or_else(|| handler_diag(pos))?;
    // `=` must not be the start of `==` or `===`.
    if op == "=" && rest[1..].starts_with('=') {
        return Err(handler_diag(pos));
    }
    let rhs = rest[op.len()..].trim();
    if rhs.is_empty() {
        return Err(handler_diag(pos));
    }
    let expr = expr::parse(rhs, pos).map_err(|_| handler_diag(pos))?;
    Ok(Assign { name, op, expr: Some(expr) })
}

fn handler_diag(pos: usize) -> Diag {
    Diag::new(pos, "a native handler can only assign `$state`").help("write `onclick={() => sort = \"title\"}`. The right-hand side uses the template expression language; a function body is web-only")
}

fn is_param_list(params: &str) -> bool {
    let Some(inner) = params.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return false;
    };
    let inner = inner.trim();
    inner.is_empty() || is_ident(inner)
}

fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn split_ident(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))?;
    if end == 0 {
        return None;
    }
    Some((s[..end].to_owned(), &s[end..]))
}

/// Widget names are reserved on the web too. A page cannot use them as HTML
/// or as a component.
pub fn reject_web_widgets(nodes: &[Node]) -> Result<(), Diag> {
    for n in nodes {
        match n {
            Node::Element(e) if is_widget(&e.tag) => {
                return Err(Diag::new(e.pos, format!("`<{}>` is a native widget, so a web page cannot use it", e.tag)).help("these names are reserved for `.native.perk` screens. Give a web component a different name"));
            }
            Node::Element(e) => reject_web_widgets(&e.children)?,
            Node::Use { children, .. } => reject_web_widgets(children)?,
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    reject_web_widgets(body)?;
                }
                if let Some(body) = els {
                    reject_web_widgets(body)?;
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } => reject_web_widgets(body)?,
            Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } | Node::Html(_) => {}
        }
    }
    Ok(())
}

/// The phone view: no free JavaScript, no HTML, handlers are assignments.
///
/// `params` are the route's `[name]` segments. `state` is every `$state`
/// name in the composed script.
pub fn check_view(page: &PageFile, params: &[String]) -> Result<(), Diag> {
    if page.prerender.is_some() {
        let pos = page.module_script.as_ref().map_or(0, |(_, p)| *p);
        return Err(Diag::new(pos, "`prerender` is a web view setting").help("a `.native.perk` file is a phone screen; it is not rendered to HTML"));
    }
    if page.style_global {
        let pos = page.style_at.unwrap_or(0);
        return Err(Diag::new(pos, "a native screen has no `<style global>`").help("write `Screen { padding: 16; }`. Selectors are a widget, or a widget and a class"));
    }
    if let Some(style) = &page.style {
        check_style(style, page.style_at.unwrap_or(0))?;
    }
    if let Some((src, base)) = &page.script {
        let parsed = script::parse(src, *base)?;
        let rest = parsed.rest.trim();
        if !rest.is_empty() {
            let at = src.find(rest).map_or(*base, |i| base + i);
            return Err(Diag::new(at, "a native view's script can only import sources and components and declare `$state`").help("event handlers are assignments such as `onclick={() => sort = \"title\"}`. Other logic belongs in a Rust resolver or action"));
        }
    }
    let state = state_names(page)?;
    let mut known: Vec<String> = params.iter().chain(state.iter()).cloned().collect();
    walk(&page.nodes, &state, &mut known)
}

fn state_names(page: &PageFile) -> Result<Vec<String>, Diag> {
    let Some((src, base)) = &page.script else {
        return Ok(Vec::new());
    };
    Ok(script::parse(src, *base)?.state.into_iter().map(|(n, _)| n).collect())
}

fn walk(nodes: &[Node], state: &[String], known: &mut Vec<String>) -> Result<(), Diag> {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Html(_) => {}
            Node::Slot { pos } => {
                return Err(Diag::new(*pos, "`<slot>` belongs in `layout.native.perk` or a native component"));
            }
            Node::Expr { raw: true, expr, .. } => {
                let pos = expr_pos(expr);
                return Err(Diag::new(pos, "`{@html}` is web-only").help("a native screen renders text, not HTML"));
            }
            Node::Expr { .. } => {}
            Node::Use { name, pos, .. } if is_widget(name) => {
                return Err(Diag::new(*pos, format!("`<{name}>` was not parsed as a widget")));
            }
            Node::Use { .. } => {}
            Node::Element(e) => {
                if !is_widget(&e.tag) {
                    return Err(Diag::new(e.pos, format!("`<{}>` is not a native widget", e.tag)).help("native screens use Screen, Stack, Row, Text, Image, List, Button, TextField and Scroll"));
                }
                for a in &e.attrs {
                    if let AttrValue::Handler { js, pos } = &a.value {
                        check_assign(js, *pos, state, known)?;
                    }
                }
                walk(&e.children, state, known)?;
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    walk(body, state, known)?;
                }
                if let Some(body) = els {
                    walk(body, state, known)?;
                }
            }
            Node::Each { item, index, body, .. } => {
                let n = known.len();
                known.push(item.clone());
                if let Some(i) = index {
                    known.push(i.clone());
                }
                walk(body, state, known)?;
                known.truncate(n);
            }
            Node::Source { bind, body, .. } => {
                let n = known.len();
                known.push(bind.clone());
                walk(body, state, known)?;
                known.truncate(n);
            }
        }
    }
    Ok(())
}

fn check_assign(js: &str, pos: usize, state: &[String], known: &[String]) -> Result<(), Diag> {
    let assign = parse_handler(js, pos)?;
    if !state.iter().any(|n| n == &assign.name) {
        return Err(Diag::new(pos, format!("`{}` is not `$state`", assign.name)).help("a native handler can only assign a `$state` variable declared in this view"));
    }
    if let Some(expr) = &assign.expr {
        for root in expr.roots() {
            if !known.iter().any(|n| n == &root) {
                return Err(Diag::new(pos, format!("`{root}` is not defined here")).help("a native handler's expression can read `$state`, the route's `[param]`, or a `<DataSource let:…>` binding"));
            }
        }
    }
    Ok(())
}

fn expr_pos(e: &Expr) -> usize {
    match e {
        Expr::Path { pos, .. } => *pos,
        Expr::Not(inner) => expr_pos(inner),
        Expr::Bin(_, a, _) => expr_pos(a),
        _ => 0,
    }
}

/// Native `<style>`: one widget, or a widget plus a class. Not CSS.
pub fn check_style(css: &str, base: usize) -> Result<(), Diag> {
    let css = strip_comments(css).map_err(|at| Diag::new(base + at, "unclosed comment in a native style").help("native styles have no selectors to comment out; delete the `/*`"))?;
    let mut rest = css.as_str();
    let mut at = 0usize;
    while !rest.is_empty() {
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        rest = trimmed;
        if rest.is_empty() {
            break;
        }
        let Some(brace) = rest.find('{') else {
            return Err(style_diag(base + at));
        };
        let selector = rest[..brace].trim();
        if !widget_selector(selector) {
            return Err(style_diag(base + at));
        }
        let body_at = at + brace + 1;
        rest = &rest[brace + 1..];
        let Some(end) = rest.find('}') else {
            return Err(Diag::new(base + body_at, "unclosed `{` in a native style"));
        };
        check_decls(&rest[..end], base + body_at)?;
        rest = &rest[end + 1..];
        at = body_at + end + 1;
    }
    Ok(())
}

fn style_diag(pos: usize) -> Diag {
    Diag::new(pos, "a native style selector is a widget, or a widget and a class").help("write `Screen { padding: 16; }` or `Text.title { role: title; }`. Combinators, pseudo-classes and `@media` are web CSS")
}

fn widget_selector(selector: &str) -> bool {
    let Some((widget, class)) = selector.split_once('.') else {
        return is_widget(selector);
    };
    is_widget(widget) && !class.is_empty() && !class.contains('.') && is_ident(class)
}

fn check_decls(body: &str, base: usize) -> Result<(), Diag> {
    for decl in body.split(';') {
        let decl = decl.trim();
        if decl.is_empty() {
            continue;
        }
        let Some((name, value)) = decl.split_once(':') else {
            return Err(Diag::new(base, "a native style declaration is `name: value;`").help("write `padding: 16;`"));
        };
        let name = name.trim();
        let value = value.trim();
        if !is_ident(name) || value.is_empty() || value.contains('{') || value.contains('}') {
            return Err(Diag::new(base, "a native style declaration is `name: value;`").help("write `padding: 16;`"));
        }
    }
    let trimmed = body.trim();
    if !trimmed.is_empty() && !trimmed.ends_with(';') {
        return Err(Diag::new(base, "a native style declaration ends with `;`").help("write `padding: 16;`"));
    }
    Ok(())
}

fn strip_comments(css: &str) -> Result<String, usize> {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    let mut base = 0usize;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = start + 2;
        let Some(end) = rest[after..].find("*/") else {
            return Err(base + start);
        };
        out.push(' ');
        let next = after + end + 2;
        base += next;
        rest = &rest[next..];
    }
    out.push_str(rest);
    Ok(out)
}

/// A site path a view links to, without its query or hash.
///
/// External URLs, fragments and protocol-relative links are not routes.
pub fn site_path(href: &str) -> Option<String> {
    let href = href.trim();
    if !href.starts_with('/') || href.starts_with("//") {
        return None;
    }
    let path = href.split(['?', '#']).next().unwrap_or(href);
    let path = if path.len() > 1 { path.trim_end_matches('/') } else { path };
    if path.is_empty() { Some("/".to_owned()) } else { Some(path.to_owned()) }
}

/// `pattern` is `/blog/{slug}` or `/docs/{*path}`. `path` is a concrete URL.
pub fn matches_route(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = if pattern == "/" { Vec::new() } else { pattern.trim_start_matches('/').split('/').filter(|s| !s.is_empty()).collect() };
    let segs: Vec<&str> = if path == "/" { Vec::new() } else { path.trim_start_matches('/').split('/').filter(|s| !s.is_empty()).collect() };
    if let Some(last) = pat.last()
        && last.starts_with("{*")
        && last.ends_with('}')
        && last.len() > 3
    {
        let head = &pat[..pat.len() - 1];
        // A rest parameter matches one or more trailing segments.
        return segs.len() > head.len() && head.iter().zip(segs.iter()).all(|(a, b)| is_one_segment(a) || *a == *b);
    }
    pat.len() == segs.len() && pat.iter().zip(segs).all(|(a, b)| is_one_segment(a) || *a == b)
}

fn is_one_segment(seg: &str) -> bool {
    seg.starts_with('{') && seg.ends_with('}') && !seg.contains('*') && seg.len() > 2
}

/// Static `href` values in a view.
pub fn static_hrefs(nodes: &[Node]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    hrefs(nodes, &mut out);
    out
}

fn hrefs(nodes: &[Node], out: &mut Vec<(String, usize)>) {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } | Node::Html(_) => {}
            Node::Element(e) => {
                href_attrs(&e.attrs, e.pos, out);
                hrefs(&e.children, out);
            }
            Node::Use { attrs, children, pos, .. } => {
                href_attrs(attrs, *pos, out);
                hrefs(children, out);
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    hrefs(body, out);
                }
                if let Some(body) = els {
                    hrefs(body, out);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } => hrefs(body, out),
        }
    }
}

fn href_attrs(attrs: &[crate::parse::Attr], pos: usize, out: &mut Vec<(String, usize)>) {
    for a in attrs {
        if a.name != "href" {
            continue;
        }
        let Some(raw) = static_value(&a.value) else {
            continue;
        };
        if let Some(path) = site_path(&raw) {
            out.push((path, pos));
        }
    }
}

fn static_value(v: &AttrValue) -> Option<String> {
    match v {
        AttrValue::Static(s) => Some(s.clone()),
        AttrValue::Parts(parts) if parts.iter().all(|p| matches!(p, Part::Text(_))) => {
            Some(parts.iter().filter_map(|p| match p { Part::Text(t) => Some(t.as_str()), _ => None }).collect())
        }
        _ => None,
    }
}

/// The widget tree, initial state and style, as one JSON document.
pub fn document(nodes: &[Node], state: &[(String, Expr)], style: Option<&str>) -> Result<String, Diag> {
    let mut fields = Vec::new();
    for (name, expr) in state {
        fields.push(format!("{}:{}", jstr(name), expr_json(expr)));
    }
    let tree = nodes_json(nodes)?;
    Ok(format!("{{\"state\":{{{}}},\"style\":{},\"tree\":{tree}}}", fields.join(","), jstr(style.unwrap_or(""))))
}

fn nodes_json(nodes: &[Node]) -> Result<String, Diag> {
    let mut parts = Vec::new();
    for n in nodes {
        if let Some(part) = node_json(n)? {
            parts.push(part);
        }
    }
    Ok(format!("[{}]", parts.join(",")))
}

fn node_json(n: &Node) -> Result<Option<String>, Diag> {
    Ok(match n {
        Node::Text(t) if t.trim().is_empty() => None,
        Node::Text(t) => Some(format!("{{\"text\":{}}}", jstr(t))),
        Node::Html(_) => None,
        Node::Expr { expr, raw: false, .. } => Some(format!("{{\"expr\":{}}}", expr_json(expr))),
        Node::Expr { raw: true, expr, .. } => {
            return Err(Diag::new(expr_pos(expr), "`{@html}` is web-only"));
        }
        Node::Slot { .. } | Node::Use { .. } => None,
        Node::Element(e) => {
            let mut attrs = Vec::new();
            let mut on = Vec::new();
            for a in &e.attrs {
                match &a.value {
                    AttrValue::Handler { js, pos } => {
                        let assign = parse_handler(js, *pos)?;
                        let event = a.name.strip_prefix("on").unwrap_or(&a.name);
                        let expr = assign.expr.as_ref().map(expr_json).unwrap_or_else(|| "null".into());
                        on.push(format!("{}:{{\"set\":{},\"op\":{},\"expr\":{expr}}}", jstr(event), jstr(&assign.name), jstr(assign.op)));
                    }
                    _ => {
                        if let Some(v) = attr_json(&a.value) {
                            attrs.push(format!("{}:{v}", jstr(&a.name)));
                        }
                    }
                }
            }
            let children = nodes_json(&e.children)?;
            Some(format!("{{\"widget\":{},\"attrs\":{{{}}},\"on\":{{{}}},\"children\":{children}}}", jstr(&e.tag), attrs.join(","), on.join(",")))
        }
        Node::If { branches, els, .. } => {
            let mut arms = Vec::new();
            for (cond, body) in branches {
                arms.push(format!("{{\"when\":{},\"then\":{}}}", expr_json(cond), nodes_json(body)?));
            }
            let else_json = match els {
                Some(body) => format!(",\"else\":{}", nodes_json(body)?),
                None => String::new(),
            };
            Some(format!("{{\"if\":[{}]{else_json}}}", arms.join(",")))
        }
        Node::Each { expr, item, index, body, .. } => {
            let index = index.as_ref().map(|i| jstr(i)).unwrap_or_else(|| "null".into());
            Some(format!("{{\"each\":{},\"item\":{},\"index\":{index},\"body\":{}}}", expr_json(expr), jstr(item), nodes_json(body)?))
        }
        Node::Source { source, load, bind, args, body, .. } => {
            let load = match load {
                crate::parse::Load::Server => "server",
                crate::parse::Load::Client => "client",
            };
            let mut arg_fields = Vec::new();
            for (name, expr) in args {
                arg_fields.push(format!("{}:{}", jstr(name), expr_json(expr)));
            }
            Some(format!(
                "{{\"source\":{},\"load\":{},\"bind\":{},\"args\":{{{}}},\"children\":{}}}",
                jstr(source),
                jstr(load),
                jstr(bind),
                arg_fields.join(","),
                nodes_json(body)?
            ))
        }
    })
}

fn attr_json(v: &AttrValue) -> Option<String> {
    match v {
        AttrValue::Bare => Some("true".into()),
        AttrValue::Static(s) => Some(format!("{{\"lit\":{}}}", jstr(s))),
        AttrValue::Parts(parts) => {
            if let [Part::Expr(e)] = parts.as_slice() {
                Some(expr_json(e))
            } else {
                let mut bits = Vec::new();
                for p in parts {
                    match p {
                        Part::Text(t) => bits.push(format!("{{\"text\":{}}}", jstr(t))),
                        Part::Expr(e) => bits.push(format!("{{\"expr\":{}}}", expr_json(e))),
                    }
                }
                Some(format!("{{\"parts\":[{}]}}", bits.join(",")))
            }
        }
        AttrValue::Handler { .. } | AttrValue::Object { .. } => None,
    }
}

pub fn expr_json(e: &Expr) -> String {
    match e {
        Expr::Str(s) => format!("{{\"lit\":{}}}", jstr(s)),
        Expr::Num(n) => format!("{{\"num\":{n}}}"),
        Expr::Bool(b) => format!("{{\"bool\":{b}}}"),
        Expr::Null => "{\"null\":true}".into(),
        Expr::List(xs) => format!("{{\"list\":[{}]}}", xs.iter().map(expr_json).collect::<Vec<_>>().join(",")),
        Expr::Obj(fs) => {
            let fields = fs.iter().map(|(k, v)| format!("{{\"key\":{},\"value\":{}}}", jstr(k), expr_json(v))).collect::<Vec<_>>().join(",");
            format!("{{\"obj\":[{fields}]}}")
        }
        Expr::Not(inner) => format!("{{\"not\":{}}}", expr_json(inner)),
        Expr::Bin(op, a, b) => {
            let op = match op {
                Op::And => "&&",
                Op::Or => "||",
                Op::Eq => "===",
                Op::Ne => "!==",
                Op::Lt => "<",
                Op::Le => "<=",
                Op::Gt => ">",
                Op::Ge => ">=",
            };
            format!("{{\"op\":{},\"left\":{},\"right\":{}}}", jstr(op), expr_json(a), expr_json(b))
        }
        Expr::Path { root, segs, .. } => {
            let mut parts = vec![jstr(root)];
            parts.extend(segs.iter().map(|s| jstr(s)));
            format!("{{\"path\":[{}]}}", parts.join(","))
        }
    }
}

fn jstr(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_file_strips_only_the_native_suffix() {
        assert_eq!(route_rel(Path::new("account.native.perk")), PathBuf::from("account.perk"));
        assert_eq!(route_rel(Path::new("blog/[slug].native.perk")), PathBuf::from("blog/[slug].perk"));
        assert_eq!(route_rel(Path::new("index.perk")), PathBuf::from("index.perk"));
        assert!(is_native_file(Path::new("src/routes/read.native.perk")));
        assert!(!is_native_file(Path::new("src/routes/read.perk")));
    }

    #[test]
    fn handler_assignments_parse_and_free_javascript_does_not() {
        let ok = parse_handler("() => sort = \"title\"", 0).unwrap();
        assert_eq!(ok.name, "sort");
        assert_eq!(ok.op, "=");
        assert!(parse_handler("() => count += 1", 0).is_ok());
        assert!(parse_handler("count++", 0).is_ok());
        let err = parse_handler("() => { sort = \"title\"; }", 0).unwrap_err();
        assert!(err.msg.contains("assign `$state`"), "{}", err.msg);
        assert!(parse_handler("() => formatDate(sort)", 0).is_err());
    }

    #[test]
    fn style_accepts_a_widget_and_rejects_css() {
        check_style("Screen { padding: 16; }\nText.title { role: title; }\n", 0).unwrap();
        let err = check_style("h1 { color: red; }\n", 0).unwrap_err();
        assert!(err.msg.contains("widget"), "{}", err.msg);
        assert!(check_style("Text Row { gap: 8; }\n", 0).is_err());
        assert!(check_style("Text { padding: 16 }\n", 0).is_err());
    }

    #[test]
    fn links_match_one_dynamic_segment() {
        assert_eq!(site_path("/queue?sort=new#top"), Some("/queue".into()));
        assert_eq!(site_path("https://example.com/queue"), None);
        assert_eq!(site_path("#here"), None);
        assert!(matches_route("/blog/{slug}", "/blog/notes"));
        assert!(!matches_route("/blog/{slug}", "/blog/notes/extra"));
        assert!(matches_route("/work/{slug}/chapter/{id}", "/work/one/chapter/2"));
        assert!(matches_route("/docs/{*path}", "/docs/a/b"));
        assert!(!matches_route("/docs/{*path}", "/docs"));
        assert!(matches_route("/", "/"));
        assert!(!matches_route("/queue", "/reader"));
    }
}
