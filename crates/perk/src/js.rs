//! The value semantics shared by the Rust renderer and the browser runtime.
//!
//! Template expressions that run on the server are evaluated through [`Val`],
//! which follows the JavaScript rules for truthiness, strict equality,
//! relational comparison and number formatting. The browser evaluates the same
//! expressions natively, so both targets produce the same text.

use std::borrow::Cow;
use std::cmp::Ordering;

/// A JavaScript-shaped view of a Rust value. Strings are borrowed where possible.
#[derive(Debug, Clone, PartialEq)]
pub enum Val<'a> {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(Cow<'a, str>),
    /// A literal array. Empty and non-empty arrays are both truthy, as in JavaScript.
    List(Vec<Val<'a>>),
    /// A literal object, in written order. Objects are truthy, as in JavaScript.
    Obj(Vec<(Cow<'a, str>, Val<'a>)>),
}

impl<'a> Val<'a> {
    pub fn str(s: &'a str) -> Self {
        Val::Str(Cow::Borrowed(s))
    }

    pub fn from_len(n: usize) -> Val<'static> {
        Val::Num(n as f64)
    }

    /// JavaScript `Boolean(v)`.
    pub fn truthy(&self) -> bool {
        match self {
            Val::Undefined | Val::Null => false,
            Val::Bool(b) => *b,
            Val::Num(n) => !(*n == 0.0 || n.is_nan()),
            Val::Str(s) => !s.is_empty(),
            Val::List(_) | Val::Obj(_) => true,
        }
    }

    /// Elements of an array. Anything else is an empty list.
    pub fn items(&self) -> Vec<Val<'static>> {
        match self {
            Val::List(xs) => xs.iter().map(Val::owned).collect(),
            _ => Vec::new(),
        }
    }

    /// A field of an object, or an index of an array. Missing is `undefined`.
    pub fn get(&self, key: &str) -> Val<'static> {
        match self {
            Val::Obj(xs) => xs.iter().find(|(k, _)| k.as_ref() == key).map(|(_, v)| v.owned()).unwrap_or(Val::Undefined),
            Val::List(xs) => key.parse().ok().and_then(|i: usize| xs.get(i).map(Val::owned)).unwrap_or(Val::Undefined),
            _ => Val::Undefined,
        }
    }

    /// Optional chaining preserves missing lengths as undefined rather than zero.
    pub fn optional_get(&self, key: &str) -> Val<'static> {
        match (self, key) {
            (Val::List(_) | Val::Str(_), "length") => Val::Num(self.len() as f64),
            _ => self.get(key),
        }
    }

    /// `.length`: array and object size, or UTF-16 length of a string.
    pub fn len(&self) -> usize {
        match self {
            Val::List(xs) => xs.len(),
            Val::Obj(xs) => xs.len(),
            Val::Str(s) => s.encode_utf16().count(),
            _ => 0,
        }
    }

    fn owned(&self) -> Val<'static> {
        match self {
            Val::Undefined => Val::Undefined,
            Val::Null => Val::Null,
            Val::Bool(b) => Val::Bool(*b),
            Val::Num(n) => Val::Num(*n),
            Val::Str(s) => Val::Str(Cow::Owned(s.clone().into_owned())),
            Val::List(xs) => Val::List(xs.iter().map(Val::owned).collect()),
            Val::Obj(xs) => Val::Obj(xs.iter().map(|(k, v)| (Cow::Owned(k.clone().into_owned()), v.owned())).collect()),
        }
    }

    /// JavaScript `Number(v)` for the primitive cases the template language allows.
    pub fn to_number(&self) -> f64 {
        match self {
            Val::Undefined => f64::NAN,
            Val::Null => 0.0,
            Val::Obj(_) => f64::NAN,
            Val::List(_) => Val::Str(self.to_text()).to_number(),
            Val::Bool(b) => f64::from(u8::from(*b)),
            Val::Num(n) => *n,
            Val::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    0.0
                } else if t == "Infinity" || t == "+Infinity" {
                    f64::INFINITY
                } else if t == "-Infinity" {
                    f64::NEG_INFINITY
                } else if t.contains(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
                    f64::NAN
                } else {
                    t.parse().unwrap_or(f64::NAN)
                }
            }
        }
    }

    /// The text a template interpolation shows. `null` and `undefined` render as
    /// empty text in both targets.
    pub fn to_text(&self) -> Cow<'_, str> {
        match self {
            Val::Undefined | Val::Null => Cow::Borrowed(""),
            Val::Bool(true) => Cow::Borrowed("true"),
            Val::Bool(false) => Cow::Borrowed("false"),
            Val::Num(n) => Cow::Owned(number_to_string(*n)),
            Val::Str(s) => Cow::Borrowed(s),
            Val::List(xs) => Cow::Owned(xs.iter().map(|v| v.to_text()).collect::<Vec<_>>().join(",")),
            Val::Obj(_) => Cow::Borrowed("[object Object]"),
        }
    }
}

