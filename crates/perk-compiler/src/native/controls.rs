//! Built-in control contracts. Only check values known to the compiler.
//! Resolver fields, current rows and computed expressions remain dynamic.
use super::{AttrValue, Diag, Expr, NativeType, Part, input, static_value};
use crate::parse::Element;

pub(super) fn presentation(tag: &str) -> bool {
    matches!(
        tag,
        "Alert" | "Confirm" | "Sheet" | "Dialog" | "Toast" | "Snackbar" | "Disclosure" | "SplitView"
    )
}

pub(super) fn input_type(tag: &str) -> Option<NativeType> {
    match tag {
        "Toggle" | "Checkbox" => Some(NativeType::Boolean),
        "Slider" | "Stepper" => Some(NativeType::Number),
        "SearchField" | "Picker" | "RadioGroup" | "SegmentedControl" | "DatePicker"
        | "TimePicker" => Some(NativeType::String),
        _ if presentation(tag) => Some(NativeType::Boolean),
        _ => None,
    }
}

fn known(value: &AttrValue, state: &[(String, Expr)]) -> Option<Expr> {
    match value {
        AttrValue::Static(s) => Some(Expr::Str(super::decode_entities(s))),
        AttrValue::Bare => Some(Expr::Bool(true)),
        AttrValue::Parts(parts) => match parts.as_slice() {
            [Part::Expr(Expr::Path { root, segs, .. })] if segs.is_empty() => state
                .iter()
                .find(|(n, _)| n == root)
                .map(|(_, v)| v.clone()),
            [Part::Expr(e @ (Expr::Bool(_) | Expr::Num(_) | Expr::Str(_) | Expr::Null))] => {
                Some(e.clone())
            }
            _ => None,
        },
        _ => None,
    }
}

fn valid_date(s: &str) -> bool {
    let mut fields = s.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    if y.len() != 4
        || m.len() != 2
        || d.len() != 2
        || !s.bytes().all(|c| c.is_ascii_digit() || c == b'-')
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>())
    else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    year > 0 && (1..=days).contains(&day)
}

fn valid_time(s: &str) -> bool {
    s.split_once(':').is_some_and(|(h, m)| {
        [h, m]
            .iter()
            .all(|s| s.len() == 2 && s.bytes().all(|c| c.is_ascii_digit()))
            && h < "24"
            && m < "60"
    })
}

