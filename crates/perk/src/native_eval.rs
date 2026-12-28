//! The reference evaluator for native screens.
//!
//! A `.native.perk` file compiles to a JSON document. A phone runtime turns
//! that document, the screen's `$state` and the data its sources loaded into
//! a tree of widgets, and runs a handler when one is pressed or typed in.
//! The CLI and the reference vectors share this evaluator and the server's
//! value rules. The Swift and Kotlin clients test their own implementations
//! against the output of the perk-native-spec vector suite.
//!
//! Nothing here draws a pixel or opens a socket.
//!
//! # The rules
//!
//! **Names.** A path's first name is looked up in the bindings around it,
//! innermost first: an `{#each}` item and index, a `<DataSource let:…>`
//! binding, and the value an event passes to its handler. Then the route's
//! parameters, then `$state`. A name found nowhere is `undefined`.
//!
//! **Fields.** `.length` is a list's item count, an object's field count, a
//! string's length in UTF-16 code units, and `0` for anything else. Any other
//! field is read from an object and is `undefined` when it is missing.
//!
//! **Text.** Text and `{expr}` pieces that sit next to each other join into
//! one run. In a run, layout whitespace (space, tab, line feed, carriage
//! return, form feed) collapses to one space and is trimmed from both ends,
//! as a browser lays out text. A no-break space is kept. An empty run is
//! dropped. `null` and `undefined` are empty text.
//!
//! **Attributes.** `null`, `undefined` and `false` leave the attribute out.
//! `true` is `true`. Anything else is its text.
//!
//! **Style.** Rules that name only the widget apply first, in written order,
//! then rules that also name the widget's class. A later value replaces an
//! earlier one.
//!
//! **Identity.** A widget's `id` is its position in the document: the index
//! of each node on the way down, joined by `.`. An `{#if}` adds `:n` for the
//! branch taken, and an `{#each}` adds `[key]` for the item, using the item's
//! index when the loop has no key.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::js;
use serde_json::{Map, Value, json};

/// A template value, with JavaScript's rules for truthiness and text.
pub type Val = js::Val<'static>;

/// The document schema this evaluator reads.
pub const VERSION: u64 = 2;

fn text(s: &str) -> Val {
    Val::Str(Cow::Owned(s.to_owned()))
}

fn event_value(handler: &Value, value: &str) -> Val {
    match handler["inputType"].as_str() {
        Some("boolean") => value.parse().map(Val::Bool).unwrap_or(Val::Undefined),
        Some("number") => value
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Val::Num)
            .unwrap_or(Val::Undefined),
        _ => text(value),
    }
}

/// A value from plain JSON, as a source's data arrives.
pub fn from_json(v: &Value) -> Val {
    match v {
        Value::Null => Val::Null,
        Value::Bool(b) => Val::Bool(*b),
        Value::Number(n) => Val::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => text(s),
        Value::Array(xs) => Val::List(xs.iter().map(from_json).collect()),
        Value::Object(m) => Val::Obj(m.iter().map(|(k, v)| (Cow::Owned(k.clone()), from_json(v))).collect()),
    }
}

/// A value from a vector file. JSON cannot hold `undefined`, `NaN` or the
/// infinities, so a vector writes those as `{"$undefined":true}` and
/// `{"$num":"NaN"}`, `{"$num":"Infinity"}`, `{"$num":"-Infinity"}`.
pub fn from_tagged(v: &Value) -> Val {
    match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("$undefined") => Val::Undefined,
        Value::Object(m) if m.len() == 1 && m.contains_key("$num") => Val::Num(match m["$num"].as_str() {
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            _ => f64::NAN,
        }),
        Value::Array(xs) => Val::List(xs.iter().map(from_tagged).collect()),
        Value::Object(m) => Val::Obj(m.iter().map(|(k, v)| (Cow::Owned(k.clone()), from_tagged(v))).collect()),
        other => from_json(other),
    }
}

/// The form [`from_tagged`] reads.
pub fn to_tagged(v: &Val) -> Value {
    match v {
        Val::Undefined => json!({ "$undefined": true }),
        Val::Null => Value::Null,
        Val::Bool(b) => Value::Bool(*b),
        Val::Num(n) if n.is_nan() => json!({ "$num": "NaN" }),
        Val::Num(n) if n.is_infinite() => json!({ "$num": if *n > 0.0 { "Infinity" } else { "-Infinity" } }),
        // Whole numbers are written without a fraction, so a vector reads `3`, not `3.0`.
        Val::Num(n) if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 => Value::from(*n as i64),
        Val::Num(n) => Value::from(*n),
        Val::Str(s) => Value::String(s.to_string()),
        Val::List(xs) => Value::Array(xs.iter().map(to_tagged).collect()),
        Val::Obj(fs) => Value::Object(fs.iter().map(|(k, v)| (k.to_string(), to_tagged(v))).collect()),
    }
}

/// The names an expression can read.
pub struct Scope<'a> {
    pub state: &'a BTreeMap<String, Val>,
    pub params: &'a BTreeMap<String, String>,
    /// `{#each}` items, `let:` bindings and a handler's value, outermost first.
    pub bindings: Vec<(String, Val)>,
}

