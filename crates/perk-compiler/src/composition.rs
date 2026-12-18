//! Statically resolved template fragments and destructured component props.
//! No snippet function or props object is needed at runtime.
use crate::{
    Diag,
    expr::{self, Expr},
    parse::{Node, is_ident},
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Snippet {
    pub name: String,
    params: Vec<String>,
    body: Vec<Node>,
}

fn signature(spec: &str, pos: usize) -> Result<(&str, &str), Diag> {
    let (name, args) = spec
        .strip_suffix(')')
        .and_then(|s| s.split_once('('))
        .filter(|(name, _)| is_ident(name.trim()))
        .ok_or_else(|| Diag::new(pos, "expected a snippet name and parenthesised arguments"))?;
    Ok((name.trim(), args))
}

impl Snippet {
    pub fn new(spec: &str, body: Vec<Node>, pos: usize) -> Result<Self, Diag> {
        let (name, args) = signature(spec, pos)?;
        let mut params = vec![];
        if !args.trim().is_empty() {
            for param in args.split(',').map(str::trim) {
                if !is_ident(param) || params.iter().any(|p| p == param) {
                    return Err(Diag::new(
                        pos,
                        "snippet parameters must be distinct identifiers",
                    ));
                }
                params.push(param.to_string());
            }
        }
        Ok(Self {
            name: name.into(),
            params,
            body,
        })
    }
}

pub fn render(snippets: &[Snippet], call: &str, pos: usize) -> Result<Vec<Node>, Diag> {
    use oxc_ast::ast::{Expression, Statement};
    use oxc_span::{GetSpan, SourceType};
    let (name, _) = signature(call, pos)?;
    let snippet = snippets
        .iter()
        .rev()
        .find(|s| s.name == name)
        .ok_or_else(|| {
            Diag::new(pos, format!("unknown snippet `{name}`"))
                .help("declare the snippet before rendering it in this scope")
        })?;
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, call, SourceType::mjs()).parse();
    let bad = || Diag::new(pos, "expected a snippet call");
    if !parsed.errors.is_empty() {
        return Err(bad());
    }
    let [Statement::ExpressionStatement(stmt)] = parsed.program.body.as_slice() else {
        return Err(bad());
    };
    let Expression::CallExpression(args) = &stmt.expression else {
        return Err(bad());
    };
    if !matches!(&args.callee, Expression::Identifier(id) if id.name==name) || args.optional {
        return Err(bad());
    }
    if args.arguments.len() != snippet.params.len() {
        return Err(Diag::new(
            pos,
            format!("snippet `{name}` takes {} arguments", snippet.params.len()),
        ));
    }
    let mut values = BTreeMap::new();
    for (key, arg) in snippet.params.iter().zip(&args.arguments) {
        let span = arg.span();
        values.insert(
            key.clone(),
            expr::parse(span.source_text(call), pos + span.start as usize)?,
        );
    }
    let mut nodes = snippet.body.clone();
    crate::lower::substitute(&mut nodes, &values, &mut vec![])?;
    Ok(nodes)
}

#[derive(Default)]
pub(crate) struct Props {
    pub names: BTreeSet<String>,
    /// Public property key to the binding visible inside the template.
    pub locals: BTreeMap<String, String>,
    pub rest: Option<String>,
    pub bindable: BTreeSet<String>,
    pub defaults: BTreeMap<String, Expr>,
}

