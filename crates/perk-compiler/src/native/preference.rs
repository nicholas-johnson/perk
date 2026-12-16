use super::{AttrValue, Diag, decode_entities, static_value};
use crate::parse::Element;

pub(super) fn check(e: &Element) -> Result<(), Diag> {
    let get = |name: &str| e.attrs.iter().find(|a| a.name == name);
    let error = |reason: &str| Diag::new(e.pos, format!("invalid `<Preference>`: {reason}"));
    if get("key").is_none() {
        return Err(error("provide a key"));
    }
    for name in ["key", "scope"] {
        if let Some(text) = get(name).and_then(|a| static_value(&a.value))
            && decode_entities(&text).trim().is_empty()
        {
            return Err(error(&format!("{name} cannot be empty")));
        }
    }
    if let Some(attr) = get("action") {
        let path = static_value(&attr.value)
            .map(|s| decode_entities(&s))
            .unwrap_or_default();
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains(['\\', '?', '#'])
            || path.chars().any(|c| c.is_whitespace() || c.is_control())
            || path.split('/').any(|segment| matches!(segment, "." | ".."))
        {
            return Err(error("action must be a literal path on this server"));
        }
    }
    if let Some(attr) = get("retryable") {
        if get("action").is_none() || !matches!(attr.value, AttrValue::Bare) {
            return Err(error("opt in with bare `retryable` and an action"));
        }
    } else if get("retry").is_some() {
        return Err(error("retry needs a retryable action"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;

    #[test]
    fn reject_ambiguous_bindings_and_replay() {
        for (attrs, reason) in [
            (r#"key="x" value={v}"#, "bind:value"),
            ("bind:value={v}", "provide a key"),
            (r#"key="" bind:value={v}"#, "cannot be empty"),
            (r#"key="x" bind:value={v} action={v}"#, "literal path"),
            (
                r#"key="x" bind:value={v} action="/&#47;other""#,
                "literal path",
            ),
            (r#"key="x" bind:value={v} retryable"#, "with bare"),
            (
                r#"key="x" bind:value={v} retryable={v} action="/post""#,
                "with bare",
            ),
            (
                r#"key="x" bind:value={v} retry={v} action="/post""#,
                "retryable action",
            ),
        ] {
            let source = format!(
                "<script>let v = $state('')</script><Screen><Preference {attrs} /></Screen>"
            );
            let error =
                compile_tree("preference-invalid", &[("index.native.perk", &source)]).unwrap_err();
            assert!(error.contains(reason), "{attrs}: {error}");
        }
    }
}