/// JavaScript addition stringifies arrays and objects and preserves the
/// spelling of nullish primitives during concatenation.
pub fn add(a: &Val, b: &Val) -> Val<'static> {
    fn string_like(v: &Val) -> bool {
        matches!(v, Val::Str(_) | Val::List(_) | Val::Obj(_))
    }
    fn string<'v>(v: &'v Val) -> Cow<'v, str> {
        match v {
            Val::Null => Cow::Borrowed("null"),
            Val::Undefined => Cow::Borrowed("undefined"),
            _ => v.to_text(),
        }
    }
    if string_like(a) || string_like(b) {
        Val::Str(Cow::Owned(format!("{}{}", string(a), string(b))))
    } else {
        Val::Num(a.to_number() + b.to_number())
    }
}

/// Generated optional paths call this method on a borrowed view or field.
/// Rust picks the direct implementation for `&Option<T>`, and borrows once
/// more to use the fallback for ordinary fields. Both keep the original
/// lifetime and type, without converting or cloning the whole view.
#[doc(hidden)]
pub trait OptionalField {
    type Value;
    fn perk_optional(self) -> Option<Self::Value>;
}

impl<'a, T> OptionalField for &'a Option<T> {
    type Value = &'a T;
    fn perk_optional(self) -> Option<Self::Value> {
        self.as_ref()
    }
}

impl<'a, T: ?Sized> OptionalField for &&'a T {
    type Value = &'a T;
    fn perk_optional(self) -> Option<Self::Value> {
        Some(*self)
    }
}

/// JavaScript `Number.prototype.toString()` for base 10.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if n == 0.0 {
        return "0".into();
    }
    let abs = n.abs();
    if (1e-6..1e21).contains(&abs) {
        // Rust's shortest round-trip formatting matches ECMAScript in this range.
        format!("{n}")
    } else {
        let s = format!("{n:e}");
        match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        }
    }
}

/// Conversion into the template's value model. Implemented for strings, numbers,
/// booleans and `Option`. A view type that is not one of these cannot be
/// interpolated, and rustc reports the missing implementation at build time.
pub trait ToJs {
    fn to_js(&self) -> Val<'_>;
}

impl ToJs for str {
    fn to_js(&self) -> Val<'_> {
        Val::str(self)
    }
}
impl ToJs for String {
    fn to_js(&self) -> Val<'_> {
        Val::str(self)
    }
}
impl ToJs for bool {
    fn to_js(&self) -> Val<'_> {
        Val::Bool(*self)
    }
}
impl<T: ToJs + ?Sized> ToJs for &T {
    fn to_js(&self) -> Val<'_> {
        (**self).to_js()
    }
}
impl<T: ToJs + ?Sized> ToJs for Box<T> {
    fn to_js(&self) -> Val<'_> {
        (**self).to_js()
    }
}
impl<T: ToJs> ToJs for Option<T> {
    fn to_js(&self) -> Val<'_> {
        match self {
            Some(v) => v.to_js(),
            None => Val::Null,
        }
    }
}
impl<'a> ToJs for Val<'a> {
    fn to_js(&self) -> Val<'_> {
        self.clone()
    }
}
macro_rules! num_to_js {
    ($($t:ty),*) => {$(
        impl ToJs for $t {
            #[allow(clippy::cast_lossless, clippy::cast_precision_loss)]
            fn to_js(&self) -> Val<'_> { Val::Num(*self as f64) }
        }
    )*};
}
num_to_js!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