fn slot(bindings: &[(String, Val)], name: &str) -> String {
    bindings
        .iter()
        .rev()
        .find(|(n, _)| n.strip_prefix('@') == Some(name))
        .map(|(_, v)| v.to_text().into_owned())
        .unwrap_or_else(|| name.to_owned())
}

fn instance(bindings: &[(String, Val)], name: &str) -> String {
    let Some((id, depth)) = name.split_once('#') else {
        return name.into();
    };
    let mut key = id.to_owned();
    for (_, value) in bindings.iter().filter(|(n, _)| n == "#").take(depth.parse().unwrap_or(0)) {
        key.push_str(&format!("[{}]", value.to_text()));
    }
    key
}

impl Scope<'_> {
    fn lookup(&self, name: &str) -> Val {
        if let Some((_, v)) = self.bindings.iter().rev().find(|(n, _)| n == name) {
            return v.clone();
        }
        if let Some(p) = self.params.get(name) {
            return text(p);
        }
        self.state
            .get(&slot(&self.bindings, name))
            .or_else(|| self.state.get(name))
            .cloned()
            .unwrap_or(Val::Undefined)
    }
}

/// Evaluates one expression from a document.
pub fn eval(expr: &Value, scope: &Scope) -> Val {
    let Some(e) = expr.as_object() else {
        return Val::Undefined;
    };
    if let Some(s) = e.get("lit").and_then(Value::as_str) {
        return text(s);
    }
    if let Some(n) = e.get("num").and_then(Value::as_f64) {
        return Val::Num(n);
    }
    if let Some(b) = e.get("bool").and_then(Value::as_bool) {
        return Val::Bool(b);
    }
    if e.contains_key("null") {
        return Val::Null;
    }
    if let Some(items) = e.get("list").and_then(Value::as_array) {
        return Val::List(items.iter().map(|x| eval(x, scope)).collect());
    }
    if let Some(fields) = e.get("obj").and_then(Value::as_array) {
        return Val::Obj(
            fields
                .iter()
                .map(|f| {
                    (
                        Cow::Owned(f["key"].as_str().unwrap_or_default().to_owned()),
                        eval(&f["value"], scope),
                    )
                })
                .collect(),
        );
    }
    if let Some(inner) = e.get("not") {
        return Val::Bool(!eval(inner, scope).truthy());
    }
    if let Some(test) = e.get("test") {
        return eval(if eval(test, scope).truthy() { &e["yes"] } else { &e["no"] }, scope);
    }
    if let Some(op) = e.get("op").and_then(Value::as_str) {
        let a = eval(&e["left"], scope);
        let rhs = || eval(&e["right"], scope);
        match op {
            "??" => return if matches!(a, Val::Undefined | Val::Null) { rhs() } else { a },
            "&&" => return if a.truthy() { rhs() } else { a },
            "||" => return if a.truthy() { a } else { rhs() },
            "abs" => return Val::Num(a.to_number().abs()),
            "ceil" => return Val::Num(a.to_number().ceil()),
            "floor" => return Val::Num(a.to_number().floor()),
            "trunc" => return Val::Num(a.to_number().trunc()),
            "round" => return Val::Num(js::round(a.to_number())),
            "min" | "max" => return js::extreme(&a, &rhs(), op == "max"),
            "includes" => return js::includes(&a, &rhs()),
            "+" => return js::add(&a, &rhs()),
            "-" => return Val::Num(a.to_number() - rhs().to_number()),
            "*" => return Val::Num(a.to_number() * rhs().to_number()),
            "/" => return Val::Num(a.to_number() / rhs().to_number()),
            "%" => return Val::Num(a.to_number() % rhs().to_number()),
            _ => {}
        }
        let b = rhs();
        return Val::Bool(match op {
            "===" => js::strict_eq(&a, &b),
            "!==" => !js::strict_eq(&a, &b),
            "<" => js::lt(&a, &b),
            "<=" => js::le(&a, &b),
            ">" => js::gt(&a, &b),
            ">=" => js::ge(&a, &b),
            _ => false,
        });
    }
    if let Some(path) = e.get("path").and_then(Value::as_array) {
        let mut names = path.iter().filter_map(Value::as_str);
        let Some(root) = names.next() else {
            return Val::Undefined;
        };
        let mut v = scope.lookup(root);
        for seg in names {
            v = if e.contains_key("optional") {
                v.optional_get(seg)
            } else if seg == "length" {
                Val::from_len(v.len())
            } else {
                v.get(seg)
            };
        }
        return v;
    }
    Val::Undefined
}

