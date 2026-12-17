//! Compiler probes for explicit browser test builds. Both renderers use the
//! same point IDs, even if a branch has never appeared in the browser.
use crate::route::Span;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(crate) struct Point {
    pub route: String,
    pub kind: String,
    pub file: String,
    pub line: usize,
    pub label: String,
}

#[derive(Default)]
pub(crate) struct Probes {
    pub route: String,
    pub points: BTreeMap<String, (usize, String, String)>,
}

impl Probes {
    pub fn attribute(&self, keys: &[String]) -> String {
        let prefix = crate::hash(&self.route);
        let ids = keys
            .iter()
            .map(|key| format!("{prefix}:handlers:{key}"))
            .collect::<Vec<_>>();
        format!(" data-perk-probes=\"{}\"", ids.join(" "))
    }

    pub fn add(&mut self, kind: &str, key: &str, pos: usize, label: &str) -> String {
        let id = format!("{}:{kind}:{key}", crate::hash(&self.route));
        self.points
            .insert(id.clone(), (pos, kind.into(), label.into()));
        id
    }

    pub fn manifest(self, spans: &[Span], page: &str, dest: &mut BTreeMap<String, Point>) {
        for (id, (pos, kind, label)) in self.points {
            let span = spans
                .iter()
                .find(|s| pos >= s.base && pos < s.base + s.src.len());
            let (file, line) = if kind == "components" {
                (label.clone(), 1)
            } else if kind != "routes"
                && pos != usize::MAX
                && let Some(s) = span
            {
                (
                    s.display.clone(),
                    1 + s.src.as_bytes()[..pos - s.base]
                        .iter()
                        .filter(|&&b| b == b'\n')
                        .count(),
                )
            } else {
                (format!("src/routes/{page}"), 1)
            };
            let label = if kind == "branches"
                && let Some(s) = span
            {
                let tail = s.src.get(pos - s.base..).unwrap_or("");
                let condition = tail.split('}').next().unwrap_or("").trim();
                if condition.starts_with(":else") {
                    condition[1..].to_string()
                } else if label == "if" && tail.contains('}') {
                    format!("if {condition}")
                } else {
                    label
                }
            } else {
                label
            };
            dest.insert(
                id,
                Point {
                    route: self.route.clone(),
                    kind,
                    file,
                    line,
                    label,
                },
            );
        }
    }
}

/// Component inlining erases the call site before code generation. Keep
/// zero-width boundaries in the test tree so conditionals and repeated
/// instances can still be traced back to a component.
pub(crate) fn enabled() -> bool {
    std::env::var("PERK_TEST").as_deref() == Ok("1")
        && std::env::var("PROFILE").as_deref() == Ok("debug")
}

pub(crate) fn component_marker(
    text: &str,
    probes: &mut Option<Probes>,
    out: &mut String,
    js: bool,
) -> bool {
    let Some(file) = text.strip_prefix("\0perk-test-component:") else {
        return false;
    };
    let Some(probes) = probes else { return true };
    let marker = if file.is_empty() {
        "<!--/pt-component-->".to_string()
    } else {
        let id = probes.add("components", &crate::hash(file), usize::MAX, file);
        if js {
            emit(out, &id, true);
        }
        format!("<!--pt:{id}-->")
    };
    if js {
        out.push_str(&format!("h += {marker:?};\n"));
    } else {
        out.push_str(&format!("out.push_str({marker:?});\n"));
    }
    true
}

pub(crate) fn emit(out: &mut String, id: &str, js: bool) {
    if js {
        out.push_str(&format!("globalThis.__perkHit?.('{id}');\n"));
    } else {
        out.push_str(&format!("out.push_str(\"<!--pt:{id}-->\");\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, codegen, parse};

    #[test]
    fn test_and_normal_builds_are_separate() {
        let src = r#"<script>let on = $state(false);</script>
<button onclick={() => on = !on}>Toggle</button>
{#if on}yes
{:else}no{/if}"#;
        let page = parse::parse(src).unwrap();
        let opts = Options {
            state_type: "crate::State",
            sources_module: "crate::sources",
        };
        let normal = codegen::generate(&page, &opts).unwrap();
        assert!(normal.probes.is_none());
        assert!(!normal.rust.contains("<!--pt:"));
        assert!(!normal.js.unwrap().contains("__perkHit"));
        let test = codegen::generate_probed(
            &page,
            &opts,
            &[],
            None,
            &Default::default(),
            Some("/"),
            None,
        )
        .unwrap();
        let mut points = BTreeMap::new();
        test.probes.unwrap().manifest(
            &[Span {
                base: 0,
                src: src.into(),
                display: "src/routes/index.perk".into(),
            }],
            "index.perk",
            &mut points,
        );
        let js = test.js.unwrap();
        assert_eq!(points.len(), 5);
        for (id, point) in points {
            if point.kind != "handlers" && point.kind != "state" {
                assert!(test.rust.contains(&id));
            }
            if point.kind != "routes" {
                assert!(js.contains(&id));
            }
            if point.kind == "branches" {
                assert_eq!(point.line, if point.label == "else" { 4 } else { 3 });
            }
            if point.kind == "handlers" {
                assert_eq!(point.line, 2);
            }
        }
    }
}
