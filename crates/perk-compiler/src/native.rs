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
use perk_config::NativeBreakpoints;
use crate::expr::{self, Expr, Op};
use crate::parse::{AttrValue, Node, PageFile, Part};
use crate::script;

mod extension;
pub use extension::{NativeContract, NativeType};
mod controls;
pub(crate) mod plan;
mod actions;
#[derive(Default)]
pub struct Handlers {
    assignments: std::collections::BTreeMap<(usize, String), Vec<Assign>>,
    functions: actions::Functions,
    storage: serde_json::Map<String, serde_json::Value>,
    calls: std::collections::BTreeMap<(usize, String), serde_json::Value>,
}
mod input;
mod preference;
mod webview;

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
    /// `(text) => draft = text`: the name the event's value is bound to.
    pub param: Option<String>,
    /// `row.placement = text`: the non-key field written on a keyed `$state` row.
    pub field: Option<String>,
    /// The key field of that row, such as `id`.
    pub key: Option<String>,
    /// The current row's key, evaluated from the enclosing `{#each}`.
    pub key_value: Option<Expr>,
}

/// `onclick={() => sort = "title"}` and `() => count += 1`.
///
/// Anything else is free JavaScript, which a phone screen cannot run.
pub fn parse_handler(js: &str, pos: usize) -> Result<Assign, Diag> {
    let js = js.trim();
    let mut param = None;
    let body = if let Some(arrow) = js.find("=>") {
        let params = js[..arrow].trim();
        let Some(inner) = params.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
            return Err(handler_diag(pos));
        };
        let inner = inner.trim();
        if !inner.is_empty() {
            if !is_ident(inner) {
                return Err(handler_diag(pos));
            }
            param = Some(inner.to_owned());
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
                return Ok(Assign { name: name.to_owned(), op, expr: None, param, field: None, key: None, key_value: None });
            }
        }
    }
    let (name, rest) = split_ident(body).ok_or_else(|| handler_diag(pos))?;
    let rest = rest.trim_start();
    let (field, rest) = if let Some(after) = rest.strip_prefix('.') {
        let (field, rest) = split_ident(after).ok_or_else(|| handler_diag(pos))?;
        (Some(field), rest.trim_start())
    } else {
        (None, rest)
    };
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
    Ok(Assign { name, op, expr: Some(expr), param, field, key: None, key_value: None })
}

fn handler_diag(pos: usize) -> Diag {
    Diag::new(pos, "a native handler can only assign `$state`").help("write `onclick={() => sort = \"title\"}` or `oninput={(text) => row.placement = text}` in a keyed list. Use template expressions on the right and separate multiple assignments with semicolons inside braces")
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

fn widget_binding(tag: &str) -> Option<(&'static str, &'static str)> {
    if controls::presentation(tag) { Some(("bind:open", "open")) }
    else if tag == "Image" { Some(("bind:scale", "scale")) }
    else if matches!(tag, "Camera" | "PhotoPicker" | "FilePicker") { Some(("bind:file", "file")) }
    else if matches!(tag, "TextField" | "Preference") || controls::input_type(tag).is_some() {
        Some(("bind:value", "value"))
    } else { None }
}

/// Use the normal value attribute and edit action on both platforms. The
/// assignment checker subsequently verifies that the target is writable state.
pub(crate) fn lower_binding(tag: &str, attrs: &mut Vec<crate::parse::Attr>, pos: usize) -> Result<(), Diag> {
    let Some((binding, property)) = widget_binding(tag) else { return Ok(()) };
    let Some(index) = attrs.iter().position(|a| a.name == binding) else { return Ok(()) };
    let event = if binding == "bind:file" { "onfile" } else { "oninput" };
    if attrs.iter().enumerate().any(|(i, a)| i != index && (a.name == binding || a.name == property || a.name == event)) {
        return Err(Diag::new(pos, format!("`{binding}` already sets `{property}` and `{event}` on `<{tag}>`")));
    }
    let attr = &mut attrs[index];
    if matches!(attr.value, AttrValue::Bare) {
        attr.value = AttrValue::Parts(vec![Part::Expr(Expr::Path { root: property.into(), segs: vec![], pos })]);
    }
    let target = match &attr.value {
        AttrValue::Parts(parts) => match parts.as_slice() {
            [Part::Expr(Expr::Path { root, segs, .. })] if segs.is_empty() => Some(root.clone()),
            [Part::Expr(Expr::Path { root, segs, .. })] if segs.len() == 1 => Some(format!("{root}.{}", segs[0])),
            _ => None,
        },
        _ => None,
    }.ok_or_else(|| Diag::new(pos, format!("bind a {tag} to a `$state` variable or a non-key field of a keyed row")).help(format!("write `{binding}={{draft}}` or `{binding}={{row.placement}}`")))?;
    attr.name = property.into();
    attrs.push(crate::parse::Attr {
        pos,
        name: event.into(),
        value: AttrValue::Handler { js: format!("(__perkInput) => {target} = __perkInput"), pos },
    });
    Ok(())
}

/// The phone view: no free JavaScript, no HTML, handlers are assignments.
///
/// `params` are the route's `[name]` segments. `state` is every `$state`
/// name in the composed script.
pub fn check_view(page: &PageFile, params: &[String]) -> Result<Handlers, Diag> {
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
    let mut checks = ScreenChecks::default();
    let state = if let Some((src, base)) = &page.script {
        let parsed = script::parse_native(src, *base)?;
        if let Some((_, Expr::Path { pos, .. })) = parsed.state.iter().find(|(_, v)| matches!(v, Expr::Path { .. })) {
            return Err(Diag::new(*pos, "a phone screen loads its data after launch").help("use a DataSource in the native screen and initialise local state with a literal"));
        }
        let rest = parsed.rest.trim();
        if !rest.is_empty() {
            let at = src.find(rest).map_or(*base, |i| base + i);
            checks.handlers.functions = actions::parse(rest, at, &parsed.state, params)?;
        }
        parsed.state
    } else { Vec::new() };
    let mut known: Vec<String> = params.iter().chain(state.iter().map(|(name, _)| name)).cloned().collect();
    if known.iter().any(|name| name == "viewport") {
        return Err(Diag::new(0, "native screens reserve `viewport` for the window size"));
    }
    known.push("viewport".into());
    walk(&page.nodes, &state, &mut known, &mut Vec::new(), &mut checks, None, &mut Vec::new())?;
    for (name, pos) in checks.targets {
        if !checks.sources.contains(&name) {
            return Err(Diag::new(pos, format!("this screen has no DataSource named {name}")));
        }
    }
    let stores:Vec<_>=checks.handlers.storage.get("collection").into_iter()
       .chain(checks.handlers.storage.get("collections").and_then(|v|v.as_array()).into_iter().flatten())
       .filter_map(|v|v["name"].as_str()).collect();
    for function in checks.handlers.functions.values() { actions::targets(&function["steps"],&stores,&checks.sources)?; }
    Ok(checks.handlers)
}

/// What a widget may hold between its tags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    /// Nothing: `<Image />`, `<TextField />`.
    None,
    /// Text and expressions only.
    Text,
    /// Other widgets.
    Any,
}

/// One widget: the attributes and events it takes. The set is closed, so a
/// screen that compiles is a screen both phones can draw.
struct Widget {
    name: &'static str,
    attrs: &'static [&'static str],
    events: &'static [&'static str],
    content: Content,
}

// Keep parser recognition, editor completions and validation in one catalogue.
macro_rules! widgets {
    ($($name:literal => $attrs:expr, $events:expr, $content:ident;)*) => {
        pub const WIDGETS: &[&str] = &[$($name),*];
        const SPECS: &[Widget] = &[$(Widget {
            name: $name, attrs: &$attrs, events: &$events, content: Content::$content,
        }),*];
    };
}

