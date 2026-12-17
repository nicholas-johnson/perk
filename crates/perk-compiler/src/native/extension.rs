//! A build-time contract shared with the Swift and Kotlin source generators.
use super::{AttrValue, Diag, Expr, Part};
use crate::parse::Element;
use std::collections::BTreeMap;

/// The scalar types that cross a NativeView boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeType {
    String,
    Boolean,
    Number,
}

impl NativeType {
    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Boolean => "boolean",
            Self::Number => "number",
        }
    }
}

/// Names become source identifiers and file names. Parse again when reading
/// screens.json so a stale or edited build artifact can't inject source.
#[derive(Debug, PartialEq, Eq)]
pub struct NativeContract {
    pub name: String,
    pub props: BTreeMap<String, NativeType>,
    pub events: BTreeMap<String, NativeType>,
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn fields(list: &str) -> Result<BTreeMap<String, NativeType>, String> {
    let mut fields = BTreeMap::new();
    if list.is_empty() {
        return Ok(fields);
    }
    for field in list.split(',') {
        let Some((name, ty)) = field.trim().split_once(':') else {
            return Err(format!(
                "expected a typed NativeView field like label:string, got {field:?}"
            ));
        };
        if !identifier(name) || !name.as_bytes()[0].is_ascii_lowercase() {
            return Err(format!(
                "invalid NativeView field {name:?}, use a lowercase initial and ASCII letters or digits"
            ));
        }
        let ty = match ty {
            "string" => NativeType::String,
            "boolean" => NativeType::Boolean,
            "number" => NativeType::Number,
            _ => {
                return Err(format!(
                    "unknown NativeView type {ty:?}, use string, boolean or number"
                ));
            }
        };
        if fields.insert(name.into(), ty).is_some() {
            return Err(format!("duplicate NativeView field {name:?}"));
        }
    }
    Ok(fields)
}

impl NativeContract {
    pub fn parse(name: &str, props: &str, events: &str) -> Result<Self, String> {
        if !identifier(name) || !name.as_bytes()[0].is_ascii_uppercase() || name == "Self" {
            return Err("NativeView needs a literal name starting with an uppercase ASCII letter followed by letters or digits".into());
        }
        let props = fields(props)?;
        let events = fields(events)?;
        if props.len() + events.len() > 64 {
            return Err("a NativeView takes at most 64 properties and events".into());
        }
        Ok(Self {
            name: name.into(),
            props,
            events,
        })
    }
}

pub(super) fn contract(e: &Element) -> Result<Option<NativeContract>, Diag> {
    if e.tag != "NativeView" {
        return Ok(None);
    }
    let literal = |name| match e.attrs.iter().find(|a| a.name == name).map(|a| &a.value) {
        Some(AttrValue::Static(value)) => Ok(value.as_str()),
        None => Ok(""),
        _ => Err(Diag::new(
            e.pos,
            format!("NativeView `{name}` must be literal"),
        )),
    };
    let schema = NativeContract::parse(literal("name")?, literal("props")?, literal("events")?)
        .map_err(|msg| Diag::new(e.pos, msg))?;
    for (name, ty) in &schema.props {
        let attr = format!("value-{name}");
        let Some(value) = e.attrs.iter().find(|a| a.name == attr) else {
            return Err(Diag::new(
                e.pos,
                format!("missing NativeView property `{attr}`"),
            ));
        };
        let valid = match &value.value {
            AttrValue::Parts(parts) => match parts.as_slice() {
                [Part::Expr(Expr::Bool(_))] => *ty == NativeType::Boolean,
                [Part::Expr(Expr::Num(_))] => *ty == NativeType::Number,
                [Part::Expr(Expr::Str(_))] => *ty == NativeType::String,
                [Part::Expr(Expr::Null | Expr::List(_) | Expr::Obj(_))] => false,
                [Part::Expr(_)] => true, // Dynamic values are checked by the generated adapters.
                _ => *ty == NativeType::String,
            },
            AttrValue::Static(_) => *ty == NativeType::String,
            _ => false,
        };
        if !valid {
            return Err(Diag::new(
                e.pos,
                format!("NativeView `{attr}` needs a {}", ty.tag()),
            ));
        }
    }
    Ok(Some(schema))
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_invalid_contracts() {
        for (attrs, error) in [
            ("name={name}", "literal"),
            ("name=\"../File\"", "uppercase"),
            (
                "name=\"Dial\" props=\"count:int\"",
                "unknown NativeView type",
            ),
            ("name=\"Dial\" props=\"x:string,x:number\"", "duplicate"),
            ("name=\"Dial\" props=\"count:number\"", "missing"),
            (
                "name=\"Dial\" props=\"count:number\" value-count=\"1\"",
                "needs a number",
            ),
            ("name=\"Dial\" value-count={1}", "no `value-count`"),
            ("name=\"Dial\" onchange={(n) => name = n}", "no `onchange`"),
        ] {
            let source = format!(
                "<script>let name = $state('')</script><Screen><NativeView {attrs} /></Screen>"
            );
            let err = crate::tests::compile_tree("extension", &[("index.native.perk", &source)])
                .unwrap_err();
            assert!(err.contains(error), "{err}");
        }
    }
}
