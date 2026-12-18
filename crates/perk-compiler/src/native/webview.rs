//! The installed document fixes the policy. Outbound values may be dynamic.
//! A launch grant must come directly from a server source.

use super::{AttrValue, Diag, static_value};
use crate::expr::Expr;
use crate::parse::{Element, Load, Part};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Views {
    ids: BTreeSet<String>,
    guarded: bool,
    pub(super) sources: Vec<(String, Load)>,
    pub(super) loop_depth: usize,
}

fn identifier(s: &str) -> bool {
    s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes().all(|c| c.is_ascii_alphanumeric())
}

// Limit the authority to a common subset of native URL parsers. In
// particular avoid userinfo, Unicode conversion and shorthand IP syntax.
pub(super) fn https(s: &str, origin: bool) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    if !s.bytes().all(|c| c.is_ascii_graphic() && c != b'\\') {
        return false;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if origin && end != rest.len() {
        return false;
    }
    let host = match rest[..end].split_once(':') {
        Some((h, p))
            if p.bytes().all(|b| b.is_ascii_digit())
                && !p.starts_with('0')
                && p.parse::<u16>().is_ok() =>
        {
            h
        }
        Some(_) => return false,
        None => &rest[..end],
    };
    let dns = host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    let last = host.rsplit('.').next().unwrap_or_default();
    dns && (last.starts_with(|c: char| c.is_ascii_lowercase())
        || host.parse::<std::net::Ipv4Addr>().is_ok())
}

// Compare the entire validated authority. An explicit default port and
// an omitted one identify the same origin.
fn origin(url: &str) -> &str {
    let authority = url["https://".len()..]
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    authority.strip_suffix(":443").unwrap_or(authority)
}

fn asset(s: &str) -> bool {
    s.ends_with(".html")
        && s.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        })
}