// Floats render as the value the browser receives. Server data reaches the
// browser through `serde_json::to_value`, and JSON has no NaN or Infinity, so
// those become `null`. (`to_value` also widens an `f32` to `f64`, so `0.1f32`
// travels as `0.10000000149011612`, which is what `f64::from` gives here.)
impl ToJs for f64 {
    fn to_js(&self) -> Val<'_> {
        if self.is_finite() { Val::Num(*self) } else { Val::Null }
    }
}
impl ToJs for f32 {
    fn to_js(&self) -> Val<'_> {
        if self.is_finite() { Val::Num(f64::from(*self)) } else { Val::Null }
    }
}

/// Values with a JavaScript `.length`: strings count UTF-16 code units, as in
/// the browser; lists count elements.
pub trait JsLength {
    fn js_length(&self) -> usize;
}
impl JsLength for str {
    fn js_length(&self) -> usize {
        self.encode_utf16().count()
    }
}
impl JsLength for String {
    fn js_length(&self) -> usize {
        self.encode_utf16().count()
    }
}
impl<T> JsLength for Vec<T> {
    fn js_length(&self) -> usize {
        self.len()
    }
}
impl<T> JsLength for [T] {
    fn js_length(&self) -> usize {
        self.len()
    }
}
impl<T: JsLength + ?Sized> JsLength for &T {
    fn js_length(&self) -> usize {
        (**self).js_length()
    }
}

pub fn length<T: JsLength + ?Sized>(v: &T) -> Val<'static> {
    Val::from_len(v.js_length())
}

/// JavaScript `a === b`.
pub fn strict_eq(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Undefined, Val::Undefined) | (Val::Null, Val::Null) => true,
        (Val::Bool(x), Val::Bool(y)) => x == y,
        (Val::Num(x), Val::Num(y)) => x == y,
        (Val::Str(x), Val::Str(y)) => x == y,
        _ => false,
    }
}

/// The two-argument Math.min and Math.max forms. Preserve signed zeros
/// and propagate NaN, including NaN from numeric coercion.
pub fn extreme(a: &Val, b: &Val, max: bool) -> Val<'static> {
    let (a, b) = (a.to_number(), b.to_number());
    if a.is_nan() || b.is_nan() { return Val::Num(f64::NAN); }
    Val::Num(if a.total_cmp(&b).is_gt() == max { a } else { b })
}

/// JS Math.round breaks ties toward positive infinity. Truncating a
/// negative tie preserves the sign of zero without adding 0.5 to the input.
pub fn round(n: f64) -> f64 {
    if n.fract() == -0.5 { n.trunc() } else { n.round() }
}

/// Array.includes compares scalars with SameValueZero.
pub fn includes(list: &Val, needle: &Val) -> Val<'static> {
    Val::Bool(matches!(list, Val::List(xs) if xs.iter().any(|item|
        strict_eq(item, needle) || matches!((item, needle), (Val::Num(a), Val::Num(b)) if a.is_nan() && b.is_nan())
    )))
}

/// The abstract relational comparison behind `<`, `<=`, `>` and `>=`.
/// `None` means the comparison involves `NaN` and every operator is false.
fn compare(a: &Val, b: &Val) -> Option<Ordering> {
    if let (Val::Str(x), Val::Str(y)) = (a, b) {
        // JavaScript compares UTF-16 code units, not UTF-8 bytes.
        return Some(x.encode_utf16().cmp(y.encode_utf16()));
    }
    a.to_number().partial_cmp(&b.to_number())
}