widgets! {
    "Alert" => ["class", "open", "title", "message"], ["oninput", "onconfirm"], None;
    "Audio" => ["class", "src", "label", "seek"],
        ["onstatus", "onplay", "onpause", "onended", "onerror", "ontimeupdate", "ondurationchange", "onseeked", "onprogress"], None;
    "Avatar" => ["class", "src", "alt"], [], None;
    "Badge" => ["class"], [], Text;
    "Button" => ["busy", "key", "confirmLeave", "command", "result", "invalidate", "refresh", "profile", "action", "reset", "class", "disabled", "fields", "href", "label", "more"], ["onclick", "onlongpress"], Any;
    "Camera" => ["collection", "accept", "action", "class", "fields", "file", "label", "maxBytes", "name"], ["onfile", "onstatus"], None;
    "Canvas" => ["class", "commands", "label"], [], None;
    "Carousel" => ["class"], [], Any;
    "Chart" => ["class", "kind", "label", "labels", "values"], [], None;
    "Checkbox" => ["class", "label", "value", "disabled", "readonly", "action", "fields"], ["oninput"], None;
    "Confirm" => ["class", "open", "title", "message"], ["oninput", "onconfirm", "oncancel"], None;
    "DatePicker" => ["class", "label", "value", "disabled", "readonly"], ["oninput"], None;
    "Dialog" => ["class", "open", "title", "confirmLeave"], ["oninput", "ondismiss"], Any;
    "Disclosure" => ["class", "open", "label"], ["oninput"], Any;
    "Divider" => ["class"], [], None;
    "Download" => ["class", "label", "src", "maxBytes"], ["onprogress", "onstatus"], None;
    "FilePicker" => ["collection", "accept", "action", "class", "fields", "file", "label", "maxBytes", "name", "stream"], ["onfile", "onstatus", "onprogress"], None;
    "Grid" => ["class", "columns", "minColumnWidth"], [], Any;
    "Icon" => ["class", "name", "label"], [], None;
    "Image" => ["alt", "attempt", "class", "collection", "fallback", "scale", "src", "zoom"],
        ["onerror", "onfallback", "oninput"], None;
    "List" => ["class", "scroll"], ["onvisible"], Any;
    "Menu" => ["class", "label"], [], Any;
    "Map" => ["class","label","latitude","longitude","zoom","markers","tiles","attribution"], ["onselect"], None;
    "NativeView" => ["name", "props", "events"], [], None;
    "Service" => ["name", "props", "events", "identity", "channel"], [], None;
    "Effect" => ["watch"], ["onrun"], None;
    "Appearance" => ["navigationBar", "titleMode", "barScheme", "tabBar"], [], None;
    "Overlay" => ["class"], [], Any;
    "Pager" => ["class"], [], Any;
    "PhotoPicker" => ["collection", "accept", "action", "class", "fields", "file", "label", "maxBytes", "name"], ["onfile", "onstatus"], None;
    "Picker" => ["class", "label", "value", "disabled", "readonly", "options", "labels"], ["oninput"], None;
    "Preference" => ["action", "key", "retry", "retryable", "scope", "value"], ["oninput", "onsaved", "onstatus"], None;
    "Progress" => ["class", "label", "value"], [], None;
    "Purchase" => ["class", "label", "product", "action"], ["onstatus"], None;
    "RestorePurchases" => ["class", "label", "product", "action"], ["onstatus"], None;
    "RadioGroup" => ["class", "label", "value", "disabled", "readonly", "options", "labels"], ["oninput"], None;
    "Row" => ["adaptive", "class", "href"], [], Any;
    "RichText" => ["class", "heading", "value"], [], None;
    "Screen" => ["navigationBar", "titleMode", "barScheme", "tabBar", "class", "title", "theme", "collection", "collections", "collectionId", "query", "publication", "sync", "syncState", "live", "shared", "confirmLeave", "messages"], ["onforeground", "onresume"], Any;
    "Scroll" => ["class", "horizontal", "scroll"], ["onvisible", "onend"], Any;
    "SearchField" => ["class", "label", "value", "disabled", "readonly", "placeholder"], ["oninput", "onsubmit"], None;
    "Section" => ["class", "title"], [], Any;
    "SegmentedControl" => ["class", "label", "value", "disabled", "readonly", "options", "labels"], ["oninput"], None;
    "Sidebar" => ["class"], [], Any;
    "Detail" => ["class"], [], Any;
    "SplitView" => ["class", "open"], ["oninput"], Any;
    "Sheet" => ["class", "open", "title", "confirmLeave"], ["oninput", "ondismiss"], Any;
    "Slider" => ["class", "label", "value", "disabled", "readonly", "min", "max", "step"], ["oninput", "oncommit"], None;
    "Snackbar" => ["class", "open", "message"], ["oninput"], None;
    "Spacer" => ["class"], [], None;
    "Spinner" => ["class", "label"], [], None;
    "Stack" => ["class"], [], Any;
    "Stepper" => ["class", "label", "value", "disabled", "readonly", "min", "max", "step"], ["oninput"], None;
    "SwipeAction" => ["class", "label"], ["onclick"], Any;
    "Text" => ["class", "selectable", "animate", "format", "value", "currency", "locale", "one", "other", "zero", "two", "few", "many", "message", "abbreviated", "zone", "mode"], ["ontap", "onlongpress"], Text;
    "TextField" => ["class", "kind", "label", "multiline", "placeholder", "rows", "value", "disabled", "readonly", "record", "initial", "error", "focus"], ["oninput", "onsubmit", "onfocus"], None;
    "TimePicker" => ["class", "label", "value", "disabled", "readonly"], ["oninput"], None;
    "Toast" => ["class", "open", "message"], ["oninput"], None;
    "Toggle" => ["class", "label", "value", "disabled", "readonly", "action", "fields"], ["oninput"], None;
    "Toolbar" => ["class"], [], Any;
    "ToolbarItem" => ["class"], [], Any;
    "Video" => ["class", "src", "label"], [], None;
    "WebView" => ["id", "policy", "src", "asset", "class", "external", "send", "receive", "guard", "exchange", "grant"], ["onstatus"], None;
}

/// Keyboards and entry modes a `<TextField kind>` can ask for.
pub const FIELD_KINDS: &[&str] = &["text", "email", "number", "password", "url"];

/// Widgets that cannot sit inside a `<Button>`: a press has one target.
const NOT_IN_BUTTON: &[&str] = &["Button", "FilePicker", "List", "NativeView", "Scroll", "TextField", "WebView"];

pub(crate) fn catalogue() -> serde_json::Value {
    let mut entries = serde_json::Map::new();
    for w in SPECS {
        let mut attributes = w.attrs.to_vec();
        if let Some((binding, _)) = widget_binding(w.name) { attributes.push(binding); }
        entries.insert(w.name.into(), serde_json::json!({
            "attributes": attributes, "events": w.events,
            "content":match w.content {Content::None=>"none",Content::Text=>"text",Content::Any=>"widgets"}
        }));
    }
    serde_json::Value::Object(entries)
}

fn spec(tag: &str) -> Option<&'static Widget> {
    SPECS.iter().find(|w| w.name == tag)
}

