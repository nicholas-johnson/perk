//! Resolve component features statically. The only mutable values are ordinary
//! page state, so no process-global context or browser registry is needed.
use crate::{
    Diag,
    expr::Expr,
    parse::{Attr, AttrValue, Node, Part, is_ident},
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const PREFIX: &str = "__perk_context_";
pub type Names = BTreeMap<String, String>;

/// Extract top-level setContext("key", state) providers on routes, or
/// let local = getContext("key") consumers in components. Preserve source offsets.
pub fn contexts(script: &mut Option<(String, usize)>, consumer: bool) -> Result<Names, Diag> {
    use oxc_ast::ast::{Argument, BindingPatternKind, Expression, Statement};
    use oxc_span::{GetSpan, SourceType};
    let mut names = Names::new();
    let Some((src, base)) = script else {
        return Ok(names);
    };
    if !src.contains("getContext") && !src.contains("setContext") {
        return Ok(names);
    }
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, src, SourceType::mjs()).parse();
    // Respect ordinary JS helpers or imports with the same spelling.
    let references = crate::script::idents(src);
    let mut ranges = vec![];
    for statement in &parsed.program.body {
        let (call, variable) = match statement {
            Statement::ExpressionStatement(s) => {
                let Expression::CallExpression(call) = &s.expression else {
                    continue;
                };
                (call, None)
            }
            Statement::VariableDeclaration(d) if d.declarations.len() == 1 => {
                let var = &d.declarations[0];
                let Some(Expression::CallExpression(call)) = &var.init else {
                    continue;
                };
                let BindingPatternKind::BindingIdentifier(id) = &var.id.kind else {
                    continue;
                };
                (call, Some(id.name.as_str()))
            }
            _ => continue,
        };
        let Expression::Identifier(id) = &call.callee else {
            continue;
        };
        if !matches!(id.name.as_str(), "getContext" | "setContext")
            || !references.iter().any(|u| u.start == id.span.start as usize)
        {
            continue;
        }
        let pos = *base + call.span.start as usize;
        let bad = || {
            Diag::new(
                pos,
                if consumer {
                    "use let local = getContext(\"key\") in a component"
                } else {
                    "use setContext(\"key\", state) on a page or layout"
                },
            )
        };
        let Some(Argument::StringLiteral(k)) = call.arguments.first() else {
            return Err(bad());
        };
        if call.optional || !is_ident(&k.value) {
            return Err(bad().help("context keys must be quoted identifiers"));
        }
        let marker = format!("{PREFIX}{}", k.value);
        let (from, to) = match (
            consumer,
            id.name.as_str(),
            variable,
            call.arguments.as_slice(),
        ) {
            (true, "getContext", Some(local), [_]) => (local.to_owned(), marker),
            (false, "setContext", None, [_, Argument::Identifier(state)]) => {
                (marker, state.name.to_string())
            }
            _ => return Err(bad()),
        };
        if names.insert(from, to).is_some() {
            return Err(Diag::new(pos, "duplicate context declaration"));
        }
        ranges.push(statement.span());
    }
    for span in ranges {
        let range = span.start as usize..span.end as usize;
        let blank: String = src[range.clone()]
            .bytes()
            .map(|b| if b == b'\n' { '\n' } else { ' ' })
            .collect();
        src.replace_range(range, &blank);
    }
    if let Some(u) = crate::script::idents(src).into_iter().find(|u| {
        matches!(u.name.as_str(), "setContext" | "getContext")
            || consumer && names.contains_key(&u.name)
    }) {
        return Err(Diag::new(
            *base + u.start,
            "use top-level context declarations and read context in markup or inline handlers",
        ));
    }
    Ok(names)
}

pub fn connect(nodes: &mut [Node], env: &Names) -> Result<(), String> {
    let (props, handlers) = crate::component::free_names(nodes, &BTreeSet::new());
    for name in props.union(&handlers) {
        if let Some(key) = name.strip_prefix(PREFIX)
            && !env.contains_key(name)
        {
            return Err(format!(
                "no setContext provider for `{key}` on this page or its layouts"
            ));
        }
    }
    if env.is_empty() {
        return Ok(());
    }
    let props = env
        .iter()
        .map(|(key, state)| {
            (
                key.clone(),
                Expr::Path {
                    root: state.clone(),
                    segs: vec![],
                    pos: 0,
                },
            )
        })
        .collect();
    crate::component::subst_nodes(
        nodes,
        &props,
        &BTreeMap::new(),
        &BTreeSet::new(),
        &mut vec![],
    )
    .map_err(|d| d.msg)
}