pub fn lt(a: &Val, b: &Val) -> bool {
    compare(a, b) == Some(Ordering::Less)
}
pub fn gt(a: &Val, b: &Val) -> bool {
    compare(a, b) == Some(Ordering::Greater)
}
pub fn le(a: &Val, b: &Val) -> bool {
    matches!(compare(a, b), Some(Ordering::Less | Ordering::Equal))
}
pub fn ge(a: &Val, b: &Val) -> bool {
    matches!(compare(a, b), Some(Ordering::Greater | Ordering::Equal))
}

/// Escapes text for an HTML text node or a double-quoted attribute value.
/// The browser runtime uses the same five replacements.
pub fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_into(&mut out, s);
    out
}

/// Writes an interpolated value as escaped text.
pub fn text(out: &mut String, v: &Val) {
    escape_into(out, &v.to_text());
}

/// Writes `{@html …}`: the value as-is, unescaped. `null` and `undefined`
/// write nothing. The compiler only allows server-loaded data here.
pub fn raw(out: &mut String, v: &Val) {
    if !matches!(v, Val::Null | Val::Undefined) {
        out.push_str(&v.to_text());
    }
}

/// HTML boolean attributes: `true` is the bare name, `false` omits it.
const BOOLEAN_ATTRS: &[&str] = &[
    "allowfullscreen",
    "async",
    "autofocus",
    "autoplay",
    "checked",
    "controls",
    "default",
    "defer",
    "disabled",
    "formnovalidate",
    "hidden",
    "inert",
    "ismap",
    "itemscope",
    "loop",
    "multiple",
    "muted",
    "nomodule",
    "novalidate",
    "open",
    "playsinline",
    "readonly",
    "required",
    "reversed",
    "selected",
];

fn is_boolean_attr(name: &str) -> bool {
    BOOLEAN_ATTRS.iter().any(|a| name.eq_ignore_ascii_case(a))
}

/// Writes a bound attribute. On an HTML boolean attribute, `true` produces
/// the bare name and `false` omits it. On any other attribute a boolean is
/// the string `true` or `false`, so `aria-pressed={on}` can be
/// `aria-pressed="true"`. `null` and `undefined` omit the attribute.
/// Anything else is written as escaped text.
pub fn attr(out: &mut String, name: &str, v: &Val) {
    match v {
        Val::Null | Val::Undefined => {}
        Val::Bool(b) if !is_boolean_attr(name) => {
            out.push(' ');
            out.push_str(name);
            out.push_str(if *b { "=\"true\"" } else { "=\"false\"" });
        }
        Val::Bool(false) => {}
        Val::Bool(true) => {
            out.push(' ');
            out.push_str(name);
        }
        _ => {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            escape_into(out, &v.to_text());
            out.push('"');
        }
    }
}

/// Dynamic attributes may only affect presentation. Keep this list in
/// sync with the browser loop emitted by perk-compiler's js_element.
pub fn spread_attrs(out: &mut String, record: &Val, taken: &[&str]) {
    let Val::Obj(fields) = record else { return };
    for (i, (name, value)) in fields.iter().enumerate() {
        // A JS object literal keeps the last value for a duplicate key.
        if fields[i + 1..].iter().any(|(other, _)| other == name) {
            continue;
        }
        let name = name.as_ref();
        let allowed = matches!(name,
            "title" | "role" | "placeholder" | "hidden" | "disabled" | "required"
            | "readonly" | "inert" | "tabindex" | "alt")
            || ((name.starts_with("aria-") || name.starts_with("data-"))
                && !name.starts_with("data-perk")
                && name.len() > 5
                && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        if allowed && !taken.contains(&name)
            && matches!(value, Val::Bool(_) | Val::Num(_) | Val::Str(_))
        {
            attr(out, name, value);
        }
    }
}

/// Serialises a JSON value so it can sit inside `<script type="application/json">`.
pub fn html_safe_json(v: &serde_json::Value) -> String {
    let s = v.to_string();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(c),
        }
    }
    out
}