/// `a`, `a and b`, `a, b and c`, each in backticks.
fn listed(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

fn takes(w: &Widget) -> String {
    let all: Vec<&str> = w.attrs.iter().chain(w.events.iter()).copied().collect();
    format!("`<{}>` takes {}", w.name, listed(&all))
}

fn is_blank(nodes: &[Node]) -> bool {
    nodes.iter().all(|n| matches!(n, Node::Text(t) if t.trim().is_empty()))
}

/// The first widget in `nodes`, looking through `{#if}`, `{#each}` and `<DataSource>`.
fn first_widget(nodes: &[Node]) -> Option<&crate::parse::Element> {
    for n in nodes {
        let found = match n {
            Node::Element(e) if e.tag.starts_with('\0') => first_widget(&e.children),
            Node::Element(e) => Some(e),
            Node::If { branches, els, .. } => branches.iter().find_map(|(_, body)| first_widget(body)).or_else(|| els.as_ref().and_then(|body| first_widget(body))),
            Node::Each { body, .. } | Node::Source { body, .. } => first_widget(body),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Checks one widget against its closed attribute set.
///
/// `inside` names the widgets around it, outermost first.
fn check_widget(e: &crate::parse::Element, state: &[(String, Expr)], known: &[String], inside: &[&'static str], handlers: &mut Handlers, rows: &[KeyedRow]) -> Result<&'static Widget, Diag> {
    let Some(w) = spec(&e.tag) else {
        return Err(Diag::new(e.pos, format!("`<{}>` is not a native widget", e.tag)).help("use a native widget such as Screen, Stack, Text, Button or Picker, or import a .native.perk component"));
    };
    let tag = w.name;
    if matches!(tag, "Sidebar" | "Detail") && inside.last() != Some(&"SplitView") {
        return Err(Diag::new(e.pos, format!("<{tag}> belongs inside <SplitView>")));
    }
    if tag == "SplitView" {
        let panes: Vec<_> = e.children.iter().filter(|n| !matches!(n, Node::Text(t) if t.trim().is_empty())).collect();
        if inside.last() != Some(&"Screen") || !matches!(panes.as_slice(),
            [Node::Element(left), Node::Element(right)] if left.tag == "Sidebar" && right.tag == "Detail") {
            return Err(Diag::new(e.pos, "place <SplitView> directly in <Screen> with <Sidebar> followed by <Detail>"));
        }
    }
    if tag == "Screen"
        && let Some(outer) = inside.last()
    {
        return Err(Diag::new(e.pos, format!("`<Screen>` is the whole screen, so it cannot go inside `<{outer}>`")).help("a view has one `<Screen>`, around everything else"));
    }
    if inside.contains(&"Button")
        && (NOT_IN_BUTTON.contains(&tag)
            || (tag == "Image" && e.attrs.iter().any(|a| a.name == "zoom"))
            || (!w.events.is_empty() && tag != "Preference" && tag != "Image")
            || matches!(tag, "Menu" | "Video" | "Pager" | "Carousel"))
    {
        return Err(Diag::new(e.pos, format!("`<{tag}>` cannot go inside a `<Button>`")).help("a press has one target. Put them side by side in a `<Row>`"));
    }
    match w.content {
        Content::None if !is_blank(&e.children) => {
            let example = match tag {
                "FilePicker" => r#"<FilePicker label="Upload" name="file" action="/upload" />"#,
                "Preference" => r#"<Preference key="label" bind:value={label} />"#,
                "NativeView" => r#"<NativeView name="Dial" />"#,
                "WebView" => r#"<WebView id="panel" policy="local" asset="index.html" />"#,
                "Image" => r#"<Image src="/logo.png" alt="Perk" />"#,
                "TextField" => r#"<TextField value={name} oninput={(text) => name = text} />"#,
                _ => return Err(Diag::new(e.pos, format!("`<{tag}>` takes no content")).help(takes(w))),
            };
            return Err(Diag::new(e.pos, format!("`<{tag}>` takes no content")).help(format!("write `{example}`")));
        }
        Content::Text => {
            if let Some(child) = first_widget(&e.children) {
                return Err(Diag::new(child.pos, format!("`<{tag}>` holds text, not `<{}>`", child.tag)).help("close the `<Text>` first, or put both in a `<Row>`"));
            }
        }
        _ => {}
    }

    let contract = extension::contract(e)?;
    let mut seen: Vec<&str> = Vec::new();
    for a in &e.attrs {
        let name = a.name.as_str();
        if seen.contains(&name) {
            return Err(Diag::new(e.pos, format!("`{name}` is set twice on `<{tag}>`")));
        }
        seen.push(name);
        if let AttrValue::Handler { js, pos } = &a.value {
            if !(w.events.contains(&name) || tag == "WebView" && name.starts_with("on")
                || name.strip_prefix("on").is_some_and(|n| contract.as_ref().is_some_and(|c| c.events.contains_key(n)))) {
                let help = match name {
                    "onclick" => "`<Button onclick={() => count += 1}>` is the widget that takes a press".to_owned(),
                    "oninput" => "`<TextField oninput={(text) => name = text}>` is the widget that takes typing".to_owned(),
                    _ => "use an event declared for this widget".to_owned(),
                };
                return Err(Diag::new(*pos, format!("`<{tag}>` has no `{name}` event")).help(help));
            }
            if let Some((call, reads)) = actions::call(&handlers.functions, js, *pos, known, state, name)? {
                if call["eventInput"]==true && name=="oninput" {
                    let ty=controls::input_type(tag).unwrap_or(NativeType::String);
                    if handlers.functions[call["run"].as_str().unwrap()]["params"][0]["type"]!=ty.tag(){
                        return Err(Diag::new(*pos,format!("{tag} oninput expects a {} parameter",ty.tag())))
                    }
                }
                handlers.calls.insert((e.id, a.name.clone()), call);
                handlers.assignments.insert((e.id, a.name.clone()), reads);
                continue;
            }
            let steps = handler_steps(js, *pos)?;
            let assignments = steps.iter().map(|s| check_assign(s, *pos, state, known, rows)).collect::<Result<Vec<_>, _>>()?;
            let assign = &assignments[0];
            if !matches!(tag, "NativeView" | "Service" | "WebView") && matches!(name, "onclick" | "ontap" | "onlongpress" | "onconfirm" | "oncancel" | "onsubmit" | "onplay" | "onpause" | "onended" | "onerror" | "onresume" | "ondismiss")
                && let Some(param) = &assign.param
            {
                return Err(Diag::new(*pos, format!("`{name}` passes no value, so `({param})` has nothing to hold")).help("write `onclick={() => count += 1}`. `oninput` passes the text in a field"));
            }
            handlers.assignments.insert((e.id, a.name.clone()), assignments);
            continue;
        }
        if name == "delivery" {
            if !matches!(static_value(&a.value).as_deref(), Some("queue" | "latest" | "drop")) {
                return Err(Diag::new(e.pos, "delivery must be queue, latest or drop"));
            }
            continue;
        }
        if !(w.attrs.contains(&name) || tag == "WebView" && name.starts_with("value-")
            || name.strip_prefix("value-").is_some_and(|n| contract.as_ref().is_some_and(|c| c.props.contains_key(n)))) {
            return Err(Diag::new(e.pos, format!("`<{tag}>` has no `{name}` attribute")).help(takes(w)));
        }
        check_attr(tag, name, &a.value, e.pos)?;
    }

    let has = |n: &str| e.attrs.iter().any(|a| a.name == n);
    if tag == "Effect" && (!has("watch") || !has("onrun")) {
        return Err(Diag::new(e.pos, "Effect needs watch and onrun"));
    }
    match tag {
        "Screen" => {
            let text = |name: &str| e.attrs.iter().find(|a| a.name == name).and_then(|a| static_value(&a.value));
            if let Some(names)=text("collections"){
                let mut specs=vec![];
                let mut used=std::collections::BTreeSet::new();
                for declaration in names.split_whitespace(){
                    let parts:Vec<_>=declaration.split(':').collect();
                    let [name,status,id,rest @ ..]=parts.as_slice() else {
                        return Err(Diag::new(e.pos,"use collections=\"items:status:stableId:/sync notes:local:notes\""))
                    };
                    let path=rest.first().copied().unwrap_or("");
                    if !is_ident(id)|| !used.insert(*name) || !used.insert(*status) || rest.len()>1 ||
                       !state.iter().any(|(n,x)| n==name && matches!(x,Expr::List(_))) ||
                       !state.iter().any(|(n,x)| n==status && matches!(x,Expr::Obj(_))) ||
                       !path.is_empty() && (!path.starts_with('/') || path.starts_with("//") || path.contains('\\')) {
                        return Err(Diag::new(e.pos,"invalid collection binding, id or sync path"))
                    }
                    specs.push(serde_json::json!({"name":name,"status":status,"id":id,"path":path,"live":!path.is_empty()}));
                }
                if has("collection")||specs.is_empty(){return Err(Diag::new(e.pos,"use one collection declaration"))}
                handlers.storage.insert("collections".into(),serde_json::json!(specs));
            }
            if has("collection") || has("sync") || has("syncState") || has("live") {
                let Some((name, status)) = text("collection").zip(text("syncState")) else {
                    return Err(Diag::new(e.pos, "collection and syncState must name local $state variables"));
                };
                if !state.iter().any(|(n,v)| *n==name && matches!(v,Expr::List(items) if items.is_empty())) ||
                   !state.iter().any(|(n,v)| *n==status && matches!(v,Expr::Obj(_))) {
                    return Err(Diag::new(e.pos, "initialize collection with [] and syncState with {}"));
                }
                if (has("sync") || has("live")) && !e.attrs.iter().any(|a| a.name == "sync" && input::local_action(&a.value)) {
                    return Err(Diag::new(e.pos, "sync needs a literal local command path"));
                }
                let id=text("collectionId").unwrap_or_else(||name.clone());
                let query=text("query");
                if has("query") && !state.iter().any(|(n,x)| Some(n)==query.as_ref() && matches!(x,Expr::Obj(_))) {
                    return Err(Diag::new(e.pos,"query must name a local options object"))
                }
                let publication=text("publication").unwrap_or_else(||"complete".into());
                if !is_ident(&id) || !matches!(publication.as_str(),"complete"|"early") {
                    return Err(Diag::new(e.pos,"invalid collectionId or publication policy"))
                }
                handlers.storage.insert("collection".into(), serde_json::json!({"id":id,"name":name,"status":status,"path":text("sync").unwrap_or_default(),"live":has("live"),"query":query,"publication":publication}));
            }
            if has("messages") {
                let key = text("messages").unwrap_or_default();
                if !state.iter().any(|(n,v)| n==&key && matches!(v,Expr::Obj(_))) {return Err(Diag::new(e.pos,"messages must name a $state object of translations"))}
                handlers.storage.insert("messages".into(),serde_json::json!(key));
            }
            if has("shared") {
                let keys = text("shared").unwrap_or_default();
                let names: Vec<_> = keys.split_whitespace().collect();
                if names.is_empty() || names.iter().any(|k| !state.iter().any(|(n,_)| n==*k) || text("collection").as_deref()==Some(*k) || text("syncState").as_deref()==Some(*k)) {
                    return Err(Diag::new(e.pos, "shared requires space-separated, ordinary $state names"));
                }
                handlers.storage.insert("shared".into(), serde_json::json!(names));
            }
        }
        "Button" => {
            let does: Vec<&str> = ["onclick", "href", "action", "more", "command", "refresh", "profile"].into_iter().filter(|n| has(n)).collect();
            if does.len() > 1 {
                return Err(Diag::new(e.pos, format!("a `<Button>` does one thing, and this one has {}", listed(&does))).help("`onclick` assigns `$state`, `href` opens a screen, and `action` posts to the server. Use one"));
            }
            let get = |name| e.attrs.iter().find(|a| a.name == name).map(|a| &a.value);
            if let Some(busy)=get("busy") && (!has("onclick") || !static_value(busy).is_some_and(|s| state.iter().any(|(name,v)| *name==s && matches!(v,Expr::Bool(false))))) {
                return Err(Diag::new(e.pos, "busy needs an onclick function and a boolean state initialized to false"));
            }
            if let Some(reset) = get("reset")
                && (!has("action") || !static_value(reset).is_some_and(|s| state.iter().any(|(name, _)| *name == s))) {
                return Err(Diag::new(e.pos, "reset needs an action and the name of a writable $state variable"));
            }
            if has("confirmLeave") && !has("href") {
                return Err(Diag::new(e.pos, "confirmLeave requires a destination href"));
            }
            if has("command") {
                if !get("command").is_some_and(input::local_action) {
                    return Err(Diag::new(e.pos, "command needs a literal local path"));
                }
                if !get("result").and_then(static_value).is_some_and(|key| state.iter().any(|(name, _)| *name == key)) {
                    return Err(Diag::new(e.pos, "command needs result naming a writable $state variable"));
                }
            } else if has("result") || has("invalidate") {
                return Err(Diag::new(e.pos, "result and invalidate require command"));
            }
            for name in ["invalidate", "refresh"] {
                if let Some(v) = get(name) && !static_value(v).is_some_and(|s| is_ident(&s)) {
                    return Err(Diag::new(e.pos, format!("{name} needs a literal source name")));
                }
            }
            if has("fields") && !has("action") && !has("command") {
                return Err(Diag::new(e.pos, "`fields` are sent with an `action`, and this `<Button>` has none").help("write `<Button action=\"/add\" fields={{ text: draft }}>`"));
            }
        }
        "FilePicker" | "TextField" => {
            input::check(e)?;
            if tag == "TextField" && (has("record") || has("initial")) {
                let bound = e.attrs.iter().any(|a| a.name == "oninput" && matches!(&a.value,
                    AttrValue::Handler { js, .. } if js.starts_with("(__perkInput) => ")));
                if !has("record") || !has("initial") || !bound {
                    return Err(Diag::new(e.pos, "initial and record require each other and bind:value"));
                }
            }
        }
        "Text" if has("format") => {
            let format = e.attrs.iter().find(|a|a.name=="format").and_then(|a|static_value(&a.value));
            let valid = match format.as_deref(){
                Some("rich") => true,
                Some("date" | "number" | "instant" | "relative" | "stamp") => has("value"),
                Some("currency") => has("value") && has("currency"),
                Some("plural") => has("value") && has("one") && has("other"),
                _ => false
            };
            if !valid {return Err(Diag::new(e.pos,"expected rich text, date, instant, relative, stamp, number, currency with code, or plural with one and other forms"))}
        }
        "Preference" => preference::check(e)?,
        "Image" => {
            if !has("src") {
                return Err(Diag::new(e.pos, "`<Image>` needs `src`").help("write `<Image src=\"/logo.png\" alt=\"Perk\" />`"));
            }
            if has("zoom") && has("collection") {
                return Err(Diag::new(e.pos, "`zoom` cannot be used with `collection`").help("zoom a server or HTTPS picture, not a local attachment"));
            }
            if !has("zoom") {
                for name in ["fallback", "attempt", "scale", "onerror", "onfallback", "oninput"] {
                    if has(name) {
                        return Err(Diag::new(e.pos, format!("`{name}` needs `zoom` on `<Image>`")).help("add `zoom` to enable pinch, pan and load events"));
                    }
                }
            }
        }
        _ => {}
    }
    if matches!(tag,"Camera"|"PhotoPicker"|"FilePicker"|"Image") && has("collection") {
        let name=e.attrs.iter().find(|a|a.name=="collection").and_then(|a|static_value(&a.value)).unwrap_or_default();
        if !handlers.storage.get("collection").into_iter()
            .chain(handlers.storage.get("collections").and_then(|v|v.as_array()).into_iter().flatten())
            .any(|v|v["name"]==name){return Err(Diag::new(e.pos,"expected a declared collection for this file"))}
    }
    controls::check(e, state, inside)?;
    Ok(w)
}

fn check_attr(tag: &str, name: &str, value: &AttrValue, pos: usize) -> Result<(), Diag> {
    let one_expr = |v: &AttrValue| matches!(v, AttrValue::Parts(parts) if matches!(parts.as_slice(), [Part::Expr(_)]));
    match name {
        "fields" => {
            if !matches!(value, AttrValue::Object { .. }) {
                return Err(Diag::new(pos, "`fields` takes an object").help("write `fields={{ id: item.id, text: draft }}`. Each name is a form field the action reads"));
            }
        }
        "selectable" | "animate" | "abbreviated" | "zone" if tag == "Text" && matches!(value, AttrValue::Bare) => {}
        "live" if tag == "Screen" && matches!(value, AttrValue::Bare) => {}
        "adaptive" if tag == "Row" && matches!(value, AttrValue::Bare) => {}
        "adaptive" if tag == "Row" => return Err(Diag::new(pos, "write `<Row adaptive>`")),
        "multiline" if tag == "TextField" => {}
        "stream" if tag == "FilePicker" && matches!(value, AttrValue::Bare) => {}
        "retryable" if tag == "Preference" => {}
        "horizontal" if tag == "Scroll" && matches!(value, AttrValue::Bare) => {}
        "zoom" if tag == "Image" && matches!(value, AttrValue::Bare) => {}
        "zoom" if tag == "Image" => return Err(Diag::new(pos, "write `<Image zoom>`")),
        "disabled" | "readonly" | "confirmLeave" | "focus" => {
            if !matches!(value, AttrValue::Bare) && !one_expr(value) {
                return Err(Diag::new(pos, format!("`{name}` is written bare or as one expression")).help("write `disabled` or `disabled={count === 0}`"));
            }
        }
        "class" => match value {
            AttrValue::Static(s) if is_ident(s) && !s.contains('$') => {}
            v if one_expr(v) => {}
            _ => {
                return Err(Diag::new(pos, "`class` is one name, or one expression that gives a name").help("write `class=\"title\"` or `class={item.textClass}`, and style it with `Text.title { role: title; }`"));
            }
        },
        "kind" if tag == "Chart" => match value {
            AttrValue::Static(s) if matches!(s.as_str(), "bars" | "line" | "heat") => {}
            v if one_expr(v) => {}
            _ => {
                return Err(Diag::new(pos, "`kind` is `bars`, `line` or `heat`").help("write `kind=\"bars\"` for columns, `kind=\"line\"` for a trend, or `kind=\"heat\"` for a strip"));
            }
        },
        "kind" => match value {
            AttrValue::Static(s) if FIELD_KINDS.contains(&s.as_str()) => {}
            _ => {
                return Err(Diag::new(pos, "`kind` is `text`, `email`, `number`, `password` or `url`").help("write `kind=\"email\"`. It picks the keyboard, and `password` hides what is typed"));
            }
        },
        _ => {
            if matches!(value, AttrValue::Bare) {
                return Err(Diag::new(pos, format!("`{name}` on `<{tag}>` needs a value")).help(format!("write `{name}=\"…\"` or `{name}={{expr}}`")));
            }
            if name == "action"
                && let Some(path) = static_value(value)
                && (!path.starts_with('/') || path.starts_with("//"))
            {
                return Err(Diag::new(pos, format!("`action=\"{path}\"` is not a path on this server")).help("an action is one of this app's own routes, such as `action=\"/add\"`"));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct ScreenChecks {
    handlers: Handlers,
    views: webview::Views,
    sources: std::collections::BTreeSet<String>,
    targets: Vec<(String, usize)>,
}

/// One enclosing `{#each}` that a handler can write back into.
#[derive(Clone)]
struct KeyedRow {
    item: String,
    list: Option<String>,
    key: Option<String>,
}

fn keyed_row(expr: &Expr, item: &str, key: &Option<Expr>, state: &[(String, Expr)]) -> KeyedRow {
    let list = match expr {
        Expr::Path { root, segs, .. } if segs.is_empty() && state.iter().any(|(n, v)| n == root && matches!(v, Expr::List(_))) => Some(root.clone()),
        _ => None,
    };
    let key = match key {
        Some(Expr::Path { root, segs, .. }) if root == item && segs.len() == 1 => Some(segs[0].clone()),
        _ => None,
    };
    KeyedRow { item: item.to_owned(), list, key }
}

fn walk(nodes: &[Node], state: &[(String, Expr)], known: &mut Vec<String>, inside: &mut Vec<&'static str>, checks: &mut ScreenChecks, pager: Option<&str>, rows: &mut Vec<KeyedRow>) -> Result<(), Diag> {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Html(_) => {}
            Node::Slot { pos, .. } => {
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
                if e.tag.starts_with('\0') {
                    walk(&e.children, state, known, inside, checks, pager, rows)?;
                    continue;
                }
                let w = check_widget(e, state, known, inside, &mut checks.handlers, rows)?;
                if w.name == "Button" && let Some(attr) = e.attrs.iter().find(|a| a.name == "more") {
                    if pager.is_none() || static_value(&attr.value).as_deref() != pager {
                        return Err(Diag::new(e.pos, "`more` must name the enclosing client DataSource and leave its cursor argument to the runtime"));
                    }
                }
                if w.name == "Button" {
                    for attr in &e.attrs {
                        if matches!(attr.name.as_str(), "refresh" | "invalidate")
                            && let Some(name) = static_value(&attr.value)
                        {
                            checks.targets.push((name, e.pos));
                        }
                    }
                }
                if w.name == "WebView" {
                    checks.views.check(e, inside)?;
                }
                inside.push(w.name);
                let walked = walk(&e.children, state, known, inside, checks, pager, rows);
                inside.pop();
                walked?;
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    walk(body, state, known, inside, checks, pager, rows)?;
                }
                if let Some(body) = els {
                    walk(body, state, known, inside, checks, pager, rows)?;
                }
            }
            Node::Each { expr, item, index, key, body, .. } => {
                let n = known.len();
                known.push(item.clone());
                if let Some(i) = index {
                    known.push(i.clone());
                }
                rows.push(keyed_row(expr, item, key, state));
                checks.views.loop_depth += 1;
                walk(body, state, known, inside, checks, pager, rows)?;
                checks.views.loop_depth -= 1;
                rows.pop();
                known.truncate(n);
            }
            Node::Source { bind, body, source, args, load, views: options, pos, .. } => {
                let target = options.alias.as_deref().unwrap_or(source);
                checks.sources.insert(target.to_owned());
                if let Some(status) = &options.status && !state.iter().any(|(name, _)| name == status) {
                    return Err(Diag::new(*pos, "status must name a writable $state variable"));
                }
                let pager = (matches!(load, crate::parse::Load::Client) && !args.iter().any(|(name, _)| name == "cursor"))
                    .then_some(target);
                let n = known.len();
                known.push(bind.clone());
                checks.views.sources.push((bind.clone(), *load));
                walk(body, state, known, inside, checks, pager, rows)?;
                checks.views.sources.pop();
                known.truncate(n);
            }
        }
    }
    Ok(())
}

/// Lower a block to the same portable assignments as a single handler.
/// Each right hand side still goes through the expression parser.
fn handler_steps(js: &str, pos: usize) -> Result<Vec<String>, Diag> {
    let Some((params, body)) = js.split_once("=>") else { return Ok(vec![js.into()]) };
    let Some(body) = body.trim().strip_prefix('{').and_then(|b| b.strip_suffix('}')) else {
        return Ok(vec![js.into()]);
    };
    let mut quote = None;
    let mut escaped = false;
    let mut start = 0;
    let mut steps = Vec::new();
    for (i, ch) in body.char_indices().chain([(body.len(), ';')]) {
        if escaped { escaped = false; continue; }
        if let Some(q) = quote {
            if ch == '\\' { escaped = true; }
            else if ch == q { quote = None; }
        } else if matches!(ch, '\'' | '"') { quote = Some(ch); }
        else if ch == ';' {
            let part = body[start..i].trim();
            if !part.is_empty() { steps.push(format!("{params}=> {part}")); }
            start = i + 1;
        }
    }
    if quote.is_some() || steps.is_empty() { return Err(handler_diag(pos)); }
    Ok(steps)
}

fn check_assign(js: &str, pos: usize, state: &[(String, Expr)], known: &[String], rows: &[KeyedRow]) -> Result<Assign, Diag> {
    let mut assign = parse_handler(js, pos)?;
    if let Some(field) = assign.field.clone() {
        let Some(row) = rows.iter().rev().find(|row| row.item == assign.name) else {
            return Err(Diag::new(pos, format!("`{}.{}` can only be written on a keyed `$state` row", assign.name, field)).help("bind a non-key field inside `{#each rows as row (row.id)}`"));
        };
        let Some(list) = row.list.clone() else {
            return Err(Diag::new(pos, "write a field of a keyed `$state` list").help("copy source records into `$state` before editing them"));
        };
        let Some(key) = row.key.clone() else {
            return Err(Diag::new(pos, "a field write needs a stable row key").help("write `{#each rows as row (row.id)}`"));
        };
        if field == key {
            return Err(Diag::new(pos, format!("`{field}` is the row key, so it cannot be edited")).help("keep the key stable and bind a different field"));
        }
        assign.key_value = Some(Expr::Path { root: row.item.clone(), segs: vec![key.clone()], pos });
        assign.key = Some(key);
        assign.name = list;
    } else if !state.iter().any(|(n, _)| n == &assign.name) {
        return Err(Diag::new(pos, format!("`{}` is not `$state`", assign.name)).help("a native handler can only assign a `$state` variable declared in this view"));
    }
    if let Some(param) = &assign.param
        && state.iter().any(|(n, _)| n == param)
    {
        return Err(Diag::new(pos, format!("`({param})` has the same name as `$state` `{param}`")).help("give the handler's value another name, such as `(text) => name = text`"));
    }
    if let Some(expr) = &assign.expr {
        for root in expr.roots() {
            if assign.param.as_deref() != Some(root.as_str()) && !known.iter().any(|n| n == &root) {
                return Err(Diag::new(pos, format!("`{root}` is not defined here")).help("a native handler's expression can read `$state`, the route's `[param]`, a `<DataSource let:…>` binding, or the value the event passes: `(text) => name = text`"));
            }
        }
    }
    Ok(assign)
}

fn expr_pos(e: &Expr) -> usize {
    match e {
        Expr::Path { pos, .. } => *pos,
        Expr::Math(_, inner) | Expr::Not(inner) | Expr::Optional(inner) | Expr::Cond(inner, _, _) => expr_pos(inner),
        Expr::Bin(_, a, _) => expr_pos(a),
        _ => 0,
    }
}

/// A value in a native style rule.
#[derive(Debug, Clone, PartialEq)]
pub enum StyleValue {
    /// A length in points (iOS) or density-independent pixels (Android), or a `grow` share.
    Num(f64),
    /// `padding`: top, right, bottom, left.
    Edges([f64; 4]),
    /// One of a property's named values.
    Word(&'static str),
}

/// `Text.title { role: title; }`.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleRule {
    pub min_width: u16,
    pub widget: &'static str,
    pub class: Option<String>,
    /// In written order. A property written twice keeps its last value.
    pub decls: Vec<(&'static str, StyleValue)>,
}

/// Properties whose value is one of a fixed set of words.
const STYLE_WORDS: &[(&str, &[&str])] = &[
    ("align", &["start", "center", "end", "stretch"]),
    ("justify", &["start", "center", "end", "between"]),
    ("role", &["title", "heading", "body", "caption"]),
    ("color", &["primary", "secondary", "accent", "danger", "success", "inverse"]),
    ("background", &["none", "surface", "raised", "accent", "danger", "success"]),
    ("background-end", &["none", "surface", "raised", "accent", "danger", "success"]),
    ("gradient", &["top", "bottom", "leading", "trailing", "topLeading", "topTrailing", "bottomLeading", "bottomTrailing"]),
    ("weight", &["regular", "medium", "bold"]),
    ("decoration", &["none", "strikethrough", "underline"]),
];

/// Properties whose value is one number.
const STYLE_SIZES: &[&str] = &["gap", "grow", "radius", "width", "max-width", "height", "opacity"];

const STYLE_HELP: &str = "native styles take `padding`, `gap`, `align`, `justify`, `grow`, `width`, `max-width`, `height`, `opacity`, `role`, `color`, `background`, `background-end`, `gradient`, `weight`, `decoration` and `radius`";

/// Native `<style>`: one widget, or a widget plus a class. Not CSS.
pub fn check_style(css: &str, base: usize) -> Result<(), Diag> {
    parse_style(css, base).map(|_| ())
}

/// Parses a native `<style>` body. `base` is its byte offset in the file.
pub fn parse_style(css: &str, base: usize) -> Result<Vec<StyleRule>, Diag> {
    parse_style_at(css, base, NativeBreakpoints::default())
}

fn parse_style_at(css: &str, base: usize, breakpoints: NativeBreakpoints) -> Result<Vec<StyleRule>, Diag> {
    let css = blank_comments(css).map_err(|at| Diag::new(base + at, "unclosed comment in a native style").help("native styles have no selectors to comment out; delete the `/*`"))?;
    let mut rules = Vec::new();
    let mut min_width = 0;
    let mut rest = css.as_str();
    let mut at = 0usize;
    while !rest.is_empty() {
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        rest = trimmed;
        if rest.is_empty() {
            break;
        }
        if min_width != 0 && rest.starts_with('}') {
            min_width = 0;
            rest = &rest[1..];
            at += 1;
            continue;
        }
        let Some(brace) = rest.find('{') else {
            return Err(style_diag(base + at));
        };
        let selector = rest[..brace].trim();
        if min_width == 0 && matches!(selector, "@medium" | "@expanded") {
            min_width = if selector == "@medium" { breakpoints.medium } else { breakpoints.expanded };
            rest = &rest[brace + 1..];
            at += brace + 1;
            continue;
        }
        let Some((widget, class)) = widget_selector(selector) else {
            return Err(style_diag(base + at));
        };
        let body_at = at + brace + 1;
        rest = &rest[brace + 1..];
        let Some(end) = rest.find('}') else {
            return Err(Diag::new(base + body_at, "unclosed `{` in a native style"));
        };
        let decls = parse_decls(&rest[..end], base + body_at)?;
        rules.push(StyleRule { min_width, widget, class, decls });
        rest = &rest[end + 1..];
        at = body_at + end + 1;
    }
    if min_width != 0 {
        return Err(Diag::new(base + at, "unclosed native width block"));
    }
    Ok(rules)
}

fn style_diag(pos: usize) -> Diag {
    Diag::new(pos, "a native style selector is a widget, or a widget and a class").help("write `Screen { padding: 16; }` or `Text.title { role: title; }`. Combinators, pseudo-classes and `@media` are web CSS")
}

fn widget_selector(selector: &str) -> Option<(&'static str, Option<String>)> {
    let (widget, class) = match selector.split_once('.') {
        Some((w, c)) => (w, Some(c)),
        None => (selector, None),
    };
    let widget = spec(widget)?.name;
    match class {
        None => Some((widget, None)),
        Some(c) if is_ident(c) && !c.contains('$') => Some((widget, Some(c.to_owned()))),
        Some(_) => None,
    }
}

fn parse_decls(body: &str, base: usize) -> Result<Vec<(&'static str, StyleValue)>, Diag> {
    let syntax = |at: usize| Diag::new(at, "a native style declaration is `name: value;`").help("write `padding: 16;`");
    let mut out: Vec<(&'static str, StyleValue)> = Vec::new();
    let pieces: Vec<&str> = body.split(';').collect();
    let mut start = 0usize;
    for (i, piece) in pieces.iter().enumerate() {
        let at = base + start + (piece.len() - piece.trim_start().len());
        start += piece.len() + 1;
        let decl = piece.trim();
        if decl.is_empty() {
            continue;
        }
        if i + 1 == pieces.len() {
            return Err(Diag::new(at, "a native style declaration ends with `;`").help("write `padding: 16;`"));
        }
        let Some((name, value)) = decl.split_once(':') else {
            return Err(syntax(at));
        };
        let name = name.trim();
        let value = value.trim();
        let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !named || value.is_empty() || value.contains('{') || value.contains('}') {
            return Err(syntax(at));
        }
        let (prop, parsed) = style_value(name, value, at)?;
        out.retain(|(n, _)| *n != prop);
        out.push((prop, parsed));
    }
    Ok(out)
}

fn style_number(prop: &str, value: &str, at: usize) -> Result<f64, Diag> {
    let plain = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit() || c == '.') && value.chars().filter(|c| *c == '.').count() <= 1 && value.chars().any(|c| c.is_ascii_digit());
    match value.parse::<f64>() {
        Ok(n) if plain && n.is_finite() => Ok(n),
        _ => Err(Diag::new(at, format!("`{prop}: {value}` is not a number")).help(format!("native sizes are plain numbers: points on iOS, density-independent pixels on Android. Write `{prop}: 16;`, with no `px` or `rem`"))),
    }
}

fn style_value(name: &str, value: &str, at: usize) -> Result<(&'static str, StyleValue), Diag> {
    if name == "padding" {
        let nums = value.split_whitespace().map(|v| style_number(name, v, at)).collect::<Result<Vec<f64>, Diag>>()?;
        let edges = match nums.as_slice() {
            [all] => [*all; 4],
            [block, inline] => [*block, *inline, *block, *inline],
            [top, right, bottom, left] => [*top, *right, *bottom, *left],
            _ => {
                return Err(Diag::new(at, "`padding` takes one, two or four numbers").help("`padding: 16;` is every side, `padding: 8 16;` is top and bottom then left and right, and `padding: 8 16 24 16;` is top, right, bottom, left"));
            }
        };
        return Ok(("padding", StyleValue::Edges(edges)));
    }
    if let Some(prop) = STYLE_SIZES.iter().find(|p| **p == name) {
        let n = style_number(name, value, at)?;
        if *prop == "opacity" && !(0.0..=1.0).contains(&n) {
            return Err(Diag::new(at, "`opacity` is a number from 0 to 1").help("write `opacity: 0.45;`"));
        }
        return Ok((prop, StyleValue::Num(n)));
    }
    let Some((prop, words)) = STYLE_WORDS.iter().find(|(p, _)| *p == name) else {
        return Err(Diag::new(at, format!("`{name}` is not a native style property")).help(STYLE_HELP));
    };
    match words.iter().find(|w| **w == value) {
        Some(word) => Ok((prop, StyleValue::Word(word))),
        None => {
            let what = if matches!(*prop, "color" | "background" | "background-end") { format!("`{prop}` takes a named colour, not `{value}`") } else { format!("`{prop}: {value}` is not a value `{prop}` takes") };
            let why = if matches!(*prop, "color" | "background" | "background-end") { " Each phone gives a name its own light and dark colour" } else { "" };
            Err(Diag::new(at, what).help(format!("`{prop}` is {}.{why}", listed(words).replace(" and ", " or "))))
        }
    }
}

/// Replaces comments with spaces, so byte offsets still point into the file.
fn blank_comments(css: &str) -> Result<String, usize> {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    let mut base = 0usize;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = start + 2;
        let Some(end) = rest[after..].find("*/") else {
            return Err(base + start);
        };
        let next = after + end + 2;
        out.extend(std::iter::repeat_n(' ', next - start));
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
    perk_config::routing::match_path(pattern, &[], path).is_some()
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

/// The schema version of a native document and of `screens.json`. A phone
/// runtime refuses a version it does not know.
pub const DOCUMENT_VERSION: u32 = 2;

/// The widget tree, initial state and style, as one JSON document.
pub fn document(plan: &plan::Plan, handlers: &Handlers, nodes: &[Node], state: &[(String, Expr)], style: Option<&str>, breakpoints: NativeBreakpoints) -> Result<String, Diag> {
    let mut fields = Vec::new();
    for (name, expr) in state {
        fields.push(format!("{}:{}", jstr(name), expr_json(expr)));
    }
    let rules = match style {
        Some(css) => parse_style_at(css, 0, breakpoints)?,
        None => Vec::new(),
    };
    let rules: Vec<String> = rules.iter().map(style_json).collect();
    let tree = nodes_json(breakpoints, handlers, nodes, true)?;
    let version = if plan.requires_v2 { DOCUMENT_VERSION } else { 1 };
    let thresholds = if breakpoints == NativeBreakpoints::default() {
        String::new()
    } else {
        format!("\"breakpoints\":{{\"medium\":{},\"expanded\":{}}},", breakpoints.medium, breakpoints.expanded)
    };
    let storage = if handlers.storage.is_empty() { String::new() }
        else { format!("\"storage\":{},", serde_json::json!(handlers.storage)) };
    let functions = if handlers.functions.is_empty() { String::new() }
        else { format!("\"functions\":{},", serde_json::json!(handlers.functions)) };
    Ok(format!("{{\"v\":{version},{functions}{storage}{thresholds}\"state\":{{{}}},\"style\":[{}],\"tree\":{tree}}}", fields.join(","), rules.join(",")))
}

fn style_json(rule: &StyleRule) -> String {
    let class = rule.class.as_deref().map_or_else(|| "null".to_owned(), jstr);
    let decls: Vec<String> = rule
        .decls
        .iter()
        .map(|(name, value)| {
            let value = match value {
                StyleValue::Num(n) => format!("{n}"),
                StyleValue::Edges(e) => format!("[{},{},{},{}]", e[0], e[1], e[2], e[3]),
                StyleValue::Word(w) => jstr(w),
            };
            format!("{}:{value}", jstr(name))
        })
        .collect();
    let condition = if rule.min_width == 0 { String::new() } else { format!("\"minWidth\":{},", rule.min_width) };
    format!("{{{condition}\"widget\":{},\"class\":{class},\"decls\":{{{}}}}}", jstr(rule.widget), decls.join(","))
}

/// The whitespace a template collapses: what an author types to lay a file
/// out. A no-break space is not in this set, so `&nbsp;` survives.
fn is_layout_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')
}

/// Runs of layout whitespace become one space, as in HTML.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if is_layout_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// Character references an author may write in template text. A phone shows
/// text, not HTML, so the compiler resolves them.
fn decode_entities(text: &str) -> String {
    const NAMED: &[(&str, char)] = &[
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", '\u{a0}'),
        ("copy", '©'),
        ("hellip", '…'),
        ("mdash", '—'),
        ("ndash", '–'),
        ("minus", '−'),
        ("times", '×'),
        ("middot", '·'),
        ("larr", '←'),
        ("rarr", '→'),
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        let decoded = tail.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &tail[..end];
            let c = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = name.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                NAMED.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
            };
            c.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `edges` is true for a widget's own children, where space at either end
/// is only file layout. The body of an `{#if}` or `{#each}` keeps its ends:
/// they may separate words once the body is placed among its neighbours.
fn nodes_json(breakpoints: NativeBreakpoints, handlers: &Handlers, nodes: &[Node], edges: bool) -> Result<String, Diag> {
    let mut parts = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if let Node::Text(t) = n {
            let text = collapse(&decode_entities(t));
            if text.chars().all(is_layout_space) {
                // Space between two pieces of text separates words. Space
                // beside a widget never shows, so it is left out.
                let widget = |n: Option<&Node>| matches!(n, Some(Node::Element(_)));
                let first = i == 0;
                let last = i + 1 == nodes.len();
                if text.is_empty() || (edges && (first || last)) || (!first && widget(nodes.get(i - 1))) || widget(nodes.get(i + 1)) {
                    continue;
                }
            }
            parts.push(format!("{{\"text\":{}}}", jstr(&text)));
            continue;
        }
        if let Some(part) = node_json(breakpoints, handlers, n)? {
            parts.push(part);
        }
    }
    Ok(format!("[{}]", parts.join(",")))
}

fn handler_json(assign: &Assign, ty: Option<NativeType>) -> String {
    let expr = assign.expr.as_ref().map(expr_json).unwrap_or_else(|| "null".into());
    let param = assign.param.as_deref().map(|p| format!(",\"param\":{}", jstr(p))).unwrap_or_default();
    let ty = ty.map(|t| format!(",\"inputType\":{}", t.schema())).unwrap_or_default();
    let row = match (&assign.field, &assign.key, &assign.key_value) {
        (Some(field), Some(key), Some(key_value)) => format!(",\"field\":{},\"key\":{},\"keyValue\":{}", jstr(field), jstr(key), expr_json(key_value)),
        _ => String::new(),
    };
    format!("{{\"set\":{},\"op\":{},\"expr\":{expr}{param}{ty}{row}}}", jstr(&assign.name), jstr(assign.op))
}

fn node_json(breakpoints: NativeBreakpoints, handlers: &Handlers, n: &Node) -> Result<Option<String>, Diag> {
    Ok(match n {
        Node::Text(_) | Node::Html(_) => None,
        Node::Expr { expr, raw: false, .. } => Some(format!("{{\"expr\":{}}}", expr_json(expr))),
        Node::Expr { raw: true, expr, .. } => {
            return Err(Diag::new(expr_pos(expr), "`{@html}` is web-only"));
        }
        Node::Slot { .. } | Node::Use { .. } => None,
        Node::Element(e) => {
            if e.tag.starts_with('\0') {
                let locals = plan::locals(e);
                let children = nodes_json(breakpoints, handlers, &e.children, true)?;
                return Ok(Some(format!("{{\"scope\":{},\"children\":{children}}}", serde_json::json!(locals))));
            }
            let mut attrs = Vec::new();
            let contract = extension::contract(e)?;
            let mut types = String::new();
            if let Some(c) = &contract {
                let shapes: serde_json::Map<_,_> = c.props.iter()
                    .filter(|(_, t)| matches!(t, NativeType::List(_) | NativeType::Record(_)))
                    .map(|(key, t)| (format!("value-{key}"), t.schema())).collect();
                if !shapes.is_empty() { types = format!(r#","propTypes":{}"#, serde_json::Value::Object(shapes)); }
            }
            let mut on = Vec::new();
            let mut fields = String::new();
            for a in &e.attrs {
                match &a.value {
                    AttrValue::Handler { .. } => {
                        let key = (e.id, a.name.clone());
                        let event = a.name.strip_prefix("on").unwrap_or(&a.name);
                        let ty = contract.as_ref().and_then(|c| c.events.get(event)).cloned()
                            .or_else(|| match (e.tag.as_str(), event) {
                                ("Download" | "FilePicker", "progress") | ("Audio", "timeupdate" | "durationchange" | "seeked" | "progress") | ("Image", "input") | ("Slider", "commit") => Some(NativeType::Number),
                                ("TextField", "focus") | ("Screen", "foreground") | ("Scroll", "end") => Some(NativeType::Boolean),
                                ("List" | "Scroll", "visible") => Some(NativeType::String),
                                (_, "input") => controls::input_type(&e.tag),
                                _ => None,
                            });
                        if let Some(call) = handlers.calls.get(&key) {
                            let mut call = call.clone();
                            if call.get("param").is_some()
                                && let Some(ty) = &ty
                            {
                                call["inputType"] = ty.schema();
                            }
                            on.push(format!("{}:{call}", jstr(event)));
                            continue;
                        }
                        let steps = &handlers.assignments[&key];
                        let mut handlers = Vec::new();
                        for step in steps {
                            handlers.push(handler_json(step, ty.clone()));
                        }
                        let handler = if handlers.len() == 1 { handlers.pop().unwrap() }
                            else { format!("{{\"steps\":[{}]}}", handlers.join(",")) };
                        on.push(format!("{}:{handler}", jstr(event)));
                    }
                    AttrValue::Object { entries } => {
                        let entries: Vec<String> = entries.iter().map(|(name, expr)| format!("{{\"name\":{},\"value\":{}}}", jstr(name), expr_json(expr))).collect();
                        fields = format!(",\"fields\":[{}]", entries.join(","));
                    }
                    _ => {
                        if let Some(v) = attr_json(&a.value) {
                            attrs.push(format!("{}:{v}", jstr(&a.name)));
                        }
                    }
                }
            }
            let children = nodes_json(breakpoints, handlers, &e.children, true)?;
            let local = if let crate::parse::ScopeMark::Scoped(css) = &e.scope {
                let rules = parse_style_at(css, 0, breakpoints)?;
                let local = rules.iter().filter(|r| r.widget == e.tag).map(style_json).collect::<Vec<_>>();
                format!("\"localStyle\":[{}],", local.join(","))
            } else { String::new() };
            Some(format!("{{{local}\"widget\":{},\"attrs\":{{{}}},\"on\":{{{}}}{fields}{types},\"children\":{children}}}", jstr(&e.tag), attrs.join(","), on.join(",")))
        }
        Node::If { branches, els, .. } => {
            let mut arms = Vec::new();
            for (cond, body) in branches {
                arms.push(format!("{{\"when\":{},\"then\":{}}}", expr_json(cond), nodes_json(breakpoints, handlers, body, false)?));
            }
            let else_json = match els {
                Some(body) => format!(",\"else\":{}", nodes_json(breakpoints, handlers, body, false)?),
                None => String::new(),
            };
            Some(format!("{{\"if\":[{}]{else_json}}}", arms.join(",")))
        }
        Node::Each { expr, item, index, key, body, .. } => {
            let index = index.as_ref().map(|i| jstr(i)).unwrap_or_else(|| "null".into());
            let key = key.as_ref().map(expr_json).unwrap_or_else(|| "null".into());
            Some(format!("{{\"each\":{},\"item\":{},\"index\":{index},\"key\":{key},\"body\":{}}}", expr_json(expr), jstr(item), nodes_json(breakpoints, handlers, body, false)?))
        }
        Node::Source { source, load, bind, args, body, views, pos, .. } => {
            if !views.depends.is_empty() || views.pending.is_some() || views.failure.is_some() {
                return Err(Diag::new(*pos, "dependency keys and source feedback templates require a web view"));
            }
            let load = match load {
                crate::parse::Load::Server => "server",
                crate::parse::Load::Client => "client",
            };
            let mut arg_fields = Vec::new();
            for (name, expr) in args {
                arg_fields.push(format!("{{\"name\":{},\"value\":{}}}", jstr(name), expr_json(expr)));
            }
            let mut options = String::new();
            if let Some(target) = &views.instance { options.push_str(&format!(",\"instance\":{}", jstr(target))); }
            if let Some(e) = &views.interval { options.push_str(&format!(",\"poll\":{}", expr_json(e))); }
            if views.hide_stale { options.push_str(",\"hideStale\":true"); }
            if let Some(ms) = views.debounce {
                if load != "client" { return Err(Diag::new(*pos,"debounce needs client loading")); }
                options.push_str(&format!(",\"debounce\":{ms}"));
            }
            if let Some(poll) = views.poll { options.push_str(&format!(",\"poll\":{poll}")); }
            if let Some(status) = &views.status { options.push_str(&format!(",\"status\":{}", jstr(status))); }
            Some(format!(
                "{{\"source\":{}{options},\"load\":{},\"bind\":{},\"args\":[{}],\"children\":{}}}",
                jstr(source),
                jstr(load),
                jstr(bind),
                arg_fields.join(","),
                nodes_json(breakpoints, handlers, body, false)?
            ))
        }
    })
}

fn attr_json(v: &AttrValue) -> Option<String> {
    match v {
        AttrValue::Bare => Some("true".into()),
        AttrValue::Static(s) => Some(format!("{{\"lit\":{}}}", jstr(&decode_entities(s)))),
        AttrValue::Parts(parts) => {
            if let [Part::Expr(e)] = parts.as_slice() {
                Some(expr_json(e))
            } else {
                let mut bits = Vec::new();
                for p in parts {
                    match p {
                        Part::Text(t) => bits.push(format!("{{\"text\":{}}}", jstr(&decode_entities(t)))),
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
        Expr::Math(op, inner) => format!("{{\"op\":{},\"left\":{}}}", jstr(op.name()), expr_json(inner)),
        Expr::Not(inner) => format!("{{\"not\":{}}}", expr_json(inner)),
        Expr::Optional(inner) => match inner.as_ref() {
            Expr::Path { root, segs, .. } => path_json(root, segs, true),
            _ => expr_json(inner),
        },
        Expr::Cond(test, yes, no) => format!("{{\"test\":{},\"yes\":{},\"no\":{}}}", expr_json(test), expr_json(yes), expr_json(no)),
        Expr::Bin(op, a, b) => {
            let op = match op {
                Op::Min => "min",
                Op::Max => "max",
                Op::Includes => "includes",
                Op::Add => "+",
                Op::Sub => "-",
                Op::Mul => "*",
                Op::Div => "/",
                Op::Rem => "%",
                Op::Coalesce => "??",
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
        Expr::Path { root, segs, .. } => path_json(root, segs, false),
    }
}

fn path_json(root: &str, segs: &[String], optional: bool) -> String {
    let mut parts = vec![jstr(root)];
    parts.extend(segs.iter().map(|s| jstr(s)));
    let flag = if optional { ",\"optional\":true" } else { "" };
    format!("{{\"path\":[{}]{flag}}}", parts.join(","))
}

pub(crate) fn jstr(s: &str) -> String {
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
    fn keyed_row_fields_can_be_bound() {
        let src = r#"<script>let rows = $state([{ id: "a", placement: "2" }])</script>
<Screen>{#each rows as row (row.id)}<TextField label="Place" bind:value={row.placement} />{/each}</Screen>"#;
        crate::tests::compile_tree("keyed-bind", &[("index.native.perk", src)]).unwrap();
        let bad = r#"<script>let rows = $state([{ id: "a", placement: "2" }])</script>
<Screen>{#each rows as row (row.id)}<TextField label="Place" bind:value={row.id} />{/each}</Screen>"#;
        let err = crate::tests::compile_tree("keyed-key", &[("index.native.perk", bad)]).unwrap_err();
        assert!(err.contains("row key"), "{err}");
    }

    #[test]
    fn text_field_bindings_require_one_writable_target() {
        for (attrs, message) in [
            ("bind:value={draft.name}", "keyed `$state` row"),
            ("bind:value={other}", "not `$state`"),
            ("bind:value={draft} value={draft}", "already sets"),
            ("bind:value={draft} oninput={(s) => draft = s}", "already sets"),
            ("bind:checked={draft}", "bind:checked"),
            ("class:active={draft}", "class:active"),
        ] {
            let src = format!("<script>let draft = $state('')</script><Screen><TextField {attrs} /></Screen>");
            let err = crate::tests::compile_tree("field-bind", &[("index.native.perk", &src)]).unwrap_err();
            assert!(err.contains(message), "{err}");
        }
    }

    #[test]
    fn handler_assignments_parse_and_free_javascript_does_not() {
        let ok = parse_handler("() => sort = \"title\"", 0).unwrap();
        assert_eq!(ok.name, "sort");
        assert_eq!(ok.op, "=");
        assert!(parse_handler("() => count += 1", 0).is_ok());
        assert!(parse_handler("count++", 0).is_ok());
        let typed = parse_handler("(text) => draft = text", 0).unwrap();
        assert_eq!((typed.name.as_str(), typed.param.as_deref()), ("draft", Some("text")));
        let row = parse_handler("(text) => row.placement = text", 0).unwrap();
        assert_eq!((row.name.as_str(), row.field.as_deref(), row.param.as_deref()), ("row", Some("placement"), Some("text")));
        assert_eq!(ok.param, None);
        assert!(parse_handler("(a, b) => draft = a", 0).is_err());
        assert!(parse_handler("text => draft = text", 0).is_err());
        let err = parse_handler("() => { sort = \"title\"; }", 0).unwrap_err();
        assert!(err.msg.contains("assign `$state`"), "{}", err.msg);
        assert!(parse_handler("() => formatDate(sort)", 0).is_err());
    }

    #[test]
    fn style_accepts_a_widget_and_rejects_css() {
        check_style("Screen { padding: 16; }\nText.title { role: title; }\n", 0).unwrap();
        let rules = parse_style("/* note */ Row { gap: 8; padding: 4 8; }\nText.done { decoration: strikethrough; }\n", 0).unwrap();
        assert_eq!(rules[0], StyleRule { min_width: 0, widget: "Row", class: None, decls: vec![("gap", StyleValue::Num(8.0)), ("padding", StyleValue::Edges([4.0, 8.0, 4.0, 8.0]))] });
        assert_eq!(rules[1], StyleRule { min_width: 0, widget: "Text", class: Some("done".into()), decls: vec![("decoration", StyleValue::Word("strikethrough"))] });
        // A comment does not move the position a later diagnostic reports.
        assert_eq!(parse_style("/* note */ Row { gap: x; }", 0).unwrap_err().pos, 17);
        let err = check_style("h1 { color: red; }\n", 0).unwrap_err();
        assert!(err.msg.contains("widget"), "{}", err.msg);
        assert!(check_style("@medium { Screen { gap: 12; }", 0).is_err());
        assert!(check_style("@expanded { @medium { Text { gap: 8; } } }", 0).is_err());
        assert!(check_style("Text Row { gap: 8; }\n", 0).is_err());
        assert!(check_style("Text { padding: 16 }\n", 0).is_err());
    }

    #[test]
    fn text_collapses_layout_space_and_resolves_references() {
        assert_eq!(collapse("\n  That's \t one.\n"), " That's one. ");
        assert_eq!(decode_entities("a &amp; b &lt;3 &#8722; &#x2212; &nbsp; &unknown; & done"), "a & b <3 − − \u{a0} &unknown; & done");
        // A no-break space is not layout, so it survives.
        assert_eq!(collapse("a\u{a0}\u{a0}b"), "a\u{a0}\u{a0}b");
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

#[cfg(test)]
mod pagination_tests {
    #[test]
    fn continuation_requires_an_enclosing_client_source_with_a_free_cursor() {
        for body in [
            r#"<Button more="results">More</Button>"#,
            r#"<DataSource source={results} load="client" args={{cursor:""}} let:data><Button more="results">More</Button></DataSource>"#,
            r#"<DataSource source={results} load="server" let:data><Button more="results">More</Button></DataSource>"#,
            r#"<DataSource source={results} load="client" let:data><Button more="other">More</Button></DataSource>"#,
        ] {
            let page = format!(r#"<script>import {{ results }} from "$sources";</script><Screen>{body}</Screen>"#);
            let error = crate::tests::compile_tree("pager", &[("index.native.perk", &page)]).unwrap_err();
            assert!(error.contains("enclosing client DataSource"), "{error}");
        }
    }
}