impl Views {
    pub(super) fn check(&mut self, e: &Element, inside: &[&str]) -> Result<(), Diag> {
        let error = |reason: &str| Diag::new(e.pos, format!("invalid `<WebView>`: {reason}"));
        if self.loop_depth > 0 || inside.iter().any(|name| matches!(*name, "Scroll" | "List")) {
            return Err(error(
                "place the view outside loops and scroll containers so it owns its viewport",
            ));
        }
        let get = |name: &str| e.attrs.iter().find(|a| a.name == name);
        let literal = |name: &str| {
            get(name)
                .and_then(|a| static_value(&a.value))
                .map(|s| super::decode_entities(&s))
                .ok_or_else(|| error(&format!("provide a literal `{name}`")))
        };
        let id = literal("id")?;
        if !identifier(&id) || !self.ids.insert(id) {
            return Err(error(
                "use a unique alphanumeric id starting with a letter (maximum 64 bytes)",
            ));
        }
        let policy = literal("policy")?;
        match policy.as_str() {
            "trusted" | "restricted"
                if get("asset").is_some() || !https(&literal("src")?, false) =>
            {
                return Err(error(
                    "remote views require only an HTTPS src with a lowercase host",
                ));
            }
            "local" if get("src").is_some() || !asset(&literal("asset")?) => {
                return Err(error("local views require only a relative .html asset"));
            }
            "trusted" | "restricted" | "local" => (),
            _ => return Err(error("policy must be trusted, restricted or local")),
        }
        if get("exchange").is_some() || get("grant").is_some() {
            if policy != "trusted" {
                return Err(error("a launch grant requires a trusted remote view"));
            }
            let exchange = literal("exchange")?;
            if !https(&exchange, false)
                || exchange.contains(['?', '#'])
                || !exchange["https://".len()..].contains('/')
                || origin(&exchange) != origin(&literal("src")?)
            {
                return Err(error(
                    "exchange must be an HTTPS URL on the document origin with a path and no query or fragment",
                ));
            }
            // Only the field reference enters screens.json. Lookup must use
            // the nearest binding, even when a client source shadows a server one.
            let grant = get("grant").map(|a| &a.value);
            let direct = matches!(grant, Some(AttrValue::Parts(parts))
                if matches!(parts.as_slice(), [Part::Expr(Expr::Path { root, segs, .. })]
                    if !segs.is_empty() && self.sources.iter().rev().find(|(binding,_)| binding == root)
                        .is_some_and(|(_, load)| *load == Load::Server)));
            if !direct {
                return Err(error(
                    "grant requires a direct server DataSource field such as `grant={data.grant}`",
                ));
            }
        }
        if get("external").is_some() && !literal("external")?.split(',').all(|s| https(s, true)) {
            return Err(error(
                "external must list comma-separated HTTPS origins without paths",
            ));
        }
        if get("guard").is_some() && (policy == "restricted" || literal("guard")? != "confirm") {
            return Err(error("guard requires confirm and a scripted document"));
        }
        if get("guard").is_some() && std::mem::replace(&mut self.guarded, true) {
            return Err(error("only one WebView per screen may guard navigation"));
        }
        let mut bindings = BTreeSet::new();
        for (name, prefix) in [("send", "value-"), ("receive", "on")] {
            if get(name).is_none() {
                continue;
            }
            if policy == "restricted" {
                return Err(error("restricted documents cannot exchange messages"));
            }
            for pair in literal(name)?.split(',') {
                let (key, kind) = pair.split_once(':').unwrap_or_default();
                let binding = format!("{prefix}{key}");
                if !identifier(key)
                    || matches!(key, "ready" | "status" | "back" | "dismiss")
                    || !matches!(kind, "string" | "number" | "boolean")
                    || !bindings.insert(binding.clone())
                {
                    return Err(error(&format!(
                        "invalid {name} declaration `{pair}`. Use unique name:string, name:number or name:boolean entries without spaces. ready, status, back and dismiss are reserved"
                    )));
                }
                let Some(a) = get(&binding) else {
                    return Err(error(&format!("missing `{binding}` for {name} message")));
                };
                if matches!(a.value, AttrValue::Object { .. })
                    || matches!(a.value, AttrValue::Handler { .. }) != (name == "receive")
                {
                    return Err(error(&format!(
                        "supply an assignment handler for receive and a value for send in `{binding}`"
                    )));
                }
                if name == "send"
                    && let Some(raw) = static_value(&a.value).map(|s| super::decode_entities(&s))
                {
                    match kind {
                        "number" if !raw.parse::<f64>().is_ok_and(f64::is_finite) => {
                            return Err(error("provide a finite number"));
                        }
                        "boolean" if !matches!(raw.as_str(), "true" | "false") => {
                            return Err(error("provide true or false"));
                        }
                        _ => (),
                    }
                }
            }
        }
        for a in &e.attrs {
            if (a.name.starts_with("value-") || (a.name.starts_with("on") && a.name != "onstatus"))
                && !bindings.contains(&a.name)
            {
                return Err(error(&format!("undeclared message binding `{}`", a.name)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;

    #[test]
    fn policies_and_handlers() {
        let screen = r#"
            <script>let size = $state(12); let state = $state("");</script>
            <Screen>
              <WebView id="info" policy="restricted" src="https://example.org" />
              <WebView id="panel" policy="local" asset="panel/index.html"
                 receive="resize:number" onresize={(v) => size = v}
                 send="size:number" value-size={size} onstatus={(v) => state = v} />
              <WebView id="remote" policy="trusted" src="https://example.org:8080/path?q=text"
                guard="confirm" external="https://example.com,https://example.net" />
            </Screen>"#;
        compile_tree("webview-ok", &[("index.native.perk", screen)]).unwrap();
    }

    #[test]
    fn invalid_policies_and_messages() {
        for (attrs, message) in [
            (r#"policy="local" asset="shell.html""#, "literal `id`"),
            (r#"id="a" asset="shell.html""#, "literal `policy`"),
            (r#"id="a" policy="arbitrary""#, "policy must"),
            (r#"id="a" policy="trusted" src={v}"#, "literal `src`"),
            (
                r#"id="a" policy="trusted" src="http://example.org""#,
                "HTTPS",
            ),
            (
                r#"id="a" policy="trusted" src="https://example.org/&#92;""#,
                "HTTPS",
            ),
            (
                r#"id="a" policy="trusted" src="https://example.org@other.org""#,
                "HTTPS",
            ),
            (
                r#"id="a" policy="trusted" src="https://example.org" asset="shell.html""#,
                "only an HTTPS",
            ),
            (
                r#"id="a" policy="restricted" src="https://example.org" receive="x:string""#,
                "cannot exchange",
            ),
            (r#"id="a" policy="local" asset="../shell.html""#, "relative"),
            (
                r#"id="a" policy="local" asset="shell.html" external="https://example.org/path""#,
                "origins",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" guard="allow""#,
                "confirm",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" receive="x:object""#,
                "declaration",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" receive="dismiss:string""#,
                "reserved",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" onfoo={(t) => v = t}"#,
                "undeclared",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" value-foo="x""#,
                "undeclared",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" send="size:number" value-size="NaN""#,
                "finite",
            ),
            (
                r#"id="a" policy="local" asset="shell.html" receive="item:number""#,
                "missing `onitem`",
            ),
        ] {
            let src =
                format!("<script>let v = $state('')</script><Screen><WebView {attrs} /></Screen>");
            let err = compile_tree("webview-invalid", &[("index.native.perk", &src)]).unwrap_err();
            assert!(err.contains(message), "{attrs}: {err}");
        }
    }

    #[test]
    fn stable_identity_and_viewport() {
        let view = r#"<WebView id="panel" policy="local" asset="shell.html" />"#;
        for (body, reason) in [
            (format!("{view}{view}"), "unique"),
            (
                r#"<WebView id="a" policy="local" asset="a.html" guard="confirm" />
                <WebView id="b" policy="local" asset="b.html" guard="confirm" />"#
                    .to_owned(),
                "guard navigation",
            ),
            (format!("<Scroll>{view}</Scroll>"), "viewport"),
            (format!("{{#each items as item}}{view}{{/each}}"), "loops"),
        ] {
            let src = format!("<script>let items = $state([])</script><Screen>{body}</Screen>");
            let err = compile_tree("webview-id", &[("index.native.perk", &src)]).unwrap_err();
            assert!(err.contains(reason), "{err}");
        }
    }
}

#[cfg(test)]
mod launch_tests {
    use crate::tests::compile_tree;

    fn screen(load: &str, attrs: &str) -> String {
        format!(
            r#"
            <script>
              import {{ launch }} from "$sources";
              let draft = $state("");
            </script>
            <Screen>
              <DataSource source={{launch}} load="{load}" let:data>
                <WebView id="panel" policy="trusted" src="https://embed.example.org/document" {attrs} />
              </DataSource>
            </Screen>"#
        )
    }

    #[test]
    fn launch_requires_a_server_projection_and_literal_same_origin_exchange() {
        let valid = r#"exchange="https://embed.example.org:443/launch" grant={data.grant}"#;
        let ok = screen("server", valid);
        compile_tree("launch-ok", &[("index.native.perk", &ok)]).unwrap();
        for attrs in [
            r#"exchange="https://embed.example.org/launch""#,
            r#"grant={data.grant}"#,
            r#"exchange={data.exchange} grant={data.grant}"#,
            r#"exchange="https://embed.example.org/launch" grant="abcdefghijklmnop""#,
            r#"exchange="https://embed.example.org/launch" grant={'abcdefghijklmnop'}"#,
            r#"exchange="https://embed.example.org/launch" grant={draft}"#,
            r#"exchange="https://embed.example.org/launch" grant={data}"#,
            r#"exchange="https://embed.example.org/launch" grant={data.grant ?? draft}"#,
            r#"exchange="https://embed.example.org/launch" grant="prefix{data.grant}""#,
            r#"exchange="https://embed.example.org:444/launch" grant={data.grant}"#,
            r#"exchange="https://embed.example.org.fake/launch" grant={data.grant}"#,
            r#"exchange="http://embed.example.org/launch" grant={data.grant}"#,
            r#"exchange="https://embed.example.org/launch?extra=1" grant={data.grant}"#,
            r#"exchange="https://embed.example.org/launch&#35;fragment" grant={data.grant}"#,
        ] {
            let src = screen("server", attrs);
            let err = compile_tree("launch-invalid", &[("index.native.perk", &src)]).unwrap_err();
            assert!(
                err.contains("exchange") || err.contains("grant"),
                "{attrs}: {err}"
            );
        }
        for src in [
            screen("client", valid),
            ok.replace("trusted", "restricted"),
            ok.replace(
                r#"policy="trusted" src="https://embed.example.org/document""#,
                r#"policy="local" asset="shell.html""#,
            ),
        ] {
            let err = compile_tree("launch-invalid", &[("index.native.perk", &src)]).unwrap_err();
            assert!(err.contains("grant"), "{err}");
        }
    }
}