/// Import a projected value into the request-local state used by SSR.
pub fn from_projection(value: &serde_json::Value) -> Val<'static> {
    use serde_json::Value;
    match value {
        Value::Null => Val::Null,
        Value::Bool(b) => Val::Bool(*b),
        Value::Number(n) => Val::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => Val::Str(Cow::Owned(s.clone())),
        Value::Array(items) => Val::List(items.iter().map(from_projection).collect()),
        Value::Object(fields) => Val::Obj(fields.iter().map(|(k, v)| (Cow::Owned(k.clone()), from_projection(v))).collect()),
    }
}

/// A [`Val`] as JSON. Non-finite numbers become `null`, as they do in the handoff payload.
pub fn json_val(v: &Val<'_>) -> serde_json::Value {
    match v {
        Val::Undefined | Val::Null => serde_json::Value::Null,
        Val::Bool(b) => serde_json::Value::Bool(*b),
        Val::Num(n) => serde_json::Number::from_f64(*n).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null),
        Val::Str(s) => serde_json::Value::String(s.to_string()),
        Val::List(xs) => serde_json::Value::Array(xs.iter().map(json_val).collect()),
        Val::Obj(xs) => {
            let mut map = serde_json::Map::new();
            for (k, v) in xs {
                map.insert(k.to_string(), json_val(v));
            }
            serde_json::Value::Object(map)
        }
    }
}

/// The fields a handler reads, or the whole value when `fields` is empty.
pub fn row_fields(value: &serde_json::Value, fields: &[&str]) -> serde_json::Value {
    if fields.is_empty() {
        return value.clone();
    }
    let mut obj = serde_json::Map::new();
    if let serde_json::Value::Object(map) = value {
        for f in fields {
            obj.insert((*f).to_owned(), map.get(*f).cloned().unwrap_or(serde_json::Value::Null));
        }
    }
    serde_json::Value::Object(obj)
}

/// One `data-perk-row` object: each loop name the handler reads, and its value.
pub fn row_json(parts: &[(&str, serde_json::Value)]) -> String {
    let mut map = serde_json::Map::new();
    for (k, v) in parts {
        map.insert((*k).to_owned(), v.clone());
    }
    serde_json::Value::Object(map).to_string()
}

