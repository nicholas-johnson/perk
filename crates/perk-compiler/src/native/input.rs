//! Literal limits and destinations are fixed by the installed app. Text
//! submitted alongside a file still uses normal field expressions.
use super::{AttrValue, Diag, decode_entities, static_value};
use crate::parse::Element;
use std::collections::BTreeSet;

pub(super) fn local_action(value: &AttrValue) -> bool {
    let Some(path) = static_value(value).map(|s| decode_entities(&s)) else {
        return false;
    };
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['\\', '?', '#'])
        && !path.chars().any(|c| c.is_whitespace() || c.is_control())
        && !path.split('/').any(|segment| matches!(segment, "." | ".."))
}

fn field_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn check(e: &Element) -> Result<(), Diag> {
    let get = |name: &str| e.attrs.iter().find(|a| a.name == name).map(|a| &a.value);
    let error = |reason: &str| Diag::new(e.pos, format!("invalid `<{}>`: {reason}", e.tag));
    let literal = |name| {
        get(name)
            .and_then(static_value)
            .map(|s| decode_entities(&s))
            .ok_or_else(|| error(&format!("provide a literal `{name}`")))
    };
    if e.tag == "TextField" {
        if let Some(mode) = get("multiline") {
            if !matches!(mode, AttrValue::Bare)
                || (get("kind").is_some() && literal("kind")? != "text")
            {
                return Err(error("use bare `multiline` with a plain text field"));
            }
            if get("rows").is_some()
                && !literal("rows")?
                    .parse::<u32>()
                    .is_ok_and(|n| (2..=20).contains(&n))
            {
                return Err(error("rows must be between 2 and 20"));
            }
        } else if get("rows").is_some() {
            return Err(error("rows requires multiline"));
        }
        return Ok(());
    }
    if get("label")
        .is_none_or(|a| static_value(a).is_some_and(|s| decode_entities(&s).trim().is_empty()))
    {
        return Err(error("provide a label for the file picker"));
    }
    let staged = get("file").is_some();
    if get("collection").is_some() {
        if get("action").is_some() || get("stream").is_some() || get("fields").is_some() || staged {
            return Err(error("use collection for durable local capture, action for direct upload, or bind:file to keep the selection"));
        }
    } else if staged {
        if get("action").is_some() || get("stream").is_some() || get("fields").is_some() {
            return Err(error("bind:file keeps the selection on this screen; upload it later with $upload"));
        }
    } else if !get("action").is_some_and(local_action) {
        return Err(error("action must be a literal path on this server"));
    }
    if get("accept").is_some() && !matches!(literal("accept")?.as_str(), "*/*" | "image/*") {
        return Err(error("accept must be */* or image/*"));
    }
    let streaming = matches!(get("stream"), Some(AttrValue::Bare));
    if !streaming && (get("stream").is_some() || get("onprogress").is_some()) {
        return Err(error("use bare stream for streaming uploads and progress"));
    }
    let cap = if streaming { 268435456 } else { 16777216 };
    if get("maxBytes").is_some()
        && !literal("maxBytes")?
            .parse::<u32>()
            .is_ok_and(|n| (1..=cap).contains(&n))
    {
        return Err(error(&format!("maxBytes must be between 1 and {cap}")));
    }
    let name = literal("name")?;
    let mut names = BTreeSet::from([name.as_str()]);
    if !field_name(&name) {
        return Err(error("use an ASCII identifier for the file field name"));
    }
    if let Some(AttrValue::Object { entries }) = get("fields") {
        for (field, _) in entries {
            if !field_name(field) || !names.insert(field.as_str()) {
                return Err(error("use distinct ASCII identifiers for multipart fields"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;

    #[test]
    fn invalid_editor_and_upload_attributes() {
        for (widget, reason) in [
            (r#"TextField rows="4""#, "requires multiline"),
            (r#"TextField multiline rows="1""#, "between 2 and 20"),
            (r#"TextField multiline kind="password""#, "plain text"),
            (r#"FilePicker name="file" action="/post""#, "label"),
            (
                r#"FilePicker label="Add" name="photo" action={draft}"#,
                "literal path",
            ),
            (
                r#"FilePicker label="Add" name="photo" action="/post" fields={{photo:draft}}"#,
                "distinct",
            ),
            (
                r#"FilePicker label="Add" name="file" action="/post" accept="audio/*""#,
                "accept",
            ),
            (
                r#"FilePicker label="Add" name="file" action="/post" maxBytes="0""#,
                "maxBytes",
            ),
            (
                r#"FilePicker label="Add" name="file" action="/post" maxBytes="16777217""#,
                "maxBytes",
            ),
            (
                r#"FilePicker label="Add" name="a&#10;b" action="/post""#,
                "identifier",
            ),
            (
                r#"FilePicker label="Add" name="file" bind:file={draft} action="/post""#,
                "bind:file",
            ),
        ] {
            let source =
                format!("<script>let draft = $state('')</script><Screen><{widget} /></Screen>");
            let error =
                compile_tree("input-invalid", &[("index.native.perk", &source)]).unwrap_err();
            assert!(error.contains(reason), "{widget}: {error}");
        }
        let source = r#"<script>
            let draft = $state("")
            async function send(){ const reply = await $upload("/store", draft, { kind: "cover" }, "id:string") }
        </script>
        <Screen>
          <PhotoPicker label="Photos" name="image" bind:file={draft} accept="image/*" maxBytes="15728640" />
          {#if draft}<Image src={draft} alt="Selected image" />{/if}
        </Screen>"#;
        let tree = compile_tree("staged-upload", &[("index.native.perk", source)]).unwrap();
        assert!(tree.screens.contains(r#""effect":"upload""#), "{}", tree.screens);
        assert!(tree.screens.contains(r#""file""#), "{}", tree.screens);
        for call in [
            r#"await $upload("/store", draft)"#,
            r#"await $upload("/store", draft, "id:string")"#,
            r#"await $upload("/store", draft, { kind: "cover" })"#,
        ] {
            let source = format!(
                "<script>let draft = $state(\"\")\nasync function send(){{ const reply = {call} }}</script><Screen><PhotoPicker label=\"Photos\" name=\"image\" bind:file={{draft}} /></Screen>"
            );
            compile_tree("staged-upload-args", &[("index.native.perk", &source)]).unwrap();
        }
        let bad = r#"<script>let draft = $state("")
            async function send(){ await $upload("//store", draft) }</script>
            <Screen><PhotoPicker label="Photos" name="image" bind:file={draft} /></Screen>"#;
        let error = compile_tree("staged-upload-bad", &[("index.native.perk", bad)]).unwrap_err();
        assert!(error.contains("invalid native operation target"), "{error}");
    }
}