pub fn dynamic(
    mut attrs: Vec<Attr>,
    children: Vec<Node>,
    pos: usize,
    mut id: impl FnMut() -> usize,
) -> Result<Node, Diag> {
    let bad = || {
        Diag::new(
            pos,
            "use <svelte:component this={condition ? First : Second} /> with imported components",
        )
    };
    let at = attrs
        .iter()
        .position(|a| a.name == "this")
        .ok_or_else(bad)?;
    let AttrValue::Parts(parts) = attrs.remove(at).value else {
        return Err(bad());
    };
    let [Part::Expr(choice)] = parts.as_slice() else {
        return Err(bad());
    };
    if !matches!(choice, Expr::Cond(..)) || attrs.iter().any(|a| a.name == "this") {
        return Err(bad());
    }
    fn branch(
        e: &Expr,
        attrs: &[Attr],
        children: &[Node],
        pos: usize,
        id: &mut impl FnMut() -> usize,
        bad: &impl Fn() -> Diag,
    ) -> Result<Node, Diag> {
        match e {
            Expr::Cond(test, yes, no) => Ok(Node::If {
                id: id(),
                arm_positions: vec![pos; 2],
                branches: vec![(
                    (**test).clone(),
                    vec![branch(yes, attrs, children, pos, id, bad)?],
                )],
                els: Some(vec![branch(no, attrs, children, pos, id, bad)?]),
            }),
            Expr::Path { root, segs, .. }
                if segs.is_empty() && root.starts_with(|c: char| c.is_ascii_uppercase()) =>
            {
                Ok(Node::Use {
                    id: id(),
                    name: root.clone(),
                    attrs: attrs.to_vec(),
                    children: children.to_vec(),
                    pos,
                })
            }
            _ => Err(bad()),
        }
    }
    branch(choice, &attrs, &children, pos, &mut id, &bad)
}

pub fn entrance(
    attrs: &mut Vec<Attr>,
    pos: usize,
    used: &mut BTreeSet<String>,
) -> Result<(), Diag> {
    let (mut enter, mut leave) = (None, None);
    for attr in attrs.iter() {
        let Some((direction, name)) = attr.name.split_once(':') else {
            continue;
        };
        if !matches!(direction, "in" | "out" | "transition") {
            continue;
        }
        if !matches!(name, "fade" | "fly")
            || !matches!(attr.value, AttrValue::Bare)
            || direction != "out" && enter.is_some()
            || direction != "in" && leave.is_some()
        {
            return Err(Diag::new(
                pos,
                "use one bare in:fade or in:fly and out:fade or out:fly, or one transition:fade or transition:fly",
            ));
        }
        if direction != "out" {
            enter = Some(name.to_owned());
        }
        if direction != "in" {
            leave = Some(name.to_owned());
        }
    }
    if enter.is_some() || leave.is_some() {
        attrs.retain(|a| {
            !a.name.starts_with("in:")
                && !a.name.starts_with("out:")
                && !a.name.starts_with("transition:")
        });
        if let Some(name) = enter {
            used.insert(name.clone());
            attrs.push(Attr {
                name: "data-perk-in".into(),
                pos,
                value: AttrValue::Static(name),
            });
        }
        if let Some(name) = leave {
            attrs.push(Attr {
                name: "data-perk-out".into(),
                pos,
                value: AttrValue::Static(name),
            });
        }
    }
    Ok(())
}

