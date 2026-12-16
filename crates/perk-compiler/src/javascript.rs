//! Resolve names before changing the spelling of browser code. All offsets
//! refer to the original UTF-8 source. Only the selected spans are replaced.
use crate::Diag;
use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

#[derive(Debug)]
pub struct IdentUse {
    pub start: usize,
    pub end: usize,
    pub name: String,
    pub field: Option<String>,
    pub shorthand: bool,
    pub write: bool,
    pub captured: Vec<String>,
}

pub fn validate(src: &str, base: usize, expression: bool) -> Result<(), Diag> {
    let allocator = Allocator::default();
    // Event attributes are expressions, including anonymous functions.
    let wrapped;
    let input = if expression {
        wrapped = format!("({src}\n)");
        &wrapped
    } else {
        src
    };
    let parsed = Parser::new(&allocator, input, SourceType::mjs()).parse();
    if let Some(error) = parsed.errors.first() {
        let offset = error
            .labels
            .as_ref()
            .and_then(|labels| labels.first())
            .map_or(0, |label| label.offset());
        let pos = offset
            .saturating_sub(usize::from(expression))
            .min(src.len());
        return Err(Diag::new(
            base + pos,
            format!("invalid JavaScript: {error}"),
        ));
    }
    Ok(())
}

/// With a binding name, select that module-level declaration and its
/// references (component instances). Otherwise select only free references
/// (the state declarations have already been removed from the page).
pub fn references(js: &str, binding: Option<&str>) -> Vec<IdentUse> {
    references_with_dependencies(js, binding, &Default::default())
}

/// Before inlining a template value into a handler, check whether any of
/// its dependencies would accidentally bind to a function-local name.
pub fn references_with_dependencies(
    js: &str,
    binding: Option<&str>,
    dependencies: &std::collections::BTreeMap<String, crate::expr::Expr>,
) -> Vec<IdentUse> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, js, SourceType::mjs()).parse();
    let wrapped;
    let (program, shift) = if parsed.errors.is_empty() {
        (parsed.program, 0)
    } else {
        wrapped = format!("({js}\n)");
        (
            Parser::new(&allocator, &wrapped, SourceType::mjs())
                .parse()
                .program,
            1,
        )
    };
    let semantic = SemanticBuilder::new().build(&program).semantic;
    let scopes = semantic.scoping();
    let nodes = semantic.nodes();
    let mut out = Vec::new();
    let mut add = |id, write| {
        let AstKind::IdentifierReference(ident) = nodes.kind(id) else {
            return;
        };
        let parent = nodes.parent_kind(id);
        let field = match parent {
            AstKind::StaticMemberExpression(m) => Some(m.property.name.to_string()),
            _ => None,
        };
        let shorthand = match parent {
            AstKind::ObjectProperty(p) => p.shorthand,
            AstKind::AssignmentTargetPropertyIdentifier(p) => p.binding.span == ident.span,
            _ => false,
        };
        out.push(IdentUse {
            start: ident.span.start as usize - shift,
            end: ident.span.end as usize - shift,
            name: ident.name.to_string(),
            field,
            shorthand,
            write,
            captured: dependencies
                .get(ident.name.as_str())
                .map(|e| {
                    let scope = nodes.get_node(id).scope_id();
                    e.roots()
                        .into_iter()
                        .filter(|root| {
                            scopes.find_binding(scope, root).is_some_and(|sym| {
                                scopes.symbol_scope_id(sym) != scopes.root_scope_id()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        });
    };
    if let Some(name) = binding {
        if let Some(symbol) = scopes.get_root_binding(name) {
            for r in scopes.get_resolved_references(symbol) {
                add(r.node_id(), r.is_write());
            }
            let span = scopes.symbol_span(symbol);
            out.push(IdentUse {
                start: span.start as usize - shift,
                end: span.end as usize - shift,
                name: name.into(),
                field: None,
                shorthand: false,
                write: false,
                captured: vec![],
            });
        }
    } else {
        for id in scopes.root_unresolved_references_ids().flatten() {
            let reference = scopes.get_reference(id);
            if !reference.is_type() {
                add(reference.node_id(), reference.is_write());
            }
        }
    }
    out.sort_unstable_by_key(|u| u.start);
    out
}