/// JavaScript `String(v)`, which `+=` uses when either side is not a number.
/// It differs from the text a template shows: `null` is `"null"` here.
pub fn js_string(v: &Val) -> String {
    match v {
        Val::Undefined => "undefined".into(),
        Val::Null => "null".into(),
        Val::List(xs) => xs
            .iter()
            .map(|x| {
                if matches!(x, Val::Null | Val::Undefined) {
                    String::new()
                } else {
                    js_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        other => other.to_text().into_owned(),
    }
}

/// What a handler leaves in the `$state` it assigns.
///
/// `handler` is `{"set","op","expr","param"}` from a document. `value` is
/// the text of a `<TextField>` or a NativeView scalar encoded by its generated
/// adapter. Bare presses have no value. Only typed handlers parse the scalar.
pub fn assign(handler: &Value, scope: &Scope, value: Option<&str>) -> Option<(String, Val)> {
    let name = handler.get("set")?.as_str()?.to_owned();
    let current = scope.lookup(&name);
    let name = slot(&scope.bindings, &name);
    let mut bindings = scope.bindings.clone();
    if let (Some(param), Some(value)) = (handler.get("param").and_then(Value::as_str), value) {
        let value = match handler["inputType"].as_str() {
            Some("number") => Val::Num(value.parse::<f64>().ok().filter(|n| n.is_finite())?),
            Some("boolean") => Val::Bool(value.parse().ok()?),
            None if handler.get("inputType").is_some() => {
                let json = serde_json::from_str(value).ok()?;
                if invalid_path(&handler["inputType"], &json, String::new()).is_some() {
                    return None;
                }
                from_json(&json)
            }
            Some("string") | None => text(value),
            _ => return None,
        };
        bindings.push((param.to_owned(), value));
    }
    let inner = Scope {
        state: scope.state,
        params: scope.params,
        bindings,
    };
    let rhs = || eval(&handler["expr"], &inner);
    if let Some(field) = handler.get("field").and_then(Value::as_str) {
        return assign_row(handler, &inner, &name, field, rhs);
    }
    let number = |f: fn(f64, f64) -> f64| Val::Num(f(current.to_number(), rhs().to_number()));
    let next = match handler.get("op")?.as_str()? {
        "=" => rhs(),
        "+=" => js::add(&current, &rhs()),
        "-=" => number(|a, b| a - b),
        "*=" => number(|a, b| a * b),
        "/=" => number(|a, b| a / b),
        "++" => Val::Num(current.to_number() + 1.0),
        "--" => Val::Num(current.to_number() - 1.0),
        _ => return None,
    };
    Some((name, next))
}

/// Writes one non-key field of the keyed `$state` row named by `keyValue`.
fn assign_row(handler: &Value, scope: &Scope, name: &str, field: &str, rhs: impl Fn() -> Val) -> Option<(String, Val)> {
    let key = handler.get("key")?.as_str()?;
    let key_value = eval(&handler["keyValue"], scope);
    let wanted = key_value.to_text();
    if wanted.is_empty() {
        return None;
    }
    let Val::List(mut items) = scope.lookup(name) else {
        return None;
    };
    let mut found = None;
    for (i, item) in items.iter().enumerate() {
        if item.get(key).to_text() == wanted {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    let i = found?;
    let Val::Obj(mut fields) = items[i].clone() else {
        return None;
    };
    let current = items[i].get(field);
    let number = |f: fn(f64, f64) -> f64| Val::Num(f(current.to_number(), rhs().to_number()));
    let next = match handler.get("op")?.as_str()? {
        "=" => rhs(),
        "+=" => js::add(&current, &rhs()),
        "-=" => number(|a, b| a - b),
        "*=" => number(|a, b| a * b),
        "/=" => number(|a, b| a / b),
        _ => return None,
    };
    if let Some((_, slot)) = fields.iter_mut().find(|(k, _)| k.as_ref() == field) {
        *slot = next;
    } else {
        fields.push((std::borrow::Cow::Owned(field.to_owned()), next));
    }
    items[i] = Val::Obj(fields);
    Some((name.to_owned(), Val::List(items)))
}

/// What a `<DataSource>` has to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    Value(Val),
    /// The request failed. The message is shown beside a Retry button.
    Failed(String),
}

/// One source's answer, for the arguments it was asked with. A source whose
/// arguments have since changed has no entry, and shows as loading.
#[derive(Debug, Clone, PartialEq)]
pub struct DataEntry {
    pub source: String,
    /// Each argument's text, or `None` for one that is `null` or `undefined`.
    pub args: Vec<(String, Option<String>)>,
    pub loaded: Loaded,
}

/// A handler attached to a resolved widget, with the names around it.
#[derive(Debug, Clone)]
struct Bound {
    handler: Value,
    bindings: Vec<(String, Val)>,
}

/// A screen as it is drawn now.
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    /// Widgets and text, top down.
    pub tree: Vec<Value>,
    /// Live, nonvisual subscriptions, distinct from the layout tree.
    pub services: Vec<Value>,
    /// Every `<DataSource>` the tree reached, with its arguments.
    pub sources: Vec<Value>,
    handlers: BTreeMap<(String, String), Bound>,
    active: std::collections::BTreeSet<String>,
    suspended: Vec<String>,
}

impl Resolved {
    /// Resolve an input binding to the state slot of its mounted editor.
    pub fn input_slot(&self, id: &str) -> Option<String> {
        let bound = self.handlers.get(&(id.into(), "input".into()))?;
        Some(slot(&bound.bindings, bound.handler["set"].as_str()?))
    }

    /// The form a vector file holds.
    pub fn to_json(&self) -> Value {
        json!({ "tree": self.tree, "sources": self.sources })
    }
}

/// One screen on the navigation stack: a document, its `$state` and the
/// route parameters it was opened with.
#[derive(Debug, Clone)]
pub struct Screen {
    pub document: Value,
    pub state: BTreeMap<String, Val>,
    pub params: BTreeMap<String, String>,
}

/// The whitespace a template collapses. A no-break space is not in the set.
fn is_layout_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')
}

/// Runs of layout whitespace become one space, and the ends are trimmed,
/// as a browser lays out text.
fn collapse(run: &str) -> String {
    let mut out = String::with_capacity(run.len());
    let mut pending = false;
    for c in run.chars() {
        if is_layout_space(c) {
            pending = !out.is_empty();
        } else {
            if pending {
                out.push(' ');
                pending = false;
            }
            out.push(c);
        }
    }
    out
}

enum Piece {
    Text(String),
    Node(Value),
}

struct Resolver<'a> {
    width: u32,
    screen: &'a Screen,
    data: &'a [DataEntry],
    out: Resolved,
}

impl Screen {
    /// A screen as it is when the app arrives at it: every `$state` at its
    /// initial value.
    pub fn open(document: &Value, params: &BTreeMap<String, String>) -> Result<Screen, String> {
        let v = document.get("v").and_then(Value::as_u64);
        if !matches!(v, Some(1 | VERSION)) {
            return Err(format!(
                "this screen is document version {}, and this runtime reads version {VERSION}",
                v.map_or("none".to_owned(), |v| v.to_string())
            ));
        }
        let empty = BTreeMap::new();
        let scope = Scope {
            state: &empty,
            params,
            bindings: Vec::new(),
        };
        let mut state = BTreeMap::new();
        if let Some(initial) = document.get("state").and_then(Value::as_object) {
            for (name, expr) in initial {
                state.insert(name.clone(), eval(expr, &scope));
            }
        }
        Ok(Screen {
            document: document.clone(),
            state,
            params: params.clone(),
        })
    }

    /// The widget tree for the current state and the data loaded so far.
    pub fn resolve(&mut self, data: &[DataEntry]) -> Resolved {
        self.resolve_at(data, 0)
    }

    /// Resolve at the available width in whole points or dp.
    pub fn resolve_at(&mut self, data: &[DataEntry], width: u32) -> Resolved {
        let mut r = Resolver {
            screen: self,
            data,
            width,
            out: Resolved::default(),
        };
        let thresholds = &self.document["breakpoints"];
        let medium = thresholds["medium"].as_u64().unwrap_or(600);
        let expanded = thresholds["expanded"].as_u64().unwrap_or(840);
        let w = u64::from(width);
        let viewport = from_json(&json!({
            "width": width, "compact": w < medium, "medium": (medium..expanded).contains(&w), "expanded": w >= expanded
        }));
        let mut bindings = vec![("viewport".into(), viewport)];
        let tree = r.children(self.document.get("tree"), &mut bindings, "");
        r.out.tree = tree;
        r.out.sources.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let out = r.out;
        self.state.retain(|n, _| {
            n.split_once('@')
                .is_none_or(|(_, path)| out.active.contains(n) || out.suspended.iter().any(|p| path.starts_with(p)))
        });
        out
    }

    /// Runs the handler for `event` on the widget `id` of `resolved`.
    /// Returns false when that widget has no such handler.
    pub fn dispatch(&mut self, resolved: &Resolved, id: &str, event: &str, value: Option<&str>) -> bool {
        self.dispatch_with_results(resolved, id, event, value, &[])
    }

    /// Replay named functions with synthetic, ordered results. Never run host operations.
    pub fn dispatch_with_results(&mut self, resolved: &Resolved, id: &str, event: &str, value: Option<&str>, results: &[Value]) -> bool {
        let Some(bound) = resolved.handlers.get(&(id.to_owned(), event.to_owned())) else {
            return false;
        };
        let mut updated = self.state.clone();
        if let Some(name) = bound.handler["run"].as_str() {
            let f = &self.document["functions"][name];
            let Some(steps) = f["steps"].as_array() else { return false };
            let mut locals: Vec<_> = bound.bindings.iter().filter(|(key, _)| key == "#" || key.starts_with('@')).cloned().collect();
            let mut bindings = bound.bindings.clone();
            if let Some(param) = bound.handler["param"].as_str() {
                let Some(input) = value else { return false };
                bindings.push((param.to_owned(), event_value(&bound.handler, input)));
            }
            for (i, p) in f["params"].as_array().into_iter().flatten().enumerate() {
                let (Some(label),Some(ty)) = (p["name"].as_str(),p["type"].as_str()) else { return false };
                let arg = if bound.handler["eventInput"] == true {
                    let Some(input) = value else { return false };
                    match ty {
                        "boolean" => input.parse().map(Val::Bool).unwrap_or(Val::Undefined),
                        "number" => input.parse::<f64>().ok().filter(|n|n.is_finite()).map(Val::Num).unwrap_or(Val::Undefined),
                        _ => text(input),
                    }
                } else {
                    eval(&bound.handler["args"][i], &Scope {state:&updated, params:&self.params, bindings:bindings.clone()})
                };
                if !matches!((ty,&arg),("boolean",Val::Bool(_))|("string",Val::Str(_))|("number",Val::Num(_))|("object",Val::Obj(_))|("list",Val::List(_))) { return false; }
                locals.push((label.into(),arg));
            }
            let mut replies = results.iter();
            let mut stack = vec![(steps.as_slice(),locals.len())];
            let mut calls: Vec<(usize,usize,Option<&str>)>=vec![];
            while !stack.is_empty() || !calls.is_empty() {
                if calls.last().is_some_and(|(limit,_,_)|*limit==stack.len()) {
                    locals.truncate(calls.pop().unwrap().1);
                    continue
                }
                let Some((body,depth))=stack.pop() else {return false};
                let Some((step,rest)) = body.split_first() else { locals.truncate(depth); continue };
                let scope = Scope {state:&updated, params:&self.params, bindings:locals.clone()};
                stack.push((rest,depth));
                if step.get("return").is_some() {
                    let Some((limit,base,slot))=calls.pop() else { break };
                    stack.truncate(limit);
                    locals.truncate(base);
                    if let Some(key)=slot {locals.push((key.into(),eval(&step["value"],&scope)));}
                    continue
                }
                if let Some(name)=step["call"].as_str(){
                    if calls.len()>=32{return false}
                    let fun=&self.document["functions"][name];
                    calls.push((stack.len(),locals.len(),step["let"].as_str()));
                    for (i,p) in fun["params"].as_array().into_iter().flatten().enumerate(){
                        locals.push((p["name"].as_str().unwrap_or("").into(),eval(&step["args"][i],&scope)));
                    }
                    let Some(body)=fun["steps"].as_array() else{return false};
                    stack.push((body,locals.len()));
                    continue
                }
                if let Some(test) = step.get("if") {
                    let branch = if eval(test,&scope).truthy() {"then"} else {"else"};
                    if let Some(body) = step[branch].as_array() { stack.push((body,locals.len())) }
                    continue;
                }
                let result = if let Some(e)=step.get("trim"){text(eval(e,&scope).to_text().trim())} else if step.get("effect").is_some() {
                    let Some(reply) = replies.next() else { return false };
                    if !reply["status"].is_string() || reply["status"] == "success" &&
                        step.get("resultType").is_some_and(|t|invalid_path(t,&reply["data"],"data".into()).is_some()) {
                        from_json(&json!({"status":"unknown","data":null}))
                    } else { from_json(reply) }
                } else if let Some(expr) = step.get("value") {
                    eval(expr,&scope)
                } else {
                    let Some((key,next)) = assign(step,&scope,None) else { return false };
                    updated.insert(key,next);
                    continue;
                };
                if let Some(key) = step["let"].as_str() { locals.push((key.into(),result)); }
            }
            if replies.next().is_some() { return false; }
            self.state = updated;
            return true;
        }
        let steps = bound.handler["steps"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(&bound.handler));
        for step in steps {
            let scope = Scope {
                state: &updated,
                params: &self.params,
                bindings: bound.bindings.clone(),
            };
            let Some((name, next)) = assign(step, &scope, value) else {
                return false;
            };
            updated.insert(name, next);
        }
        self.state = updated;
        true
    }

    /// The `$state`, in the form a vector file holds.
    pub fn state_json(&self) -> Value {
        Value::Object(self.state.iter().map(|(k, v)| (k.clone(), to_tagged(v))).collect())
    }
}

impl Resolver<'_> {
    fn scope(&self, bindings: &[(String, Val)]) -> Scope<'_> {
        Scope {
            state: &self.screen.state,
            params: &self.screen.params,
            bindings: bindings.to_vec(),
        }
    }

    fn eval(&self, expr: &Value, bindings: &[(String, Val)]) -> Val {
        eval(expr, &self.scope(bindings))
    }

    /// `[[name, text]]` for `args` and `fields`. A value that is `null` or
    /// `undefined` has no text.
    fn pairs(&self, entries: Option<&Value>, bindings: &[(String, Val)]) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        for entry in entries.and_then(Value::as_array).into_iter().flatten() {
            let v = self.eval(&entry["value"], bindings);
            let text = (!matches!(v, Val::Null | Val::Undefined)).then(|| v.to_text().into_owned());
            out.push((entry["name"].as_str().unwrap_or_default().to_owned(), text));
        }
        out
    }

    /// Resolves a list of nodes and joins the text between widgets.
    fn children(&mut self, nodes: Option<&Value>, bindings: &mut Vec<(String, Val)>, prefix: &str) -> Vec<Value> {
        let mut pieces = Vec::new();
        self.nodes(nodes, bindings, prefix, &mut pieces);
        let mut out = Vec::new();
        let mut run = String::new();
        let flush = |run: &mut String, out: &mut Vec<Value>| {
            let text = collapse(run);
            if !text.is_empty() {
                out.push(json!({ "text": text }));
            }
            run.clear();
        };
        for piece in pieces {
            match piece {
                Piece::Text(t) => run.push_str(&t),
                Piece::Node(n) => {
                    flush(&mut run, &mut out);
                    out.push(n);
                }
            }
        }
        flush(&mut run, &mut out);
        out
    }

    fn nodes(&mut self, nodes: Option<&Value>, bindings: &mut Vec<(String, Val)>, prefix: &str, out: &mut Vec<Piece>) {
        for (i, node) in nodes.and_then(Value::as_array).into_iter().flatten().enumerate() {
            let path = if prefix.is_empty() {
                i.to_string()
            } else {
                format!("{prefix}.{i}")
            };
            self.node(node, bindings, &path, out);
        }
    }

    fn node(&mut self, node: &Value, bindings: &mut Vec<(String, Val)>, path: &str, out: &mut Vec<Piece>) {
        if let Some(locals) = node["scope"].as_array() {
            let depth = bindings.len();
            for name in locals.iter().filter_map(Value::as_str) {
                let key = format!("{name}@{path}");
                self.out.active.insert(key.clone());
                bindings.push((format!("@{name}"), text(&key)));
            }
            self.nodes(node.get("children"), bindings, path, out);
            bindings.truncate(depth);
        } else if let Some(t) = node.get("text").and_then(Value::as_str) {
            out.push(Piece::Text(t.to_owned()));
        } else if let Some(expr) = node.get("expr") {
            out.push(Piece::Text(self.eval(expr, bindings).to_text().into_owned()));
        } else if let Some(arms) = node.get("if").and_then(Value::as_array) {
            for (n, arm) in arms.iter().enumerate() {
                if self.eval(&arm["when"], bindings).truthy() {
                    return self.nodes(arm.get("then"), bindings, &format!("{path}:{n}"), out);
                }
            }
            if let Some(els) = node.get("else") {
                self.nodes(Some(els), bindings, &format!("{path}:{}", arms.len()), out);
            }
        } else if let Some(list) = node.get("each") {
            let Val::List(items) = self.eval(list, bindings) else {
                return;
            };
            let depth = bindings.len();
            let mut seen = std::collections::BTreeSet::new();
            for (n, item) in items.into_iter().enumerate() {
                bindings.push((node["item"].as_str().unwrap_or_default().to_owned(), item));
                if let Some(index) = node.get("index").and_then(Value::as_str) {
                    bindings.push((index.to_owned(), Val::Num(n as f64)));
                }
                let key = match node.get("key") {
                    Some(k) if !k.is_null() => self.eval(k, bindings).to_text().into_owned(),
                    _ => n.to_string(),
                };
                let key = key.replace('%', "%25").replace('[', "%5B").replace(']', "%5D");
                if key.is_empty() || !seen.insert(key.clone()) {
                    let message = if key.is_empty() {
                        "Missing row key".to_string()
                    } else {
                        format!("Duplicate row key: {key}")
                    };
                    out.push(Piece::Node(json!({"text":message})));
                    bindings.truncate(depth);
                    continue;
                }
                bindings.push(("#".into(), text(&key)));
                self.nodes(node.get("body"), bindings, &format!("{path}[{key}]"), out);
                bindings.truncate(depth);
            }
        } else if let Some(source) = node.get("source").and_then(Value::as_str) {
            let args = self.pairs(node.get("args"), bindings);
            let target = instance(bindings, node["instance"].as_str().unwrap_or(source));
            let loaded = self.data.iter().find(|d| d.source == target && d.args == args).map(|e| &e.loaded);
            let mut request = json!({"name":source,"load":node["load"],"args":args});
            if target != source {
                request["instance"] = json!(target);
            }
            if let Some(status) = node["status"].as_str() {
                request["status"] = json!(slot(bindings, status));
            }
            if node["hideStale"] == true {
                request["hideStale"] = json!(true);
            }
            let current = match loaded {
                Some(Loaded::Value(v)) => v.clone(),
                _ => Val::Undefined,
            };
            bindings.push((node["bind"].as_str().unwrap_or("data").into(), current));
            if let Some(poll) = node.get("poll") {
                let value = poll.as_f64().map(Val::Num).unwrap_or_else(|| self.eval(poll, bindings));
                if let Val::Num(n) = value
                    && n.fract() == 0.
                    && (1.0..=86400.0).contains(&n)
                {
                    request["poll"] = json!(n as u32);
                }
            }
            self.out.sources.push(request);
            match loaded {
                Some(Loaded::Value(_)) => self.nodes(node.get("children"), bindings, path, out),
                other => {
                    self.out.suspended.push(format!("{path}."));
                    out.push(Piece::Node(match other {
                        Some(Loaded::Failed(message)) => json!({"error":target,"message":message,"id":path}),
                        _ => json!({"loading":target,"id":path}),
                    }));
                }
            }
            bindings.pop();
        } else if let Some(widget) = node.get("widget").and_then(Value::as_str) {
            let resolved = self.widget(widget, node, bindings, path);
            if matches!(widget, "Service" | "Effect" | "Appearance") {
                self.out.services.push(resolved);
            } else {
                out.push(Piece::Node(resolved));
            }
        }
    }

    fn widget(&mut self, widget: &str, node: &Value, bindings: &mut Vec<(String, Val)>, path: &str) -> Value {
        let mut attrs = Map::new();
        for (name, value) in node.get("attrs").and_then(Value::as_object).into_iter().flatten() {
            let resolved = if value.as_bool() == Some(true) {
                Some(Value::Bool(true))
            } else if let Some(parts) = value.get("parts").and_then(Value::as_array) {
                let mut s = String::new();
                for part in parts {
                    match part.get("text").and_then(Value::as_str) {
                        Some(t) => s.push_str(t),
                        None => s.push_str(&self.eval(&part["expr"], bindings).to_text()),
                    }
                }
                Some(Value::String(s))
            } else {
                match self.eval(value, bindings) {
                    v if widget == "Preference" && name == "value" => Some(Value::String(v.to_text().into_owned())),
                    v if name == "markers" || name == "values" || name == "commands" => Some(to_tagged(&v)),
                    Val::List(values) if (name == "options" || name == "labels") && values.iter().all(|v| matches!(v, Val::Str(_))) => {
                        Some(Value::Array(values.iter().map(to_tagged).collect()))
                    }
                    v if matches!(widget, "NativeView" | "Service") && name.starts_with("value-") => match v {
                        Val::Num(n) if n.is_finite() => Some(json!(n)),
                        Val::Bool(b) => Some(Value::Bool(b)),
                        Val::Str(s) => Some(Value::String(s.to_string())),
                        Val::List(_) | Val::Obj(_) => Some(to_tagged(&v)),
                        _ => None,
                    },
                    Val::Null | Val::Undefined | Val::Bool(false) => None,
                    Val::Bool(true) => Some(Value::Bool(true)),
                    other => Some(Value::String(other.to_text().into_owned())),
                }
            };
            if let Some(v) = resolved {
                attrs.insert(name.clone(), v);
            }
        }

        for attr in ["more", "invalidate", "refresh", "result"] {
            if let Some(name) = attrs.get(attr).and_then(Value::as_str) {
                let target = if attr == "result" {
                    slot(bindings, name)
                } else {
                    instance(bindings, name)
                };
                attrs.insert(attr.into(), json!(target));
            }
        }
        if attrs.contains_key("command") {
            let body: Map<_, _> = node["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    let value = self.eval(&entry["value"], bindings);
                    (
                        entry["name"].as_str().unwrap().to_owned(),
                        if matches!(value, Val::Undefined) {
                            Value::Null
                        } else {
                            to_tagged(&value)
                        },
                    )
                })
                .collect();
            attrs.insert("body".into(), Value::Object(body));
        }
        for (key, schema) in node["propTypes"].as_object().into_iter().flatten() {
            if let Some(path) = invalid_path(schema, attrs.get(key).unwrap_or(&Value::Null), key.clone()) {
                attrs.insert("invalidProperty".into(), Value::String(path));
                break;
            }
        }
        let class = attrs.get("class").and_then(Value::as_str).map(str::to_owned);
        let mut style = Map::new();
        let rules = node.get("localStyle").or_else(|| self.screen.document.get("style"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for with_class in [false, true] {
            for rule in rules {
                if rule["minWidth"].as_u64().unwrap_or(0) > u64::from(self.width) {
                    continue;
                }
                let applies = rule["widget"] == widget
                    && if with_class {
                        class.is_some() && rule["class"].as_str() == class.as_deref()
                    } else {
                        rule["class"].is_null()
                    };
                if applies {
                    for (k, v) in rule.get("decls").and_then(Value::as_object).into_iter().flatten() {
                        style.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        let mut on = Vec::new();
        for (event, handler) in node.get("on").and_then(Value::as_object).into_iter().flatten() {
            on.push(Value::String(event.clone()));
            self.out.handlers.insert(
                (path.to_owned(), event.clone()),
                Bound {
                    handler: handler.clone(),
                    bindings: bindings.clone(),
                },
            );
        }

        let mut resolved = Map::new();
        resolved.insert("widget".into(), Value::String(widget.to_owned()));
        resolved.insert("id".into(), Value::String(path.to_owned()));
        resolved.insert("attrs".into(), Value::Object(attrs));
        resolved.insert("style".into(), Value::Object(style));
        resolved.insert("on".into(), Value::Array(on));
        if node.get("fields").is_some() {
            // A form has no way to send `null`, so such a field is left out.
            let fields = self.pairs(node.get("fields"), bindings);
            resolved.insert(
                "fields".into(),
                Value::Array(fields.iter().filter_map(|(k, v)| v.as_ref().map(|v| json!([k, v]))).collect()),
            );
        }
        let hidden = matches!(widget, "Sheet" | "Dialog" | "Disclosure") && resolved["attrs"].get("open").is_none();
        let children = if hidden { vec![] } else { self.children(node.get("children"), bindings, path) };
        resolved.insert("children".into(), Value::Array(children));
        Value::Object(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope_of<'a>(state: &'a BTreeMap<String, Val>, params: &'a BTreeMap<String, String>) -> Scope<'a> {
        Scope {
            state,
            params,
            bindings: Vec::new(),
        }
    }

    #[test]
    fn plus_equals_follows_javascript() {
        let params = BTreeMap::new();
        let run = |start: Val, rhs: Value| {
            let state = BTreeMap::from([("x".to_owned(), start)]);
            assign(&json!({ "set": "x", "op": "+=", "expr": rhs }), &scope_of(&state, &params), None)
                .unwrap()
                .1
        };
        assert_eq!(run(Val::Num(1.0), json!({ "num": 2 })), Val::Num(3.0));
        assert_eq!(run(text("a"), json!({ "num": 2 })), text("a2"));
        assert_eq!(run(Val::Null, json!({ "lit": "!" })), text("null!"));
        assert_eq!(run(Val::Null, json!({ "num": 1 })), Val::Num(1.0));
        assert!(matches!(run(Val::Undefined, json!({ "num": 1 })), Val::Num(n) if n.is_nan()));
        assert_eq!(
            run(Val::List(vec![Val::Num(1.0), Val::Null]), json!({ "bool": true })),
            text("1,true")
        );
    }

    #[test]
    fn tagged_values_round_trip() {
        for v in [
            Val::Undefined,
            Val::Null,
            Val::Num(f64::INFINITY),
            Val::Num(f64::NEG_INFINITY),
            Val::Num(1.5),
            Val::Num(3.0),
            text("x"),
            Val::List(vec![Val::Bool(true)]),
        ] {
            assert_eq!(from_tagged(&to_tagged(&v)), v);
        }
        assert!(matches!(from_tagged(&to_tagged(&Val::Num(f64::NAN))), Val::Num(n) if n.is_nan()));
        assert_eq!(to_tagged(&Val::Num(3.0)).to_string(), "3");
    }

    #[test]
    fn chart_keeps_numeric_values_and_labels() {
        let document = json!({
            "v": 1,
            "state": {
                "series": { "list": [{ "num": 0 }, { "num": 4 }, { "num": 2 }] },
                "days": { "list": [{ "lit": "Mon" }, { "lit": "Tue" }, { "lit": "Wed" }] }
            },
            "tree": [{
                "widget": "Chart",
                "attrs": {
                    "label": { "lit": "Opens" },
                    "values": { "path": ["series"] },
                    "labels": { "path": ["days"] },
                    "kind": { "lit": "bars" }
                }
            }]
        });
        let chart = Screen::open(&document, &BTreeMap::new()).unwrap().resolve(&[]).tree.remove(0);
        assert_eq!(chart["attrs"]["values"], json!([0, 4, 2]));
        assert_eq!(chart["attrs"]["labels"], json!(["Mon", "Tue", "Wed"]));
        assert_eq!(chart["attrs"]["kind"], "bars");
        assert_eq!(chart["attrs"]["label"], "Opens");
    }

    #[test]
    fn named_scroll_end_reads_the_event_parameter() {
        let document = json!({
            "v": 2,
            "functions": {
                "threadEnd": {
                    "async": false,
                    "params": [{ "name": "atEnd", "type": "boolean" }],
                    "result": "void",
                    "steps": [{ "set": "more", "op": "=", "expr": { "not": { "path": ["atEnd"] } } }]
                }
            },
            "state": { "more": { "bool": false } },
            "style": [],
            "tree": [{
                "widget": "Screen",
                "attrs": {},
                "on": {},
                "children": [{
                    "widget": "Scroll",
                    "attrs": {},
                    "on": {
                        "end": {
                            "run": "threadEnd",
                            "args": [{ "path": ["atEnd"] }],
                            "eventInput": false,
                            "param": "atEnd",
                            "inputType": "boolean"
                        }
                    },
                    "children": []
                }]
            }]
        });
        let mut screen = Screen::open(&document, &BTreeMap::new()).unwrap();
        let resolved = screen.resolve(&[]);
        let id = resolved.tree[0]["children"][0]["id"].as_str().unwrap().to_owned();
        assert!(screen.dispatch(&resolved, &id, "end", Some("true")));
        assert_eq!(screen.state["more"], Val::Bool(false));
        let resolved = screen.resolve(&[]);
        assert!(screen.dispatch(&resolved, &id, "end", Some("false")));
        assert_eq!(screen.state["more"], Val::Bool(true));
    }

    #[test]
    fn a_document_from_another_version_is_refused() {
        let err = Screen::open(&json!({ "v": 3, "state": {}, "style": [], "tree": [] }), &BTreeMap::new()).unwrap_err();
        assert!(err.contains("version 3"), "{err}");
        assert!(Screen::open(&json!({ "state": {}, "tree": [] }), &BTreeMap::new()).is_err());
    }
}

fn invalid_path(schema: &Value, value: &Value, path: String) -> Option<String> {
    if let (Some(fields), Some(record)) = (schema.as_object(), value.as_object()) {
        for (key, ty) in fields {
            if let Some(error) = invalid_path(ty, &value[key], format!("{path}.{key}")) {
                return Some(error);
            }
        }
        return (record.len() != fields.len()).then_some(path);
    }
    if let (Some(items), Some(values)) = (schema.as_array(), value.as_array()) {
        return values
            .iter()
            .enumerate()
            .find_map(|(i, v)| invalid_path(&items[0], v, format!("{path}[{i}]")));
    }
    let ok = match schema.as_str() {
        Some("string") => value.is_string(),
        Some("number") => value.is_number(),
        Some("boolean") => value.is_boolean(),
        _ => false,
    };
    (!ok).then_some(path)
}