pub fn styles(style: &mut Option<String>, used: BTreeSet<String>) {
    for name in used {
        let movement = if name == "fly" {
            "transform:translateY(.5rem);"
        } else {
            ""
        };
        style.get_or_insert_default().push_str(&format!(
            "\n@keyframes perk-in-{name}{{from{{opacity:0;{movement}}}}}\n@media (prefers-reduced-motion:no-preference){{[data-perk-in=\"{name}\"]{{animation:perk-in-{name} 160ms ease-out;}}}}\n"
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;
    const EDITOR: &str =
        r#"<script>let { value = $bindable() } = $props();</script><input bind:value={value} />"#;
    const NOTE: &str = r#"<script>const text = getContext("note");</script><p>{text}</p>"#;

    #[test]
    fn binding_and_context_share_one_state_without_runtime_helpers() {
        let tree=compile_tree("p5-binding",&[("lib/Editor.perk",EDITOR),("lib/Note.perk",NOTE),
            ("index.perk",r#"<script>import Editor from "$lib/Editor.perk"; import Note from "$lib/Note.perk"; let draft = $state("hello"); setContext("note",draft);</script><Editor bind:value={draft} /><Note/>"#)]).unwrap();
        let direct=compile_tree("p5-direct",&[("index.perk",r#"<script>let draft = $state("hello");</script><input bind:value={draft} /><p>{draft}</p>"#)]).unwrap();
        assert!(tree.js.contains("$s.draft = this.value"));
        for key in ["$bindable", "setContext", "getContext", "__perk_context_"] {
            assert!(!tree.js.contains(key));
        }
        assert_eq!(tree.js.len(), direct.js.len());
        eprintln!(
            "direct {} binding+context {}",
            direct.js.len(),
            tree.js.len()
        );
    }

    #[test]
    fn static_known_components_and_css_cost_zero_js() {
        let tree=compile_tree("p5-static",&[
            ("lib/Full.perk","<p in:fade>{title}</p>"),("lib/Small.perk","<b in:fly>{title}</b>"),
            ("index.perk",r#"<script>import Full from "$lib/Full.perk"; import Small from "$lib/Small.perk";</script><svelte:component this={true ? Full : Small} title="Book"/>"#)]).unwrap();
        assert!(tree.js.is_empty(), "{}", tree.js);
        assert!(tree.rust.contains("Book"));
        assert!(tree.css.contains("prefers-reduced-motion") && tree.css.contains("perk-in-fly"));
        eprintln!("two entrances {} CSS", tree.css.len());
    }

    #[test]
    fn nearest_provider_is_used_per_layer() {
        let tree=compile_tree("p5-layout",&[("lib/Note.perk",NOTE),
            ("layout.perk",r#"<script>import Note from "$lib/Note.perk"; let outer=$state("O"); setContext("note",outer);</script><Note/><slot/>"#),
            ("index.perk",r#"<script>import Note from "$lib/Note.perk"; let inner=$state("I"); setContext("note",inner);</script><Note/>"#)]).unwrap();
        assert!(tree.js.contains("$s.outer") && tree.js.contains("$s.inner"));
    }

    #[test]
    fn a_handler_cannot_capture_a_provider_or_parent_state() {
        let err = compile_tree("p5-capture",&[
            ("lib/Edit.perk",r#"<script>let { value = $bindable() } = $props();</script>
                <button onclick={(draft) => value = "updated"}>Update</button>"#),
            ("index.perk",r#"<script>import Edit from "$lib/Edit.perk"; let draft=$state("");</script><Edit bind:value={draft}/>"#)
        ]).err().unwrap();
        assert!(err.contains("shadows"), "{err}");
    }

    #[test]
    fn dynamic_choice_costs_as_much_as_an_if_block() {
        let build = |markup: &str| {
            let src = format!(
                r#"<script>import Full from "$lib/Full.perk"; import Small from "$lib/Small.perk"; let compact=$state(true);</script>{markup}"#
            );
            compile_tree(
                "p5-choice",
                &[
                    ("lib/Full.perk", "<p>Book</p>"),
                    ("lib/Small.perk", "<b>Book</b>"),
                    ("index.perk", &src),
                ],
            )
            .unwrap()
        };
        let dynamic = build("<svelte:component this={compact ? Small : Full}/>");
        let equivalent = build("{#if compact}<Small/>{:else}<Full/>{/if}");
        assert_eq!(dynamic.js.len(), equivalent.js.len());
        eprintln!("choice {} bytes", dynamic.js.len());
        let nested = build("<svelte:component this={compact ? Small : compact ? Full : Small}/>");
        let explicit = build("{#if compact}<Small/>{:else}{#if compact}<Full/>{:else}<Small/>{/if}{/if}");
        assert_eq!(nested.js.len(), explicit.js.len());
    }

    #[test]
    fn invalid_component_patterns_have_diagnostics() {
        for (page, text) in [
            (r#"<Editor value="x"/>"#, "bind:value"),
            ("<Editor bind:value={missing}/>", "writable"),
            ("<Note/>", "no setContext"),
            ("<i in:unknown/>", "in:fade"),
            ("<i transition:fade out:fly/>", "out:fly"),
            ("<i out:spin/>", "out:fade"),
            ("<i {...(true ? {title: 1} : {id: 2})}/>", "same statically known keys"),
            ("<i {...(true ? {onclick: 1} : {onclick: 2})}/>", "events and styles"),
            ("<svelte:component this={true ? Editor : false ? Note : unknown}/>", "imported components"),
            ("<svelte:component this={Name}/>", "imported components"),
        ] {
            let src = format!(
                r#"<script>import Editor from "$lib/Editor.perk"; import Note from "$lib/Note.perk";</script>{page}"#
            );
            let error = compile_tree(
                "p5-invalid",
                &[
                    ("lib/Editor.perk", EDITOR),
                    ("lib/Note.perk", NOTE),
                    ("index.perk", &src),
                ],
            )
            .err()
            .expect(page);
            assert!(error.contains(text), "{error}");
        }
    }
}