pub(super) fn check(e: &Element, state: &[(String, Expr)], inside: &[&str]) -> Result<(), Diag> {
    let tag = e.tag.as_str();
    let get = |key: &str| e.attrs.iter().find(|a| a.name == key).map(|a| &a.value);
    let has = |key: &str| get(key).is_some();
    let error = |reason: &str| Diag::new(e.pos, format!("invalid `<{tag}>`: {reason}"));
    let require = |key: &str| {
        get(key)
            .filter(|a| {
                static_value(a).is_none_or(|s| !super::decode_entities(&s).trim().is_empty())
            })
            .ok_or_else(|| error(&format!("provide `{key}`")))
    };
    let number = |key: &str| -> Result<Option<f64>, Diag> {
        let attr = require(key)?;
        let Some(v) = known(attr, state) else {
            return Ok(None);
        };
        match v {
            Expr::Num(n) if n.is_finite() => Ok(Some(n)),
            Expr::Str(s)
                if matches!(attr, AttrValue::Static(_))
                    && s.parse::<f64>().is_ok_and(f64::is_finite) =>
            {
                Ok(s.parse().ok())
            }
            _ => Err(error(&format!("`{key}` must be a number"))),
        }
    };
    for flag in ["horizontal", "readonly", "disabled"] {
        if tag == "Button" { continue; }
        if let Some(attr) = get(flag)
            && let Some(value) = known(attr, state)
            && !matches!(value, Expr::Bool(_))
        {
            return Err(error(&format!("`{flag}` needs a boolean value")));
        }
    }
    if let Some(ty) = input_type(tag) {
        let property = if presentation(tag) { "open" } else { "value" };
        let attr = require(property)?;
        if let Some(v) = known(attr, state) {
            match (&v, &ty) {
                (Expr::Bool(_), NativeType::Boolean) | (Expr::Num(_), NativeType::Number) => {}
                (Expr::Str(s), NativeType::String) => match tag {
                    "TimePicker" if !valid_time(s) => return Err(error("use HH:mm local time")),
                    "DatePicker" if !valid_date(s) => {
                        return Err(error("use a valid YYYY-MM-DD date"));
                    }
                    _ => {}
                },
                _ => return Err(error(&format!("`{property}` needs a {} value", ty.tag()))),
            }
        }
        if !presentation(tag) || tag == "Disclosure" {
            require("label")?;
        }
        if !has("oninput") && !has("action") && !has("readonly") && !has("disabled") {
            return Err(error(&format!(
                "use `bind:{property}` or provide `oninput`"
            )));
        }
    }
    match tag {
        "Toggle" | "Checkbox" => {
            if has("fields") && !has("action") {
                return Err(error("fields require action"));
            }
            if let Some(action) = get("action") {
                if !input::local_action(action) {
                    return Err(error("action must be a literal path on this server"));
                }
                if has("oninput") {
                    return Err(error("choose action or oninput, not both"));
                }
            }
        }
        "Picker" | "SegmentedControl" | "RadioGroup" => {
            let attr = require("options")?;
            if let Some(v) = known(attr, state) {
                let mut seen = std::collections::BTreeSet::new();
                if !matches!(&v,Expr::List(items) if !items.is_empty() && items.iter().all(|item| matches!(item,Expr::Str(s) if !s.trim().is_empty() && seen.insert(s))))
                {
                    return Err(error("options must be a nonempty list of distinct strings"));
                }
                if let Some(labels)=get("labels").and_then(|a|known(a,state))
                    && !matches!(labels,Expr::List(ref l) if l.len()==seen.len() && l.iter().all(|e|matches!(e,Expr::Str(_)))) {
                    return Err(error("provide one label for every option"))
                }
                if let Some(Expr::Str(value)) = known(require("value")?, state)
                    && !seen.contains(&value)
                {
                    return Err(error("value must be one of the options"));
                }
            }
        }
        "Stepper" | "Slider" => {
            let min = number("min")?;
            let max = number("max")?;
            let step = if has("step") {
                number("step")?
            } else {
                Some(1.)
            };
            if step.is_some_and(|n| n <= 0.) {
                return Err(error("step must be positive"));
            }
            if let (Some(lo), Some(hi)) = (min, max) {
                if lo >= hi {
                    return Err(error("min must be less than max"));
                }
                if number("value")?.is_some_and(|n| n < lo || n > hi) {
                    return Err(error("value is outside the bounds"));
                }
            }
        }
        "Progress" => {
            if number("value")?.is_some_and(|n| !(0.0..=1.0).contains(&n)) {
                return Err(error("value must be between zero and one"));
            }
        }
        "Grid" => {
            if has("minColumnWidth") {
                if has("columns") {
                    return Err(error("choose columns or minColumnWidth"));
                }
                if number("minColumnWidth")?.is_some_and(|n| n <= 0.0) {
                    return Err(error("minColumnWidth must be positive"));
                }
            } else if number("columns")?.is_some_and(|n| n.fract() != 0. || !(1.0..=64.0).contains(&n)) {
                return Err(error("columns must be an integer from 1 to 64"));
            }
        }
        "Alert" | "Confirm" => {
            require("title")?;
            require("message")?;
        }
        "Toast" | "Snackbar" => {
            require("message")?;
        }
        "ToolbarItem" if inside.last() != Some(&"Toolbar") => {
            return Err(error("place ToolbarItem inside Toolbar"));
        }
        "Menu" => {
            require("label")?;
        }
        "SwipeAction" => {
            require("label")?;
            require("onclick")?;
        }
        "Icon" => {
            require("name")?;
            require("label")?;
        }
        "Avatar" => {
            require("src")?;
            require("alt")?;
        }
        "Canvas" => {
            require("label")?;
            require("commands")?;
        }
        "RichText" => {
            require("value")?;
        }
        "Chart" => {
            require("label")?;
            let values = require("values")?;
            if let Some(v) = known(values, state)
                && !matches!(&v, Expr::List(items) if items.iter().all(|item| matches!(item, Expr::Num(n) if n.is_finite())))
            {
                return Err(error("values must be a list of numbers"));
            }
            if let Some(kind) = get("kind").and_then(static_value)
                && !matches!(kind.as_str(), "bars" | "line" | "heat")
            {
                return Err(error("kind is bars, line or heat"));
            }
            if let Some(labels) = get("labels") {
                if let Some(v) = known(labels, state)
                    && !matches!(&v, Expr::List(items) if items.iter().all(|item| matches!(item, Expr::Str(_))))
                {
                    return Err(error("labels must be a list of strings"));
                }
                if let (Some(Expr::List(series)), Some(Expr::List(names))) =
                    (known(values, state), known(labels, state))
                    && series.len() != names.len()
                {
                    return Err(error("provide one label for every value"));
                }
            }
        }
        "Map" => {
            require("label")?;
            require("attribution")?;
            let url=static_value(require("tiles")?).unwrap_or_default();
            if !super::webview::https(&url,false) || url.contains(['?','#']) {
                return Err(error("provide an HTTPS tile base URL"))
            }
            for (k,min,max) in [("latitude",-85.,85.),("longitude",-180.,180.),("zoom",1.,19.)]{
                if (k!="zoom"||has(k)) && number(k)?.is_some_and(|v|v<min||v>max){return Err(error("invalid map coordinates or zoom"))}
            }
        }
        "Download" | "Purchase" | "RestorePurchases" => {
            require("label")?;
            let key = if tag == "Download" { "src" } else { "action" };
            let path = require(key)?;
            if (tag != "Download" || static_value(path).is_some()) && (!input::local_action(path)
                || static_value(path).is_none_or(|s| super::decode_entities(&s).contains('%')))
            {
                return Err(error(&format!("{key} needs a literal path on this server without query, fragment or escapes")));
            }
            if tag == "Download" {
                if has("maxBytes") && !get("maxBytes").and_then(static_value)
                    .and_then(|s| s.parse::<u32>().ok()).is_some_and(|n| (1..=268435456).contains(&n))
                {
                    return Err(error("use a literal maxBytes between 1 and 268435456"));
                }
            } else if !static_value(require("product")?).is_some_and(|id| {
                (1..=255).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            }) {
                return Err(error("use a literal product identifier containing letters, digits, dots, underscores or hyphens"));
            }
        }
        "Audio" | "Video" => {
            if tag == "Audio" && has("seek") && number("seek")?.is_some_and(|n| n < 0.0) {
                return Err(error("seek must be nonnegative seconds"));
            }
            require("label")?;
            if let Some(url) = static_value(require("src")?)
                && !super::webview::https(&super::decode_entities(&url), false) {
                return Err(error("src needs a literal HTTPS URL"));
            }
        }
        "Camera" | "PhotoPicker" => {
            input::check(e)?;
            if has("accept") && get("accept").and_then(static_value).as_deref() != Some("image/*") {
                return Err(error("only image/* is supported"));
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;

    #[test]
    fn controls_emit_typed_edits_and_preserve_action_fields() {
        let page = r#"<script>
        let checked = $state(false);
        let count = $state(2);
        let method = $state("post");
        let choices = $state(["post", "pickup"]);
        let day = $state("2028-02-29");
        let time = $state("15:45");
        let query = $state("");
        let shown = $state(true);
        let series = $state([3, 5]);
        let days = $state(["Sat", "Sun"]);
        </script>
        <Screen>
          <Checkbox label="Toggle" action="/edit" fields={{id: count}} value={checked} />
          <Toggle label="On" bind:value={checked} />
          <Picker label="Delivery" options={choices} bind:value={method} />
          <SegmentedControl label="Method" options={choices} bind:value={method} />
          <RadioGroup label="Send by" options={choices} bind:value={method} />
          <Stepper label="Count" min={1} max={12} bind:value={count} />
          <Slider label="Quantity" min="1" max="12" step="1" bind:value={count} />
          <DatePicker label="Date" bind:value={day} />
          <TimePicker label="Time" bind:value={time} />
          <Toolbar><ToolbarItem><SearchField label="Find" bind:value={query} onsubmit={() => shown = true} /></ToolbarItem></Toolbar>
          <Sheet bind:open={shown}><Badge>New</Badge></Sheet>
          <Confirm title="Send" message="Send now?" bind:open={shown} onconfirm={() => checked = true} />
          <PhotoPicker name="photo" label="Choose" action="/upload" />
          <Camera name="photo" label="Take" action="/upload" />
          <Chart values={series} labels={days} label="Distance" kind="bars" />
        </Screen>"#;
        let tree = compile_tree("controls-typed", &[("index.native.perk", page)]).unwrap();
        assert!(tree.js.is_empty());
        let screen = tree.screens;
        for (kind, n) in [("boolean", 3), ("number", 2), ("string", 6)] {
            assert_eq!(
                screen.matches(&format!(r#""inputType":"{kind}""#)).count(),
                n,
                "{screen}"
            );
        }
        assert!(
            screen.contains(r#""fields":[{"name":"id","value":{"path":["count"]}}]"#),
            "{screen}"
        );
        assert!(screen.contains(r#""open":{"path":["shown"]}"#));
    }

    #[test]
    fn audio_events_use_numeric_seconds_and_fraction() {
        let page = r#"<script>
            let target = $state(1);
            let value = $state(0);
            let status = $state("");
        </script><Screen>
            <Audio label="Track" src="https://example.org/song.mp3" seek={target}
                onstatus={(s) => status = s} onplay={() => status = "play"}
                onpause={() => status = "pause"} onended={() => status = "end"}
                onerror={() => status = "error"} ontimeupdate={(n) => value = n}
                onprogress={(n) => value = n} ondurationchange={(n) => value = n}
                onseeked={(n) => value = n} />
        </Screen>"#;
        let screen = compile_tree("audio-events", &[("index.native.perk", page)]).unwrap().screens;
        assert!(screen.contains(r#""seek":{"path":["target"]}"#));
        assert_eq!(screen.matches(r#""inputType":"number""#).count(), 4);
        for event in ["status", "play", "pause", "ended", "error", "timeupdate", "progress", "durationchange", "seeked"] {
            assert!(screen.contains(&format!(r#""{event}":{{"#)), "{screen}");
        }
    }

    #[test]
    fn invalid_contracts_do_not_reach_the_platform() {
        for (widget, reason) in [
            (r#"Toggle label="On" bind:value={text}"#, "boolean"),
            (
                r#"Stepper label="Number" min="2" max="2" bind:value={n}"#,
                "less than",
            ),
            (
                r#"Slider label="Range" min="0" max="4" step={0} bind:value={n}"#,
                "positive",
            ),
            (r#"Progress value={2}"#, "zero and one"),
            (r#"Chart label="Opens""#, "provide `values`"),
            (r#"Chart values={series} label="Opens" kind="pie""#, "`bars`, `line` or `heat`"),
            (r#"Chart values={options} label="Opens""#, "list of numbers"),
            (
                r#"Picker label="Option" options={options} bind:value={text}"#,
                "distinct strings",
            ),
            (
                r#"Checkbox label="Check" bind:value={open} action="/test""#,
                "choose action",
            ),
            (
                r#"Checkbox label="Check" value={open} action="//foreign""#,
                "path on this server",
            ),
            (
                r#"Sheet bind:open={open} oninput={(v) => open = v}"#,
                "already sets",
            ),
            (
                r#"Alert title="Info" message="Hi" bind:open={text}"#,
                "boolean",
            ),
            (r#"DatePicker label="Date" bind:value={day}"#, "YYYY-MM-DD"),
            (r#"TimePicker label="Time" bind:value={time}"#, "HH:mm"),
            (r#"Grid columns={0}"#, "integer"),
            (r#"Grid minColumnWidth={0}"#, "positive"),
            (r#"Grid columns={2} minColumnWidth={120}"#, "choose"),
            ("Sidebar", "belongs inside"),
            ("SplitView", "followed by"),
            ("ToolbarItem", "inside Toolbar"),
            (
                r#"Camera label="Photo" name="photo" action="/upload" accept="*/*""#,
                "image/*",
            ),
            (r#"Audio label="Track" src="http://example.org/song""#, "HTTPS"),
            (r#"Audio label="Track" src="https://example.org/song" seek="-1""#, "nonnegative"),
            (r#"Audio label="Track" src="https://example.org/song" seek={text}"#, "number"),
            (r#"Audio label="Track" src="https://example.org/song" onplay={(v) => text = v}"#, "passes no value"),
            (r#"Video label="Demo" src="file:///tmp/demo""#, "HTTPS"),
            (
                r#"SwipeAction label="Delete" onclick={(v) => text = v}"#,
                "passes no value",
            ),
        ] {
            let page = format!(
                r#"<script>
            let n = $state(2);
            let text = $state("A");
            let open = $state(false);
            let options = $state(["A", "A"]);
            let series = $state([3, 5]);
            let day = $state("2027-02-29");
            let time = $state("24:00");
            </script><Screen><{widget} /></Screen>"#
            );
            let err =
                compile_tree("controls-invalid", &[("index.native.perk", &page)]).unwrap_err();
            assert!(err.contains(reason), "{widget}: {err}");
        }
    }
}

#[cfg(test)]
mod delivery_tests {
    use crate::tests::compile_tree;

    #[test]
    fn download_and_store_are_native_only_and_validate_destinations() {
        let src = r#"<script>let status=$state(""); let progress=$state(0);</script>
            <Screen>
              <Download label="Read" src="/read" maxBytes="5000" onprogress={(n) => progress = n} />
              <Purchase label="Buy" product="guide.full" action="/grant" onstatus={(s) => status = s}/>
              <RestorePurchases label="Restore" product="guide.full" action="/grant" />
            </Screen>"#;
        let built = compile_tree("native-delivery", &[("index.native.perk",src)]).unwrap();
        assert!(built.js.is_empty());
        assert!(built.screens.contains(r#""inputType":"number""#));
        let dynamic = src.replace("src=\"/read\"","src={status}");
        compile_tree("runtime-download", &[("index.native.perk",&dynamic)]).unwrap();
        for (n, invalid) in [
            src.replace("/read","//example.org/read"),
            src.replace("/read","/a/../b"),
            src.replace("/read","/%2e%2e/read"),
            src.replace("5000","0"),
            src.replace("guide.full",""),
            src.replace("guide.full","bad product"),
            src.replace("/grant","https://example.org/buy"),

        ].into_iter().enumerate() {
            assert!(compile_tree(&format!("bad-delivery-{n}"), &[("index.native.perk",&invalid)]).is_err(),"{invalid}");
        }
    }
}