/// Type annotations have already been erased, leaving offsets unchanged.
pub fn extract_props(src: &mut String, base: usize) -> Result<Props, Diag> {
    use oxc_ast::ast::{BindingPatternKind, Expression, Statement, VariableDeclarationKind};
    use oxc_span::{GetSpan, SourceType};
    let mut props = Props::default();
    if !src.contains("$props") {
        return Ok(props);
    }
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, src, SourceType::mjs()).parse();
    let mut range = None;
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(decl) = stmt else {
            continue;
        };
        for var in &decl.declarations {
            let Some(Expression::CallExpression(call)) = &var.init else {
                continue;
            };
            if !matches!(&call.callee,Expression::Identifier(id) if id.name=="$props") {
                continue;
            }
            let at = base + var.span.start as usize;
            let bad = || {
                Diag::new(
                    at,
                    "declare props once using `let { title: label, count = 1, ...rest } = $props()`",
                )
            };
            if range.is_some()
                || decl.declarations.len() != 1
                || !matches!(
                    decl.kind,
                    VariableDeclarationKind::Let | VariableDeclarationKind::Const
                )
                || !call.arguments.is_empty()
                || call.optional
            {
                return Err(bad());
            }
            let BindingPatternKind::ObjectPattern(obj) = &var.id.kind else {
                return Err(bad());
            };
            let mut locals = BTreeSet::new();
            if let Some(rest) = &obj.rest {
                let BindingPatternKind::BindingIdentifier(id) = &rest.argument.kind else {
                    return Err(bad());
                };
                locals.insert(id.name.to_string());
                props.rest = Some(id.name.to_string());
            }
            for field in &obj.properties {
                if field.computed {
                    return Err(bad());
                }
                let name = field.key.span().source_text(src).to_owned();
                if !is_ident(&name) {
                    return Err(bad());
                }
                let (id, init) = match &field.value.kind {
                    BindingPatternKind::BindingIdentifier(id) => (id, None),
                    BindingPatternKind::AssignmentPattern(a) => {
                        let BindingPatternKind::BindingIdentifier(id) = &a.left.kind else {
                            return Err(bad());
                        };
                        if let Expression::CallExpression(call) = &a.right
                            && matches!(&call.callee, Expression::Identifier(id) if id.name == "$bindable") {
                            if !call.arguments.is_empty() || call.optional || decl.kind != VariableDeclarationKind::Let {
                                return Err(Diag::new(at, "declare a writable prop with let { value = $bindable() } = $props()"));
                            }
                            props.bindable.insert(name.clone());
                            (id, None)
                        } else {
                            (id, Some(a.right.span()))
                        }
                    }
                    _ => return Err(bad()),
                };
                if !locals.insert(id.name.to_string()) {
                    return Err(Diag::new(at, "duplicate local prop binding"));
                }
                props.locals.insert(name.clone(), id.name.to_string());
                if !props.names.insert(name.clone()) {
                    return Err(Diag::new(at, "duplicate prop name"));
                }
                if let Some(span) = init {
                    let value = expr::parse(span.source_text(src), base + span.start as usize)?;
                    if !value.roots().is_empty() {
                        return Err(Diag::new(at, "component defaults must be constant"));
                    }
                    props.defaults.insert(name, value);
                }
            }
            range = Some(decl.span.start as usize..decl.span.end as usize);
        }
    }
    if let Some(range) = range {
        let blank: String = src[range.clone()]
            .bytes()
            .map(|b| if b == b'\n' { '\n' } else { ' ' })
            .collect();
        src.replace_range(range, &blank);
    }
    if let Some(u) = crate::script::idents(src)
        .into_iter()
        .find(|u| u.name == "$props" || props.rest.as_ref() == Some(&u.name) || props.locals.values().any(|n| *n == u.name))
    {
        return Err(Diag::new(
            base + u.start,
            "use destructured props in markup and inline handlers",
        )
        .help("pass props as arguments to browser functions"));
    }
    Ok(props)
}

/// A script record spread is compiled away only if no browser code needs
/// its declaration. Local state spreads instead use a runtime allowlist.
#[derive(Default)]
pub(crate) struct Records(BTreeMap<String, std::ops::Range<usize>>);