/// Keep row data adjacent to a reactive block without adding a DOM element.
/// A double hyphen can only occur inside a JSON string, even for negative numbers.
pub fn row_comment(parts: &[(&str, serde_json::Value)]) -> String {
    let body = row_json(parts).replace('<', "\\u003c").replace('>', "\\u003e").replace("--", "\\u002d\\u002d");
    format!("<!--{body}-->")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_format_like_javascript() {
        assert_eq!(number_to_string(1.0), "1");
        assert_eq!(number_to_string(-0.0), "0");
        assert_eq!(number_to_string(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(1.5e-7), "1.5e-7");
        assert_eq!(number_to_string(123456.0), "123456");
        assert_eq!(number_to_string(f64::NAN), "NaN");
    }

    #[test]
    fn truthiness_and_comparison_follow_javascript() {
        assert!(!Val::str("").truthy());
        assert!(Val::str("0").truthy());
        assert!(!Val::Num(f64::NAN).truthy());
        assert!(!strict_eq(&Val::Num(1.0), &Val::str("1")));
        assert!(lt(&Val::str("10"), &Val::str("9")));
        assert!(gt(&Val::str("10"), &Val::Num(9.0)));
        assert!(!le(&Val::Num(f64::NAN), &Val::Num(1.0)));
    }

    #[test]
    fn floats_render_as_their_json_value() {
        let text = |v: &dyn ToJs| v.to_js().to_text().into_owned();
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(v.to_js(), Val::Null, "{v}");
            assert_eq!(serde_json::to_value(v).unwrap(), serde_json::Value::Null);
        }
        assert_eq!(text(&f32::NAN), "");
        // The payload is built with `to_value`, which widens f32 to f64.
        let sent = serde_json::to_value(0.1f32).unwrap().to_string();
        assert_eq!(sent, "0.10000000149011612");
        assert_eq!(text(&0.1f32), sent);
        assert_eq!(text(&(0.1f64 + 0.2)), "0.30000000000000004");
    }

    #[test]
    fn booleans_are_strings_except_on_html_boolean_attributes() {
        let mut out = String::new();
        attr(&mut out, "disabled", &Val::Bool(true));
        attr(&mut out, "disabled", &Val::Bool(false));
        attr(&mut out, "aria-pressed", &Val::Bool(true));
        attr(&mut out, "aria-pressed", &Val::Bool(false));
        attr(&mut out, "aria-pressed", &Val::Null);
        assert_eq!(out, " disabled aria-pressed=\"true\" aria-pressed=\"false\"");
    }

    #[test]
    fn state_spread_allows_only_presentation_attributes() {
        let mut html = String::new();
        let record = from_projection(&serde_json::json!({
            "title": "overridden", "aria-label": "<x>", "disabled": true,
            "onclick": "bad", "style": "bad", "data-perk-on": "bad", "href": "bad",
            "data- onfocus": "bad", "placeholder": {"nested": "bad"}, "tabindex": null
        }));
        spread_attrs(&mut html, &record, &["title"]);
        assert_eq!(html, r#" aria-label="&lt;x&gt;" disabled"#);
    }

    #[test]
    fn row_comment_preserves_numbers_and_cannot_end_early() {
        let row = serde_json::json!({"n":-4.5, "s":"--><script><!--"});
        let encoded = row_comment(&[("row", row.clone())]);
        let body = &encoded[4..encoded.len() - 3];
        assert!(!body.contains("--") && !body.contains(['<', '>']));
        assert_eq!(serde_json::from_str::<serde_json::Value>(body).unwrap()["row"], row);
    }

    #[test]
    fn row_json_keeps_named_fields_and_a_bare_value() {
        let item = serde_json::json!({"id": "a", "name": "Ada", "note": "x"});
        let picked = row_fields(&item, &["id"]);
        assert_eq!(picked, serde_json::json!({"id": "a"}));
        assert_eq!(row_fields(&item, &[]), item);
        let text = row_json(&[("item", picked), ("i", serde_json::json!(2))]);
        assert_eq!(text, r#"{"i":2,"item":{"id":"a"}}"#);
    }

    #[test]
    fn json_payload_cannot_close_the_script_element() {
        let v = serde_json::json!({ "name": "</script><script>alert(1)</script>" });
        assert!(!html_safe_json(&v).contains('<'));
    }
    #[test]
    fn js_addition_and_nullable_fields() {
        assert_eq!(add(&Val::Bool(true), &Val::Null), Val::Num(1.0));
        assert_eq!(add(&Val::str("n="), &Val::Null).to_text(), "n=null");
        assert_eq!(add(&Val::str("n="), &Val::Undefined).to_text(), "n=undefined");
        struct Author { name: String }
        struct View { author: Option<Author> }
        let read = |view: &View| {
            view.perk_optional()
                .and_then(|v| (&v.author).perk_optional())
                .and_then(|a| (&a.name).perk_optional())
                .map_or(Val::Undefined, length)
        };
        assert_eq!(read(&View { author: Some(Author {name: "😀".into()}) }), Val::Num(2.0));
        assert_eq!(read(&View { author: None }), Val::Undefined);
        assert_eq!(Val::Null.optional_get("length"), Val::Undefined);
    }

}
