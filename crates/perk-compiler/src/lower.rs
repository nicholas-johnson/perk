//! Lower pure, scoped expressions before component expansion so every target
//! sees the same dependencies and the same projected fields.
use crate::component::{expr_source, subst_expr};
use crate::expr::{self, Expr};
use crate::parse::{Attr, AttrValue, Node, PageFile, Part, is_ident};
use crate::{Diag, script};
use std::collections::{BTreeMap, BTreeSet};

type Values = BTreeMap<String, Expr>;

pub(crate) struct Local {
    pub name: String,
    pub expr: Expr,
    pub pos: usize,
    pub start: usize,
}

/// A constant belongs to the following siblings, including their descendants.
/// Expand earlier constants in later definitions before visiting each range.
pub(crate) fn constants(nodes: &mut [Node], locals: Vec<Local>) -> Result<(), Diag> {
    let mut values = Values::new();
    let mut start = 0;
    for mut local in locals {
        substitute(&mut nodes[start..local.start], &values, &mut vec![])?;
        start = local.start;
        if values.contains_key(&local.name) || local.expr.roots().contains(&local.name) {
            return Err(Diag::new(
                local.pos,
                format!("duplicate or recursive constant `{}`", local.name),
            ));
        }
        subst_expr(&mut local.expr, &values, &BTreeSet::new(), &[])?;
        values.insert(local.name, local.expr);
    }
    substitute(&mut nodes[start..], &values, &mut vec![])
}

pub(crate) fn derived(page: &mut PageFile) -> Result<(), Diag> {
    use oxc_ast::ast::{BindingPatternKind, Expression, Statement, VariableDeclarationKind};
    use oxc_span::{GetSpan, SourceType};
    let Some((src, base)) = &mut page.script else {
        return Ok(());
    };
    if !src.contains("$derived") {
        return Ok(());
    }
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, src, SourceType::mjs()).parse();
    let mut defs = BTreeMap::new();
    let mut stripped = src.clone();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(decl) = stmt else {
            continue;
        };
        for var in &decl.declarations {
            let Some(Expression::CallExpression(call)) = &var.init else {
                continue;
            };
            if !matches!(&call.callee, Expression::Identifier(id) if id.name == "$derived") {
                continue;
            }
            let at = *base + var.span.start as usize;
            let bad = || {
                Diag::new(
                    at,
                    "write `let name = $derived(expression)` in its own declaration",
                )
            };
            if decl.declarations.len() != 1
                || !matches!(
                    decl.kind,
                    VariableDeclarationKind::Let | VariableDeclarationKind::Const
                )
                || call.optional
            {
                return Err(bad());
            }
            let BindingPatternKind::BindingIdentifier(id) = &var.id.kind else {
                return Err(bad());
            };
            let [arg] = call.arguments.as_slice() else {
                return Err(bad());
            };
            let span = arg.span();
            let value = expr::parse(span.source_text(src), *base + span.start as usize)?;
            if defs.insert(id.name.to_string(), (value, at)).is_some() {
                return Err(Diag::new(
                    at,
                    format!("duplicate derived name `{}`", id.name),
                ));
            }
            let range = decl.span.start as usize..decl.span.end as usize;
            let blank: String = stripped[range.clone()]
                .bytes()
                .map(|b| if b == b'\n' { '\n' } else { ' ' })
                .collect();
            stripped.replace_range(range, &blank);
        }
    }
    if let Some(u) = script::idents(&stripped)
        .into_iter()
        .find(|u| u.name == "$derived")
    {
        return Err(Diag::new(
            *base + u.start,
            "$derived must initialise a top-level declaration",
        ));
    }
    if defs.is_empty() {
        return Ok(());
    }
    let parsed = script::parse(&stripped, *base)?;
    let state: BTreeSet<_> = parsed.state.into_iter().map(|(name, _)| name).collect();
    let mut values = Values::new();
    // Resolve forward references as well as declaration-order chains.
    while !defs.is_empty() {
        let before = defs.len();
        for name in defs.keys().cloned().collect::<Vec<_>>() {
            let (expr, at) = &defs[&name];
            if state.contains(&name) {
                return Err(Diag::new(*at, format!("`{name}` is already state")));
            }
            let roots = expr.roots();
            if roots.iter().any(|r| defs.contains_key(r)) {
                continue;
            }
            if let Some(root) = roots
                .iter()
                .find(|r| !state.contains(*r) && !values.contains_key(*r))
            {
                return Err(
                    Diag::new(*at, format!("unknown `{root}` in $derived")).help(
                        "use $state or another derived value, or use {@const} inside a data source",
                    ),
                );
            }
            let (mut expr, _) = defs.remove(&name).unwrap();
            subst_expr(&mut expr, &values, &BTreeSet::new(), &[])?;
            values.insert(name, expr);
        }
        if before == defs.len() {
            let (name, (_, at)) = defs.first_key_value().unwrap();
            return Err(Diag::new(
                *at,
                format!("cycle in $derived dependencies involving `{name}`"),
            ));
        }
    }
    *src = replace_js(&stripped, *base, &values, &[])?;
    substitute(&mut page.nodes, &values, &mut vec![])
}

