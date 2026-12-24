//! A late section is server-only. Its future owns everything needed to render
//! the fragment, and the HTTP body controls the lifetime of the future.
use super::*;

fn check_fragment(nodes: &[Node]) -> Result<(), Diag> {
    for n in nodes {
        match n {
            Node::Element(e) => {
                if matches!(
                    e.tag.as_str(),
                    "head" | "title" | "html" | "body" | "script" | "form"
                ) || e
                    .attrs
                    .iter()
                    .any(|a| matches!(a.value, AttrValue::Handler { .. }) || a.name.contains(':'))
                {
                    return Err(Diag::new(
                        e.pos,
                        "a streamed section only supports server-rendered body markup",
                    ));
                }
                check_fragment(&e.children)?;
            }
            Node::Source { pos, .. } => {
                return Err(Diag::new(
                    *pos,
                    "a streamed section cannot contain another data source",
                ));
            }
            Node::If { branches, els, .. } => {
                for (_, branch) in branches {
                    check_fragment(branch)?;
                }
                if let Some(nodes) = els {
                    check_fragment(nodes)?;
                }
            }
            Node::Each { body, .. } => check_fragment(body)?,
            _ => {}
        }
    }
    Ok(())
}

// Parallel fragments are parsed inside a div at the end of the body before
// being moved. The original slot and the transport must both accept flow
// content. A row or option parsed without its table or select would be lost.
pub(super) fn validate_parallel(nodes: &[Node]) -> Result<(), Diag> {
    // The surrounding context restricts an entire subtree. A table or list
    // instead limits its immediate children, so slots inside cells are fine.
    const BLOCKED: &[&str] = &[
        "form",
        "template",
        "svg",
        "math",
        "textarea",
        "select",
        "option",
        "title",
        "noscript",
        "iframe",
        "script",
        "style",
        "xmp",
        "plaintext",
    ];
    const RESTRICTED_PARENT: &[&str] = &[
        "table", "tr", "thead", "tbody", "tfoot", "colgroup", "ul", "ol", "dl", "picture", "p",
    ];
    const REQUIRES_CONTAINER: &[&str] = &[
        "tr", "th", "td", "thead", "tbody", "tfoot", "caption", "colgroup", "col", "option",
        "optgroup", "li", "dt", "dd",
    ];
    const DOCUMENT_TAGS: &[&str] = &[
        "base",
        "meta",
        "link",
        "script",
        "style",
        "title",
        "form",
        "head",
        "body",
        "html",
        "plaintext",
    ];

    fn visit(
        nodes: &[Node],
        blocked: bool,
        parent: &str,
        fragment: Option<usize>,
    ) -> Result<(), Diag> {
        for node in nodes {
            match node {
                Node::Source {
                    views, pos, body, ..
                } if views.parallel => {
                    if blocked || RESTRICTED_PARENT.contains(&parent) {
                        return Err(Diag::new(*pos, "parallel streaming needs a container for flow content")
                            .help("place the section in a main, section or div and stream the entire table or list"));
                    }
                    visit(body, false, "", Some(*pos))?;
                    if let Some(fallback) = &views.failure {
                        visit(fallback, false, "", Some(*pos))?;
                    }
                }
                Node::Source { body, .. } | Node::Each { body, .. } => {
                    visit(body, blocked, parent, fragment)?
                }
                Node::If { branches, els, .. } => {
                    for (_, body) in branches {
                        visit(body, blocked, parent, fragment)?;
                    }
                    if let Some(body) = els {
                        visit(body, blocked, parent, fragment)?;
                    }
                }
                Node::Element(e) => {
                    let tag = e.tag.to_ascii_lowercase();
                    if tag == "perk-arrived"
                        || e.attrs.iter().any(|a| {
                            a.name.eq_ignore_ascii_case("data-perk-slot")
                                || a.name.eq_ignore_ascii_case("data-perk-chunk")
                        })
                    {
                        return Err(Diag::new(
                            e.pos,
                            "this marker is reserved for parallel streaming",
                        ));
                    }
                    if fragment.is_some() {
                        if parent.is_empty() && REQUIRES_CONTAINER.contains(&tag.as_str()) {
                            return Err(Diag::new(
                                e.pos,
                                "include the containing table, list or select in the parallel section",
                            ));
                        }
                        if DOCUMENT_TAGS.contains(&tag.as_str())
                            || e.attrs
                                .iter()
                                .any(|a| a.name.to_ascii_lowercase().starts_with("on"))
                        {
                            return Err(Diag::new(
                                e.pos,
                                "parallel sections require self-contained body content",
                            ));
                        }
                    }
                    visit(
                        &e.children,
                        blocked || BLOCKED.contains(&tag.as_str()),
                        &tag,
                        fragment,
                    )?;
                }
                Node::Expr { raw: true, .. } | Node::Html(_) => {
                    let Some(pos) = fragment else { continue };
                    return Err(
                        Diag::new(pos, "raw HTML can break a parallel section's boundary")
                            .help("use escaped expressions or ordered streaming for trusted HTML"),
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }
    visit(nodes, false, "", None)
}

impl Gen<'_> {
    pub(super) fn stream_section(
        &mut self,
        node: &Node,
        scope: &Scope,
        out: &mut String,
    ) -> Result<(), Diag> {
        let Node::Source {
            source,
            bind,
            body,
            args,
            pos,
            views,
            ..
        } = node
        else {
            unreachable!()
        };
        if self.uses.contains_key(source) || self.streams.contains_key(source) {
            return Err(Diag::new(
                *pos,
                format!("streamed source `{source}` must be used once"),
            ));
        }
        if self.in_head_element
            || scope.iter().any(|(_, binding)| {
                matches!(
                    binding,
                    Binding::Loop | Binding::StateItem | Binding::KeyedState { .. }
                )
            })
        {
            return Err(Diag::new(
                *pos,
                "a streamed section cannot be in a loop or the document head",
            ));
        }
        if !self.streams.is_empty() && self.parallel != views.parallel {
            return Err(Diag::new(*pos, "cannot mix ordered and parallel streaming"));
        }
        self.parallel = views.parallel;
        if self.parallel {
            out.push_str(r#"out.push_str(&format!("<template data-perk-slot=\"{}\"></template>", __sections.len()));"#);
        }
        self.use_source(source, Load::Server, args, *pos, scope, false)?;
        // The streaming endpoint does not opt deferred fields into __data.json.
        self.streams.insert(source.clone(), self.args_fn(source)?);
        self.uses.remove(source);
        let fallback = views
            .failure
            .as_ref()
            .expect("parser requires a stream fallback");
        check_fragment(body)?;
        check_fragment(fallback)?;
        let mut inner: Scope = self
            .params
            .iter()
            .map(|p| (p.clone(), Binding::Param))
            .collect();
        inner.push((bind.clone(), Binding::ServerSource(source.clone())));
        let mut success = String::new();
        let mut failed = String::new();
        let blocks = self.blocks.len();
        self.rs_nodes(body, &inner, &mut success)?;
        self.rs_nodes(fallback, &vec![], &mut failed)?;
        if self.blocks.len() != blocks {
            return Err(Diag::new(
                *pos,
                "a streamed section cannot depend on browser state",
            ));
        }
        let call = self.source_call(source);
        let _ = writeln!(
            out,
            r#"{{
            let owned_ctx = ctx.clone();
            let owned_input = __input.clone();
            let params = params.clone();
            __sections.push((out.len(), Box::pin(async move {{
                let ctx = &owned_ctx;
                let __input = &owned_input;
                let mut out = String::new();
                match {call}.await {{
                    Ok(ref v_{bind}) => {{ {success} }}
                    Err(_) => {{ {failed} }}
                }}
                out
            }})));
        }}"#
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Options, compile_page};
    const OPTS: Options = Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };

    #[test]
    fn parallel_sections_need_an_independent_html_context() {
        let script = r#"<script>import { feed } from "$sources";</script>"#;
        let section = r#"<DataSource source={feed} load="parallel">
            <template slot="failure">Unavailable</template>
            <p>{data.title}</p></DataSource>"#;
        let page = |markup: &str| compile_page(&format!("{script}{markup}"), &OPTS);
        for tag in [
            "form", "table", "tbody", "select", "svg", "p", "template", "textarea",
        ] {
            let markup = format!("<{tag}>{section}</{tag}>");
            assert!(page(&markup).is_err(), "{markup}");
        }
        for body in [
            "<tr><td>row</td></tr>",
            "{@html data.title}",
            "<div data-perk-chunk=\"2\">x</div>",
            "<perk-arrived></perk-arrived>",
        ] {
            assert!(
                page(&section.replace("<p>{data.title}</p>", body)).is_err(),
                "{body}"
            );
        }
        assert!(page(&section.replace("Unavailable", "<td>Unavailable</td>")).is_err());
        let table = section.replace(
            "<p>{data.title}</p>",
            "<table><tbody><tr><td>{data.title}</td></tr></tbody></table>",
        );
        assert!(page(&format!("<main>{table}</main>")).is_ok());
        assert!(
            page(&format!(
                "<script context=\"module\">export const navigate = true;</script>{section}"
            ))
            .is_err()
        );
    }

    #[test]
    fn late_sources_require_explicit_server_only_fallbacks() {
        let valid = r#"<script>import { feed } from "$sources";</script>
            <DataSource source={feed} load="stream">
              <template slot="failure">Unavailable</template>
              <p>{data.title}</p>
            </DataSource>"#;
        let page = compile_page(valid, &OPTS).unwrap_or_else(|d| panic!("{}", d.msg));
        assert!(page.js.is_none());
        assert!(page.rust.contains("::perk::HtmlStream::new"));
        assert!(!page.rust.contains("fn data("));
        for invalid in [
            valid.replace("Unavailable", ""),
            valid.replace("slot=\"failure\"", "slot=\"pending\""),
            valid.replace("Unavailable", "{data.title}"),
            valid.replace("<p>", "<p onclick={() => 0}>"),
            valid
                .replace("<p>", "<form method=\"post\">")
                .replace("</p>", "</form>"),
            valid.replace("<p>", "<title>").replace("</p>", "</title>"),
            format!("<script context=\"module\">export const prerender = true;</script>{valid}"),
            valid
                .replace("</script>", "let n = $state(0)</script>")
                .replace("{data.title}", "{n}"),
        ] {
            assert!(compile_page(&invalid, &OPTS).is_err(), "{invalid}");
        }
    }
}
