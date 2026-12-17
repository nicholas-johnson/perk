use super::Diagnostic;
use crate::parse::{AttrValue, Element, Node};
use std::{collections::BTreeSet, path::Path};

fn literal<'a>(element: &'a Element, key: &str) -> Option<&'a str> {
    element.attrs.iter().find_map(|a| match &a.value {
        AttrValue::Static(s) if a.name == key => Some(s.as_str()),
        _ => None,
    })
}
pub(super) fn visit(nodes: &[Node], wrapped: bool, f: &mut impl FnMut(&Element, bool)) {
    for node in nodes {
        match node {
            Node::Element(e) => {
                f(e, wrapped);
                visit(&e.children, wrapped || e.tag == "label", f)
            }
            Node::Source { body, views, .. } => {
                visit(body, wrapped, f);
                for extra in [views.pending.as_ref(), views.failure.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    visit(extra, wrapped, f)
                }
            }
            Node::Each { body, .. } | Node::Use { children: body, .. } => visit(body, wrapped, f),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    visit(body, wrapped, f)
                }
                if let Some(body) = els {
                    visit(body, wrapped, f)
                }
            }
            _ => {}
        }
    }
}
pub(super) fn check(path: &Path, src: &str, nodes: &[Node]) -> Vec<Diagnostic> {
    let mut labels = BTreeSet::new();
    visit(nodes, false, &mut |e, _| {
        if e.tag == "label"
            && let Some(id) = literal(e, "for")
        {
            labels.insert(id.to_owned());
        }
    });
    let mut out = vec![];
    visit(nodes, false, &mut |e, wrapped| {
        // A statically hidden element is absent from the accessibility tree.
        // A bound hidden attribute can become false after an update.
        if e.attrs.iter().any(|a| {
            a.name == "hidden" && matches!(a.value, AttrValue::Bare | AttrValue::Static(_))
        }) {
            return;
        }
        let has = |key: &str| e.attrs.iter().any(|a| a.name == key);
        let named = |key: &str| has(key) && literal(e, key).is_none_or(|s| !s.trim().is_empty());
        let tag = e.tag.as_str();
        let mut warn = |msg: &str, help: &str| {
            out.push(Diagnostic::at(
                path,
                src,
                e.pos + 1,
                "warning",
                &crate::Diag::new(e.pos, msg).help(help),
            ))
        };
        match tag {
            "img" | "Image" if !has("alt") => warn(
                "Image is missing alternative text",
                "Supply alt text or use alt=\"\" for decoration.",
            ),
            "TextField" | "FilePicker" if !named("label") => warn(
                "Native control has no label",
                "Add a label attribute for assistive technology.",
            ),
            "input" | "textarea" | "select"
                if !wrapped
                    && !named("aria-label")
                    && !named("aria-labelledby")
                    && !literal(e, "id").is_some_and(|id| labels.contains(id))
                    && !(tag == "input"
                        && matches!(
                            literal(e, "type"),
                            Some("hidden" | "button" | "submit" | "reset" | "image")
                        )) =>
            {
                warn(
                    "Form control has no label",
                    "Wrap the control in a label or use a matching for and id.",
                )
            }
            "button" | "Button"
                if !named("label")
                    && !named("aria-label")
                    && !named("aria-labelledby")
                    && e.children
                        .iter()
                        .all(|n| matches!(n,Node::Text(t) if t.trim().is_empty())) =>
            {
                warn(
                    "Button has no accessible name",
                    "Add visible text or an accessible label.",
                )
            }
            _ => {}
        }
        if has("onclick")
            && !crate::native::is_widget(tag)
            && !matches!(
                tag,
                "button" | "input" | "select" | "textarea" | "summary" | "label"
            )
            && !(tag == "a" && has("href"))
            && !(has("tabindex") && (has("onkeydown") || has("onkeyup")))
        {
            warn(
                "Click handler has no keyboard equivalent",
                "Use a button or make the element focusable and handle keyboard input.",
            )
        }
    });
    out
}