fn replace_js(js: &str, pos: usize, values: &Values, bound: &[String]) -> Result<String, Diag> {
    let mut result = String::new();
    let mut last = 0;
    for u in crate::javascript::references_with_dependencies(js, None, values) {
        let Some(expr) = values.get(&u.name) else {
            continue;
        };
        if bound.contains(&u.name) {
            continue;
        }
        if u.write {
            return Err(Diag::new(
                pos + u.start,
                format!("`{}` is read-only", u.name),
            ));
        }
        result.push_str(&js[last..u.start]);
        if u.shorthand {
            result.push_str(&format!("{}: ", u.name));
        }
        if let Some(name) = u
            .captured
            .first()
            .or_else(|| bound.iter().find(|n| expr.roots().contains(n)))
        {
            return Err(Diag::new(
                pos + u.start,
                format!("local `{name}` shadows a dependency of `{}`", u.name),
            )
            .help("rename the local variable to keep the two scopes distinct"));
        }
        result.push_str(&format!("({})", expr_source(expr)));
        last = u.end;
    }
    result.push_str(&js[last..]);
    Ok(result)
}

pub(crate) fn substitute(nodes: &mut [Node], values: &Values, bound: &mut Vec<String>) -> Result<(), Diag> {
    if values.is_empty() {
        return Ok(());
    }
    let expand = |expr: &mut Expr, bound: &[String]| {
        for name in expr
            .roots()
            .into_iter()
            .filter(|name| !bound.contains(name))
        {
            if let Some(value) = values.get(&name)
                && let Some(dep) = value.roots().iter().find(|dep| bound.contains(dep))
            {
                let pos = match expr {
                    Expr::Path { pos, .. } => *pos,
                    _ => 0,
                };
                return Err(Diag::new(
                    pos,
                    format!("local `{dep}` shadows a dependency of `{name}`"),
                )
                .help("choose a different name for the inner template binding"));
            }
        }
        subst_expr(expr, values, &BTreeSet::new(), bound)
    };
    for n in nodes {
        let depth = bound.len();
        match n {
            Node::Expr { expr, raw, .. } => {
                expand(expr, bound)?;
                if *raw && !matches!(expr, Expr::Path { .. }) {
                    return Err(Diag::new(0, "{@html} requires a server field"));
                }
            }
            Node::Element(crate::parse::Element {
                attrs, children, ..
            })
            | Node::Use {
                attrs, children, ..
            } => {
                for attr in attrs {
                    match &mut attr.value {
                        AttrValue::Parts(parts) => {
                            for part in parts {
                                if let Part::Expr(e) = part {
                                    expand(e, bound)?
                                }
                            }
                        }
                        AttrValue::Object { entries } => {
                            for (_, e) in entries {
                                expand(e, bound)?
                            }
                        }
                        AttrValue::Handler { js, pos } => {
                            *js = replace_js(js, *pos, values, bound)?
                        }
                        _ => {}
                    }
                }
                substitute(children, values, bound)?;
            }
            Node::Source {
                body, bind, args, ..
            } => {
                for (_, e) in args {
                    expand(e, bound)?
                }
                bound.push(bind.clone());
                substitute(body, values, bound)?;
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    expand(cond, bound)?;
                    substitute(body, values, bound)?;
                }
                if let Some(body) = els {
                    substitute(body, values, bound)?
                }
            }
            Node::Each {
                expr,
                item,
                index,
                key,
                body,
                ..
            } => {
                expand(expr, bound)?;
                bound.push(item.clone());
                bound.extend(index.iter().cloned());
                if let Some(e) = key {
                    expand(e, bound)?
                }
                substitute(body, values, bound)?;
            }
            _ => {}
        }
        bound.truncate(depth);
    }
    Ok(())
}