impl Records {
    /// Only values may vary at runtime. Check every possible attribute name
    /// once, before expansion, including for branches that SSR never selects.
    pub fn spread(
        &mut self,
        page: &crate::parse::PageFile,
        source: &str,
        pos: usize,
        element: bool,
    ) -> Result<Option<Vec<(String, Expr)>>, Diag> {
        use oxc_ast::ast::Expression;
        use oxc_span::{GetSpan, SourceType};
        if source.starts_with('{') {
            return expr::record(source, pos, element).map(Some);
        }
        if !source.contains('?') {
            return self.resolve(page, source, element);
        }
        let arena = oxc_allocator::Allocator::default();
        let Ok(parsed) =
            oxc_parser::Parser::new(&arena, source, SourceType::mjs()).parse_expression()
        else {
            return Err(Diag::new(pos, "expected a conditional spread"));
        };
        let Expression::ConditionalExpression(choice) = parsed.without_parentheses() else {
            return self.resolve(page, source, element);
        };
        let test = choice.test.span();
        let test = expr::parse(test.source_text(source), pos + test.start as usize)?;
        let bad = || {
            Diag::new(
                pos,
                if element {
                    "use a literal object or a const record for each conditional element spread branch"
                } else {
                    "both spread alternatives need the same statically known keys"
                },
            )
        };
        let mut fields = |e: &Expression<'_>| {
            let span = e.without_parentheses().span();
            self.spread(page, span.source_text(source), pos + span.start as usize, element)?
                .ok_or_else(bad)
        };
        let mut yes = fields(&choice.consequent)?;
        let mut no = fields(&choice.alternate)?;
        // HTML omits a null attribute both in the initial Rust render and
        // on later patches. Components still require a stable prop contract.
        if element {
            for (key, _) in &no {
                if !yes.iter().any(|(name, _)| name == key) {
                    yes.push((key.clone(), Expr::Null));
                }
            }
            for (key, _) in &yes {
                if !no.iter().any(|(name, _)| name == key) {
                    no.push((key.clone(), Expr::Null));
                }
            }
        }
        if yes.len() != no.len() {
            return Err(bad());
        }
        for (name, value) in &mut yes {
            let at = no.iter().position(|(key, _)| key == name).ok_or_else(bad)?;
            *value = Expr::Cond(
                Box::new(test.clone()),
                Box::new(value.clone()),
                Box::new(no.swap_remove(at).1),
            );
        }
        Ok(Some(yes))
    }

    pub fn resolve(
        &mut self,
        page: &crate::parse::PageFile,
        name: &str,
        element: bool,
    ) -> Result<Option<Vec<(String, Expr)>>, Diag> {
        use oxc_ast::ast::{BindingPatternKind, Expression, Statement, VariableDeclarationKind};
        use oxc_span::SourceType;
        let Some((script, base)) = &page.script else {
            return Ok(None);
        };
        if !is_ident(name) || !script.contains(name) {
            return Ok(None);
        }
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, script, SourceType::mjs()).parse();
        for stmt in &parsed.program.body {
            let Statement::VariableDeclaration(decl) = stmt else {
                continue;
            };
            if decl.kind != VariableDeclarationKind::Const {
                continue;
            }
            let [var] = decl.declarations.as_slice() else {
                continue;
            };
            if !matches!(&var.id.kind,BindingPatternKind::BindingIdentifier(id) if id.name==name) {
                continue;
            }
            let Some(Expression::ObjectExpression(obj)) = &var.init else {
                continue;
            };
            let fields =
                expr::record(obj.span.source_text(script), base + obj.span.start as usize, element)?;
            self.0.insert(
                name.into(),
                decl.span.start as usize..decl.span.end as usize,
            );
            return Ok(Some(fields));
        }
        Ok(None)
    }

    pub fn finish(self, page: &mut crate::parse::PageFile) -> Result<(), Diag> {
        if self.0.is_empty() {
            return Ok(());
        }
        let Some((script, base)) = &mut page.script else {
            return Ok(());
        };
        let (_, handlers) = crate::component::free_names(&page.nodes, &Default::default());
        for (name, range) in self.0 {
            if handlers.contains(&name)
                || crate::javascript::references(script, Some(&name)).len() > 1
            {
                return Err(Diag::new(
                    *base + range.start,
                    format!("spread record `{name}` is also used in browser code"),
                )
                .help("use a separate const object for the template spread"));
            }
            let blank: String = script[range.clone()]
                .bytes()
                .map(|b| if b == b'\n' { '\n' } else { ' ' })
                .collect();
            script.replace_range(range, &blank);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;

    #[test]
    fn callback_stays_in_browser_and_spread_projects_only_declared_fields() {
        let built = compile_tree("callback-spread",&[
            ("lib/Pick.perk", r#"<script lang="ts">
                type Props = { title: string, onpick: () => void };
                let { title, onpick }: Props = $props();
            </script>
            {#snippet label(text)}<strong>{text}</strong>{/snippet}
            <button type="button" data-pick={title} onclick={onpick}>{@render label(title)}</button>"#),
            ("index.perk",r#"<script>
                import Pick from "$lib/Pick.perk";
                import { results } from "$sources";
                let selected = $state("");
            </script>
            <DataSource source={results} load="server" let:data>
              {#each data.items as row}
                 <Pick {...row} onpick={() => selected = row.id} />
              {/each}
            </DataSource>"#)
        ]).unwrap();
        assert!(!built.rust.contains("onpick"));
        assert!(built.rust.contains("v_row.title"));
        assert!(built.js.contains("$s.selected = row.id"));
        assert!(!built.js.contains("$props()"));
        assert!(!built.js.contains("onpick"));
    }

    #[test]
    fn snippets_slots_defaults_and_spreads_cost_zero_browser_bytes() {
        let built=compile_tree("static-props",&[
            ("lib/Card.perk",r#"<script lang="ts">let { label, count = 4 }: { label: string, count?: number } = $props();</script>
                <h1>{label} {count}</h1><slot />"#),
            ("index.perk",r#"<script>import Card from "$lib/Card.perk"</script>
            {#snippet item(name, price)}<strong {...{ title: name }}>{price}</strong>{/snippet}
            <Card {...{ label: "Example" }}>
               {@render item("First, deal", 12 * 3)}
               {@render item("Second", 30)}
            </Card>"#)
        ]).unwrap();
        assert!(built.js.is_empty(), "{}", built.js);
        for word in ["First, deal", "Second", "Example", "Num(4.0)"] {
            assert!(built.rust.contains(word), "{word}");
        }
    }

    #[test]
    fn lexical_snippets_reject_invalid_calls() {
        for (src, message) in [
            ("{#snippet pair(a,a)}{/snippet}", "distinct identifiers"),
            (
                "{#snippet pair(a,b)}{/snippet}{@render pair(0)}",
                "takes 2 arguments",
            ),
            (
                "{#if true}{#snippet inner()}{/snippet}{/if}{@render inner()}",
                "unknown snippet",
            ),
            (
                "{#snippet calc(v)}{v}{/snippet}{@render calc(fetch(1))}",
                "cannot be rendered",
            ),
        ] {
            let err = compile_tree("snippet-error", &[("index.perk", src)]).unwrap_err();
            assert!(err.contains(message), "{err}");
        }
    }

    #[test]
    fn typed_record_spreads_are_erased_and_event_names_are_rejected() {
        let page = r#"<script lang="ts">
            type Link = { title: string, href: string };
            const attrs: Link = { title: "Guide", href: "/docs" };
        </script><a {...attrs}>Read</a><a {...attrs}>Again</a>"#;
        let tree = compile_tree("attrs", &[("index.perk", page)]).unwrap();
        assert!(tree.js.is_empty());
        assert!(tree.rust.contains("Guide") && tree.rust.contains("/docs"));
        let err = compile_tree(
            "handler-attrs",
            &[("index.perk", "<a {...{OnClick: 'no'}}>Read</a>")],
        )
        .unwrap_err();
        assert!(err.contains("pass events"), "{err}");
    }

    #[test]
    fn changing_attribute_sets_keep_explicit_values_and_bindings() {
        let tree = compile_tree("spread-shapes", &[("index.perk", r#"
            <script>
                let busy = $state(true);
                let value = $state("bound");
                const waiting = {disabled:true, "aria-busy":true, title:'ignored'};
            </script>
            <input title="keep" {...(busy ? waiting : {placeholder:'ready'})}
                {...{value:'ignored'}} bind:value={value} />
        "#)]).unwrap();
        for code in [&tree.rust, &tree.js] {
            assert!(code.contains("aria-busy") && code.contains("placeholder"), "{code}");
            assert!(!code.contains("ignored"), "{code}");
        }
        let static_tree = compile_tree("spread-static", &[("index.perk",
            r#"<i {...(true ? {hidden:true} : {})}></i>"#)]).unwrap();
        assert!(static_tree.js.is_empty());
    }

    #[test]
    fn dynamic_spreads_use_only_local_objects() {
        let tree = compile_tree("state-spread", &[("index.perk", r#"
            <script>let attrs = $state({title:"ok", disabled:true});</script>
            <button {...attrs} title="keep">Save</button>
        "#)]).unwrap();
        assert!(tree.rust.contains("spread_attrs"));
        assert!(tree.js.contains("Object.entries"));
        for bad in [
            r#"<button {...unknown}>Save</button>"#,
            r#"<button {...{"data-perk-on":'click'}}>Save</button>"#,
            r#"<button {...(true ? {} : {onclick:'bad'})}>Save</button>"#,
            r#"<button {...{srcdoc:'bad'}}>Save</button>"#,
        ] {
            assert!(compile_tree("bad-spread", &[("index.perk", bad)]).is_err(), "{bad}");
        }
    }

    #[test]
    fn required_callbacks_and_composed_props() {
        let button = r#"<script>let { label, save } = $props();</script>
            <button onclick={() => save(label)}>{label}</button>"#;
        let err = compile_tree("callback-missing",&[
            ("lib/ButtonWeb.perk",button),("index.perk",r#"<script>import ButtonWeb from "$lib/ButtonWeb.perk";</script><ButtonWeb label="A"/>"#)
        ]).unwrap_err();
        assert!(err.contains("needs a `save` prop"), "{err}");
        let nested = compile_tree("callback-nested",&[
            ("lib/ButtonWeb.perk",button),
            ("lib/Wrap.perk",r#"<script>import ButtonWeb from "./ButtonWeb.perk"; let { word, onpick } = $props();</script>
            <ButtonWeb label={word} save={text => onpick(text)} />"#),
            ("index.perk",r#"<script>import Wrap from "$lib/Wrap.perk";</script>
            <Wrap word="A" onpick={v => alert(v)} />"#)
        ]).unwrap();
        assert!(nested.js.contains("alert(v)"));
        assert!(!nested.js.contains("onpick"));
    }
}
