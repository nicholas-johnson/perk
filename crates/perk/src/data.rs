//! The page data layer: resolver arguments, resolver dispatch, and the
//! projection that decides which fields of a view leave the server.
//!
//! Generated code calls [`resolve`] for every source a page loads, with the
//! [`Args`] built from the request. The same call serves the HTML render and
//! the route's `__data.json` endpoint.

use std::future::Future;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::context::RequestContext;
use crate::error::Error;

/// The parts of a request a page's sources can read: the route's parameters
/// and the query string, both percent-decoded.
#[derive(Debug, Default, Clone)]
pub struct RouteInput {
    /// `(name, value)` for every dynamic segment, in path order.
    pub params: Vec<(String, String)>,
    pub query: Vec<(String, String)>,
}

impl RouteInput {
    /// A route parameter's value, or `""` when the route has no such parameter.
    pub fn param(&self, name: &str) -> &str {
        self.params.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }

    /// The source names `?__only=a,b` asks for, if the query names any.
    pub fn only(&self) -> Option<Vec<&str>> {
        let v = self.query.iter().rev().find(|(k, _)| k == ONLY).map(|(_, v)| v.as_str())?;
        Some(v.split(',').map(str::trim).filter(|s| !s.is_empty()).collect())
    }

    /// Which view's projection `__data.json` should use.
    ///
    /// Absent and `web` are the web view, so existing pages stay unchanged.
    /// `native` is the phone screen. Anything else is a 400; a caller cannot
    /// invent a shape.
    pub fn client(&self) -> Result<Client, Error> {
        match self.query.iter().rev().find(|(k, _)| k == defaults::CLIENT).map(|(_, v)| v.as_str()) {
            None | Some("web") => Ok(Client::Web),
            Some("native") => Ok(Client::Native),
            Some(other) => Err(Error::BadRequest(format!("unknown client `{other}`"))),
        }
    }

    /// The arguments every source on the page starts from: the query string,
    /// minus reserved `__` keys, with route parameters taking precedence.
    pub fn args(&self) -> Args {
        let mut args = Args::default();
        for (k, v) in &self.query {
            if !k.starts_with(defaults::RESERVED_PREFIX) {
                args.pairs.push((k.clone(), v.clone()));
            }
        }
        for (k, v) in &self.params {
            args.set(k, Some(v.clone()));
        }
        args
    }
}

/// Defaults for the data endpoint. `perk.toml` does not set these yet;
/// `loading.js` repeats `DATA_FILE`, `ONLY` and `RESERVED_PREFIX`, so a change
/// here must change it too.
pub mod defaults {
    /// The file name appended to a route's path: `{route}/__data.json`.
    pub const DATA_FILE: &str = "__data.json";
    /// The query key that names the sources to run: `?__only=a,b`.
    pub const ONLY: &str = "__only";
    /// The query key that selects a view's projection: `?__client=native`.
    pub const CLIENT: &str = "__client";
    /// Query keys with this prefix belong to the framework, not to resolvers.
    pub const RESERVED_PREFIX: &str = "__";
    /// `Cache-Control` for a live `__data.json` response (with `Vary: Cookie`).
    pub const LIVE_CACHE: &str = "private, no-store";
    /// `Cache-Control` for a prerendered route's static `__data.json`.
    pub const STATIC_CACHE: &str = "public, max-age=300";
}

pub use defaults::ONLY;

/// A view of a route. Web is the HTML page. Native is the phone screen
/// described by a `.native.perk` file. Android and iOS share that screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
    Web,
    Native,
}

/// Arguments for one resolver, as string pairs.
///
/// They come from three places, later ones winning: the query string, the
/// route's parameters, and the `args={{ … }}` the page passes in its template.
/// A resolver that takes an args struct gets them deserialized the way a form
/// or query string is (`"2"` becomes `2u32`), so every place speaks the same
/// format and a browser can send them in a URL.
#[derive(Debug, Default, Clone)]
pub struct Args {
    pairs: Vec<(String, String)>,
}

impl Args {
    /// Sets `name`, replacing any value the query or route gave it. `None`
    /// (a JavaScript `null` or `undefined`) removes it.
    pub fn set(&mut self, name: &str, value: Option<String>) -> &mut Self {
        self.pairs.retain(|(k, _)| k != name);
        if let Some(v) = value {
            self.pairs.push((name.to_owned(), v));
        }
        self
    }