fn directive_value(attr: &Attr, name: &str, pos: usize) -> Result<Expr, Diag> {
    match &attr.value {
        AttrValue::Bare if is_ident(name) => Ok(Expr::Path {
            root: name.into(),
            segs: vec![],
            pos,
        }),
        AttrValue::Parts(parts) if let [Part::Expr(e)] = parts.as_slice() => Ok(e.clone()),
        _ => Err(Diag::new(
            pos,
            format!("{} requires a single expression", attr.name),
        )),
    }
}

pub(crate) fn directives(tag: &str, attrs: &mut Vec<Attr>, pos: usize) -> Result<(), Diag> {
    if let Some(i) = attrs.iter().position(|a| a.name == "use:enhance") {
        if tag != "form" || !attrs.iter().any(|a| a.name == "method"
            && matches!(&a.value, AttrValue::Static(v) if v.eq_ignore_ascii_case("post"))) {
            return Err(Diag::new(pos, "use:enhance requires a POST form"));
        }
        if attrs.iter().skip(i+1).any(|a| a.name == "use:enhance") {
            return Err(Diag::new(pos, "duplicate use:enhance"));
        }
        match &attrs[i].value {
            AttrValue::Bare => {}
            AttrValue::Static(key) if !key.trim().is_empty() => {}
            _ => return Err(Diag::new(pos, "use:enhance accepts an optional literal dependency key")),
        }
        attrs[i].name = "data-perk-enhance".into();
    }
    // Reuse handler factories so actions see the same projected SSR fields
    // and current loop scopes as ordinary events. @mount is never delegated.
    for attr in attrs.iter_mut() {
        let js = if attr.name == "bind:this" {
            let target = directive_value(attr, "this", pos)?;
            let Expr::Path { root, segs, .. } = target else {
                return Err(Diag::new(pos, "bind:this requires a variable"));
            };
            if !segs.is_empty() || root == "this" {
                return Err(Diag::new(pos, "write bind:this={element} with a writable variable"));
            }
            format!("() => [(__perkNode) => {{ {root} = __perkNode; return () => {{ if ({root} === __perkNode) {root} = null; }}; }}, undefined, \"{root}\"]")
        } else if let Some(name) = attr.name.strip_prefix("use:") {
            if !is_ident(name) {
                return Err(Diag::new(pos, "expected an action name after `use:`"));
            }
            let arg = match &attr.value {
                AttrValue::Bare => "undefined".to_string(),
                _ => expr_source(&directive_value(attr, name, pos)?),
            };
            format!("() => [{name}, {arg}]")
        } else {
            continue;
        };
        attr.name = "on@mount".into();
        attr.value = AttrValue::Handler { js, pos };
    }
    if attrs.iter().any(|a| a.name.starts_with("class:")) {
        let mut parts = vec![];
        if let Some(i) = attrs.iter().position(|a| a.name == "class") {
            match attrs.remove(i).value {
                AttrValue::Parts(p) => parts = p,
                AttrValue::Static(s) => parts.push(Part::Text(s)),
                AttrValue::Bare => {}
                _ => return Err(Diag::new(pos, "invalid class attribute")),
            }
        }
        let mut keep = vec![];
        for attr in attrs.drain(..) {
            let Some(name) = attr.name.strip_prefix("class:") else {
                keep.push(attr);
                continue;
            };
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            {
                return Err(Diag::new(pos, "expected a class name after `class:`"));
            }
            let condition = directive_value(&attr, name, pos)?;
            let token = if parts.is_empty() {
                name.to_owned()
            } else {
                format!(" {name}")
            };
            parts.push(Part::Expr(Expr::Cond(
                Box::new(condition),
                Box::new(Expr::Str(token)),
                Box::new(Expr::Str(String::new())),
            )));
        }
        keep.push(Attr {
            pos,
            name: "class".into(),
            value: AttrValue::Parts(parts),
        });
        *attrs = keep;
    }
    let Some(index) = attrs.iter().position(|a| a.name.starts_with("bind:")) else {
        return Ok(());
    };
    let property = attrs[index].name.trim_start_matches("bind:");
    let kind = match attrs.iter().find(|a| a.name == "type").map(|a| &a.value) {
        None => "text".to_owned(),
        Some(AttrValue::Static(s)) => s.to_ascii_lowercase(),
        _ => return Err(Diag::new(pos, "a bound input needs a static type")),
    };
    let (event, read) = match (tag, property, kind.as_str()) {
        ("input", "checked", "checkbox") => ("onchange", "this.checked"),
        ("input", "value", "number" | "range") => (
            "oninput",
            "this.value === \"\" ? undefined : this.valueAsNumber",
        ),
        (
            "input",
            "value",
            "text" | "search" | "email" | "password" | "url" | "tel" | "date" | "time" | "month"
            | "week" | "datetime-local" | "color",
        )
        | ("textarea", "value", _) => ("oninput", "this.value"),
        _ => {
            return Err(Diag::new(pos, format!("unsupported `bind:{property}` on <{tag}>"))
                .help("use bind:value on a text or numeric input or textarea, or bind:checked on a checkbox"));
        }
    };
    if attrs.iter().enumerate().any(|(i, a)| {
        i != index && (a.name.starts_with("bind:") || a.name == event || a.name == property)
    }) {
        return Err(Diag::new(
            pos,
            format!("bind:{property} already sets {property} and {event}"),
        ));
    }
    let target = directive_value(&attrs[index], property, pos)?;
    let Expr::Path { root, segs, .. } = &target else {
        return Err(Diag::new(pos, "bind to a single $state name"));
    };
    if segs.len() > 1 {
        return Err(Diag::new(pos, "bind to a single $state name or a keyed row field"));
    }
    let path = segs.first().map_or_else(|| root.clone(), |field| format!("{root}.{field}"));
    let js = format!("function () {{ {path} = {read} }}");
    attrs[index].value = AttrValue::Parts(vec![Part::Expr(target)]);
    attrs.push(Attr {
        pos,
        name: event.into(),
        value: AttrValue::Handler { js, pos },
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{Options, compile_page};
    const OPTIONS: Options = Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };

    fn reject(source: &str, wanted: &str) {
        let err = compile_page(source, &OPTIONS).err().expect(source);
        assert!(err.msg.contains(wanted), "{source}: {}", err.msg);
    }

    #[test]
    fn reject_impure_cyclic_or_mutated_values() {
        reject(
            "<script>let total = $derived(window.innerWidth)</script>{total}",
            "window",
        );
        reject(
            "<script>let total = $derived(fetch('/'))</script>",
            "cannot be rendered",
        );
        reject(
            "<script>let x = $state(0); let total = $derived(x++)</script>",
            "unexpected",
        );
        reject(
            "<script>let a = $derived(b + 1); let b = $derived(a)</script>",
            "cycle",
        );
        reject(
            "<script>let a = $derived(2)</script><button onclick={() => a++}>bad</button>",
            "read-only",
        );
        reject(
            "<script>let a = $derived(2); function f() { a = 3 }</script>",
            "read-only",
        );
        reject(
            "<script>let x = $state(1); let y = $derived(x+1)</script><button onclick={x => alert(y)}>bad</button>",
            "shadows",
        );
        reject("{@const x = 2}{@const x = 4}", "duplicate");
        reject("{#if true}{@const x = 1}{/if}{x}", "not defined");
        reject("{@const line = 'x' + 'y'}{@html line}", "server field");
    }

    #[test]
    fn bindings_require_writable_state_and_supported_controls() {
        reject("<input bind:value={missing}>", "writable");
        reject(
            "<script>let x=$derived(2)</script><input bind:value={x}>",
            "read-only",
        );
        reject("<input type=checkbox bind:value={x}>", "unsupported");
        reject("<input bind:checked={x}>", "unsupported");
        reject("<input bind:value={x} oninput={save}>", "already sets");
        reject("<textarea bind:value={x}>bad</textarea>", "content");
        reject("<input bind:value={x.name}>", "single $state");
    }

    #[test]
    fn forward_dependencies_produce_one_update_key() {
        let src = r#"<script>
            let total = $derived(double + amount);
            let amount = $state(3);
            let double = $derived(amount * 2);
        </script><p>{total}</p>"#;
        let js = compile_page(src, &OPTIONS).unwrap().js.unwrap();
        assert!(js.contains("deps: [\"amount\"]"), "{js}");
        assert!(!js.contains("$derived"));
        assert!(!js.contains("double"));
    }

    #[test]
    fn pure_syntax_and_scoped_names_compile_away() {
        let src = r#"<script lang="ts">const free: boolean = $derived(true);</script>
        <p class:free>{@const title = free ? 'Free' : 'Paid'}{title}</p>"#;
        assert!(compile_page(src, &OPTIONS).unwrap().js.is_none());
        let src = r#"<script>let values=$state([1]);</script>
        {@const amount = 2}{#each values as amount}<p>{amount}</p>{:else}<p>{amount}</p>{/each}"#;
        let js = compile_page(src, &OPTIONS).unwrap().js.unwrap();
        assert!(js.contains(".amount)") && js.contains("r.esc(2)"), "{js}");
    }
}