    /// Sets `name` only when the request did not send it. Used for arguments
    /// that read `$state`: the browser sends the current value, and the
    /// initial value applies otherwise.
    pub fn set_default(&mut self, name: &str, value: Option<String>) -> &mut Self {
        if !self.pairs.iter().any(|(k, _)| k == name) {
            self.set(name, value);
        }
        self
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.pairs.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    /// Deserializes the pairs into `A`. A malformed or missing argument is a
    /// 400 that names the source.
    pub fn parse<A: DeserializeOwned>(&self, source: &str) -> Result<A, Error> {
        let encoded = serde_urlencoded::to_string(&self.pairs).map_err(Error::internal)?;
        serde_urlencoded::from_str(&encoded).map_err(|e| Error::BadRequest(format!("invalid arguments for `{source}`: {e}")))
    }
}

/// Deserialize one JSON-encoded argument inside a normal query/form struct.
/// Use `#[serde(deserialize_with = "perk::structured")]` on a nested field.
pub fn structured<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned,
{
    let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
    serde_json::from_str(&raw).map_err(serde::de::Error::custom)
}

// JS stringifies integral numbers without a decimal point. Match that wire
// format so Serde can decode integer fields on both first render and refresh.
fn argument_json(value: &crate::js::Val) -> serde_json::Value {
    use crate::js::Val;
    match value {
        Val::Num(n) if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 => (*n as i64).into(),
        Val::List(xs) => xs.iter().map(argument_json).collect(),
        Val::Obj(fields) => fields.iter()
            .filter(|(_, v)| !matches!(v, Val::Undefined))
            .map(|(k, v)| (k.to_string(), argument_json(v))).collect(),
        other => crate::js::json_val(other),
    }
}

/// The text a template value has as an argument: JavaScript `String(v)`, or
/// `None` for `null` and `undefined`.
pub fn arg_value(v: &crate::js::Val) -> Option<String> {
    match v {
        crate::js::Val::Undefined | crate::js::Val::Null => None,
        crate::js::Val::Obj(_) | crate::js::Val::List(_) => Some(argument_json(v).to_string()),
        v => Some(v.to_text().into_owned()),
    }
}

#[doc(hidden)]
pub struct NoArgs;
#[doc(hidden)]
pub struct WithArgs<A>(std::marker::PhantomData<A>);

/// A function the compiler can call as a source.
///
/// Implemented for `async fn(&Ctx) -> Result<View, Error>` and for
/// `async fn(&Ctx, A) -> Result<View, Error>` where `A: Deserialize`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a Perk resolver",
    label = "a source is `async fn(ctx: &Ctx) -> Result<View, Error>` or `async fn(ctx: &Ctx, args: Args) -> Result<View, Error>`",
    note = "an args type derives `serde::Deserialize` and owns its data (`String`, not `&str`)"
)]
pub trait Resolver<'a, S, M>: Sized {
    type View;
    fn resolve(self, source: &'static str, ctx: &'a RequestContext<S>, args: Args) -> impl Future<Output = Result<Self::View, Error>> + Send + 'a;
}

impl<'a, S, F, Fut, V> Resolver<'a, S, NoArgs> for F
where
    S: 'a,
    F: FnOnce(&'a RequestContext<S>) -> Fut,
    Fut: Future<Output = Result<V, Error>> + Send + 'a,
{
    type View = V;
    fn resolve(self, _source: &'static str, ctx: &'a RequestContext<S>, _args: Args) -> impl Future<Output = Result<V, Error>> + Send + 'a {
        self(ctx)
    }
}

impl<'a, S, F, Fut, V, A> Resolver<'a, S, WithArgs<A>> for F
where
    S: 'a,
    F: FnOnce(&'a RequestContext<S>, A) -> Fut,
    Fut: Future<Output = Result<V, Error>> + Send + 'a,
    A: DeserializeOwned,
{
    type View = V;
    fn resolve(self, source: &'static str, ctx: &'a RequestContext<S>, args: Args) -> impl Future<Output = Result<V, Error>> + Send + 'a {
        let call = args.parse::<A>(source).map(|a| self(ctx, a));
        async move {
            match call {
                Ok(fut) => fut.await,
                Err(e) => Err(e),
            }
        }
    }
}

/// Calls a resolver with or without arguments. Called by generated code.
pub fn resolve<'a, S, M, F: Resolver<'a, S, M>>(f: F, source: &'static str, ctx: &'a RequestContext<S>, args: Args) -> impl Future<Output = Result<F::View, Error>> + Send + 'a {
    #[cfg(debug_assertions)]
    test_event("sources", source);
    f.resolve(source, ctx, args)
}

/// The test runner provides a private file for its child process. Only record
/// declared names, never arguments, session identifiers or response data.
#[cfg(debug_assertions)]
pub(crate) fn test_event(kind: &str, name: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("PERK_TEST_EVENTS") else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(path) {
        let line = format!("{}\n", serde_json::json!([kind, name]));
        let _ = file.write_all(line.as_bytes());
    }
}

/// Which parts of a serialized view a page reads. The compiler builds one
/// per source from every template, layout and component on the page.
#[derive(Debug)]
pub enum Shape {
    /// The whole value: a template renders or passes it as it is.
    Whole,
    /// Only these fields: `(template name, serde name to try next, shape)`.
    /// Lists apply the shape to each item.
    Fields(&'static [(&'static str, &'static str, Shape)]),
}

/// Keeps the parts of `v` that `shape` names, under the names templates use.
///
/// A template reads `data.displayName`. The view's serde name is tried as
/// written first, then as snake case, so views need no
/// `#[serde(rename_all = "camelCase")]`. A value sent whole has its object
/// keys converted to camelCase.
pub fn project(v: &Value, shape: &Shape) -> Value {
    match (shape, v) {
        (Shape::Whole, v) => camelize(v),
        (Shape::Fields(fields), Value::Array(items)) => {
            // Only `.length` is read: keep the count, not the items.
            if fields.iter().all(|(name, _, _)| *name == "length") {
                return Value::Array(vec![Value::Null; items.len()]);
            }
            Value::Array(items.iter().map(|item| project(item, shape)).collect())
        }
        (Shape::Fields(fields), Value::Object(obj)) => {
            let mut out = Map::new();
            for (name, alt, sub) in *fields {
                if let Some(field) = obj.get(*name).or_else(|| obj.get(*alt)) {
                    out.insert((*name).to_owned(), project(field, sub));
                }
            }
            Value::Object(out)
        }
        (Shape::Fields(_), v) => v.clone(),
    }
}

fn camelize(v: &Value) -> Value {
    match v {
        Value::Object(obj) => Value::Object(obj.iter().map(|(k, v)| (camel_key(k), camelize(v))).collect()),
        Value::Array(items) => Value::Array(items.iter().map(camelize).collect()),
        v => v.clone(),
    }
}

/// `display_name` → `displayName`. Keys without an inner `_` are unchanged.
fn camel_key(k: &str) -> String {
    let lead = k.len() - k.trim_start_matches('_').len();
    let mut out = String::with_capacity(k.len());
    out.push_str(&k[..lead]);
    let mut upper = false;
    for c in k[lead..].chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    if upper {
        out.push('_');
    }
    out
}

/// What a route's `data` function returns: `{"s": {source: data}}`.
pub struct Data {
    pub value: Value,
    pub sources_time: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    static ITEM: Shape = Shape::Fields(&[("displayName", "display_name", Shape::Whole)]);
    static VIEW: Shape = Shape::Fields(&[("title", "title", Shape::Whole), ("items", "items", Shape::Fields(&[("displayName", "display_name", Shape::Whole)])), ("tags", "tags", Shape::Fields(&[("length", "length", Shape::Whole)]))]);

    #[test]
    fn projection_keeps_only_read_fields_under_template_names() {
        let v = serde_json::json!({
            "title": "T", "secret": "s",
            "items": [{ "display_name": "A", "email": "a@x" }, { "displayName": "B" }],
            "tags": ["x", "y"],
        });
        let p = project(&v, &VIEW);
        assert_eq!(p, serde_json::json!({ "title": "T", "items": [{ "displayName": "A" }, { "displayName": "B" }], "tags": [null, null] }));
        assert_eq!(project(&serde_json::json!({ "display_name": "x" }), &ITEM), serde_json::json!({ "displayName": "x" }));
    }

    #[test]
    fn whole_values_are_camel_cased() {
        let v = serde_json::json!({ "last_seen_at": 1, "nested": [{ "a_b": true }], "_private": 0, "plain": "x" });
        assert_eq!(camelize(&v), serde_json::json!({ "lastSeenAt": 1, "nested": [{ "aB": true }], "_private": 0, "plain": "x" }));
    }

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct PageArgs {
        page: u32,
        tag: Option<String>,
    }

    #[test]
    fn args_layer_query_params_and_page_values() {
        let input = RouteInput {
            params: vec![("slug".into(), "notes".into())],
            query: vec![("slug".into(), "evil".into()), ("page".into(), "2".into()), ("__only".into(), "x".into())],
        };
        let mut args = input.args();
        assert_eq!(args.get("slug"), Some("notes"), "the path beats the query");
        assert_eq!(args.get("__only"), None, "reserved keys are not arguments");
        args.set_default("page", Some("1".into()));
        assert_eq!(args.parse::<PageArgs>("posts").unwrap(), PageArgs { page: 2, tag: None });
        args.set("page", Some("abc".into()));
        let err = args.parse::<PageArgs>("posts").unwrap_err();
        assert_eq!(err.status(), 400);
        assert!(err.public_message().contains("invalid arguments for `posts`"), "{err}");
        assert_eq!(input.only(), Some(vec!["x"]));
        assert_eq!(input.client().unwrap(), Client::Web);
        let native = RouteInput { query: vec![("__client".into(), "native".into())], ..input };
        assert_eq!(native.client().unwrap(), Client::Native);
        assert_eq!(native.args().get("__client"), None, "the client id is not a resolver argument");
        let bad = RouteInput { query: vec![("__client".into(), "phone".into())], ..RouteInput::default() };
        assert_eq!(bad.client().unwrap_err().status(), 400);
    }
}
