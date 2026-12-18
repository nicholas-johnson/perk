//! The always-on checker works on authored nodes, before inlining. Only
//! report conflicts we can prove from declarations or resolver metadata.
use super::{Buffers, Diagnostic, read};
use crate::{
    Diag, component,
    expr::{Expr, Op},
    parse::{self, Attr, AttrValue, Node, Part},
    resolvers::{Resolvers, Ty},
};
use oxc_ast::ast::{BindingPatternKind, Expression, Statement, TSSignature, TSType};
use oxc_span::{GetSpan, SourceType};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Types = BTreeMap<String, Ty>;
type Guards = BTreeSet<String>;

fn scalar(name: &str) -> Ty {
    Ty::Named(name.into())
}

// Use the same type vocabulary as the Rust resolver index. TypeScript owns
// advanced cases (intersections, generics, imported types) in --typescript.
fn annotation(ty: &TSType<'_>) -> Ty {
    match ty {
        TSType::TSStringKeyword(_) => scalar("str"),
        TSType::TSBooleanKeyword(_) => scalar("bool"),
        TSType::TSNumberKeyword(_) => scalar("f64"),
        TSType::TSArrayType(a) => Ty::List(Box::new(annotation(&a.element_type))),
        TSType::TSParenthesizedType(t) => annotation(&t.type_annotation),
        TSType::TSUnionType(u) => {
            let mut actual = u
                .types
                .iter()
                .filter(|t| !matches!(t, TSType::TSNullKeyword(_) | TSType::TSUndefinedKeyword(_)));
            if let Some(t) = actual.next()
                && actual.next().is_none()
            {
                Ty::Nullable(Box::new(annotation(t)))
            } else {
                Ty::Unknown
            }
        }
        _ => Ty::Unknown,
    }
}

fn script_types(source: &str) -> (Types, Types) {
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, source, SourceType::ts()).parse();
    let mut props = Types::new();
    let mut declared = Types::new();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(decl) = stmt else {
            continue;
        };
        for var in &decl.declarations {
            let Some(ann) = &var.id.type_annotation else {
                continue;
            };
            if let BindingPatternKind::BindingIdentifier(id) = &var.id.kind {
                declared.insert(id.name.to_string(), annotation(&ann.type_annotation));
                continue;
            }
            if !matches!(&var.init, Some(Expression::CallExpression(call)) if matches!(&call.callee, Expression::Identifier(id) if id.name=="$props"))
            {
                continue;
            }
            let name = ann.type_annotation.span().source_text(source);
            let members = match &ann.type_annotation {
                TSType::TSTypeLiteral(t) => Some(&t.members),
                _ => parsed.program.body.iter().find_map(|stmt| match stmt {
                    Statement::TSTypeAliasDeclaration(a) if a.id.name == name => {
                        match &a.type_annotation {
                            TSType::TSTypeLiteral(t) => Some(&t.members),
                            _ => None,
                        }
                    }
                    Statement::TSInterfaceDeclaration(i) if i.id.name == name => Some(&i.body.body),
                    _ => None,
                }),
            };
            for member in members.into_iter().flatten() {
                if let TSSignature::TSPropertySignature(sig) = member
                    && let Some(a) = &sig.type_annotation
                {
                    let key = sig.key.span().source_text(source);
                    let ty = annotation(&a.type_annotation);
                    let public = if sig.optional {
                        Ty::Nullable(Box::new(ty.clone()))
                    } else {
                        ty.clone()
                    };
                    props.insert(key.to_owned(), public.clone());
                    // The caller sees the public key. The component sees the
                    // destructured name with any literal default applied.
                    if let BindingPatternKind::ObjectPattern(obj) = &var.id.kind
                        && let Some(field) = obj
                            .properties
                            .iter()
                            .find(|f| f.key.span().source_text(source) == key)
                    {
                        let (binding, default) = match &field.value.kind {
                            BindingPatternKind::AssignmentPattern(a) => (
                                &a.left.kind,
                                matches!(
                                    a.right,
                                    Expression::StringLiteral(_)
                                        | Expression::BooleanLiteral(_)
                                        | Expression::NumericLiteral(_)
                                        | Expression::ArrayExpression(_)
                                ),
                            ),
                            binding => (binding, false),
                        };
                        if let BindingPatternKind::BindingIdentifier(id) = binding {
                            declared.insert(id.name.to_string(), if default { ty } else { public });
                        }
                    }
                }
            }
        }
    }
    (declared, props)
}

fn original<'a>(src: &'a str, base: usize) -> &'a str {
    src.get(base..)
        .and_then(|s| s.split_once("</script>"))
        .map_or("", |(body, _)| body)
}

pub struct TemplateChecker<'a> {
    root: &'a Path,
    buffers: &'a Buffers,
    rust: Resolvers,
}

impl<'a> TemplateChecker<'a> {
    pub fn new(root: &'a Path, buffers: &'a Buffers) -> Self {
        Self {
            root,
            buffers,
            rust: Resolvers::with_buffers(root, buffers),
        }
    }

    pub fn diagnostics(&self, path: &Path) -> Vec<Diagnostic> {
        super::document_diagnostics(self.root, path, self.buffers, self)
    }

    pub fn check(&self, path: &Path, src: &str) -> Vec<Diagnostic> {
        let Ok(page) = parse::parse_file(path, src) else {
            return vec![];
        };
        let (script, base) = page
            .script
            .as_ref()
            .map_or(("", 0), |(s, base)| (s.as_str(), *base));
        let Ok(parsed) = crate::script::parse(script, base) else {
            return vec![];
        };
        let (declared, _) = script_types(original(src, base));
        let mut scope = Types::new();
        let mut check = View {
            path,
            src,
            rust: &self.rust,
            components: BTreeMap::new(),
            issues: vec![],
        };
        for import in parsed.components {
            if let Ok(file) =
                component::resolve(path, &import.spec, &self.root.join("src/lib"), import.pos)
                && let Ok(text) = read(Some(self.buffers), &file)
                && let Ok(component) = parse::parse_file(&file, &text)
                && let Some((_, offset)) = component.script
            {
                check
                    .components
                    .insert(import.name, script_types(original(&text, offset)).1);
            }
        }
        for import in parsed.source_imports {
            if let Some(field) = self.rust.functions.get(&import.name) {
                scope.insert(import.local, field.ty.clone());
            }
        }
        for (name, expr) in &parsed.state {
            let ty = check.infer(expr, &scope, &Guards::new());
            scope.insert(name.clone(), ty);
        }
        scope.extend(declared);
        check.nodes(&page.nodes, &scope, &Guards::new());
        check.issues.sort_by_key(|d| d.start);
        check.issues.dedup();
        check.issues
    }
}

struct View<'a> {
    path: &'a Path,
    src: &'a str,
    rust: &'a Resolvers,
    components: BTreeMap<String, Types>,
    issues: Vec<Diagnostic>,
}

fn non_null(ty: &Ty) -> &Ty {
    match ty {
        Ty::Nullable(inner) => inner,
        _ => ty,
    }
}

fn label(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::List(_) => Some("array"),
        Ty::Nullable(_) => Some("possibly null"),
        _ => ty.scalar(),
    }
}

fn narrow(expr: &Expr, truthy: bool, guards: &mut Guards) {
    match expr {
        Expr::Path { root, segs, .. } if truthy => {
            let mut key = root.clone();
            guards.insert(key.clone());
            for s in segs {
                key.push('.');
                key.push_str(s);
                guards.insert(key.clone());
            }
        }
        Expr::Optional(e) => narrow(e, truthy, guards),
        Expr::Not(e) => narrow(e, !truthy, guards),
        Expr::Bin(Op::And, a, b) if truthy => {
            narrow(a, true, guards);
            narrow(b, true, guards);
        }
        Expr::Bin(Op::Or, a, b) if !truthy => {
            narrow(a, false, guards);
            narrow(b, false, guards);
        }
        Expr::Bin(op @ (Op::Eq | Op::Ne), a, b) if truthy == (*op == Op::Ne) => {
            if matches!(**b, Expr::Null) {
                narrow(a, true, guards);
            }
            if matches!(**a, Expr::Null) {
                narrow(b, true, guards);
            }
        }
        _ => {}
    }
}

impl View<'_> {
    fn error(&mut self, pos: usize, message: String) {
        self.issues.push(Diagnostic::at(
            self.path,
            self.src,
            pos,
            "error",
            &Diag::new(pos, message),
        ));
    }

    fn infer(&mut self, expr: &Expr, scope: &Types, guards: &Guards) -> Ty {
        match expr {
            Expr::Path { root, segs, pos } => {
                let mut key = root.clone();
                let mut ty = scope.get(root).cloned().unwrap_or(Ty::Unknown);
                let mut at = *pos;
                let mut end = at + root.len();
                let mut short = false;
                for field in segs {
                    let rest = self.src.get(end..).unwrap_or("").trim_start();
                    let optional = rest.starts_with("?.");
                    let next = rest
                        .strip_prefix("?.")
                        .or_else(|| rest.strip_prefix('.'))
                        .unwrap_or(rest)
                        .trim_start();
                    if matches!(ty, Ty::Nullable(_)) && !guards.contains(&key) {
                        if !optional {
                            self.error(at, format!("Template value `{key}` may be null. Guard it or use `{key}?.{field}`."));
                        }
                        short = true;
                    }
                    if next.starts_with(field) {
                        at = self.src.len() - next.len();
                        end = at + field.len();
                    }
                    let base = non_null(&ty);
                    ty = if field == "length"
                        && (matches!(base, Ty::List(_)) || base.scalar() == Some("string"))
                    {
                        scalar("usize")
                    } else if let Some(kind) = label(base) {
                        self.error(
                            at,
                            format!(
                                "Template value `{key}` is a {kind} and has no field `{field}`."
                            ),
                        );
                        Ty::Unknown
                    } else {
                        self.rust
                            .field(base, field)
                            .map_or(Ty::Unknown, |f| f.ty.clone())
                    };
                    key.push('.');
                    key.push_str(field);
                }
                if guards.contains(&key) {
                    non_null(&ty).clone()
                } else if short && !matches!(ty, Ty::Nullable(_)) {
                    Ty::Nullable(Box::new(ty))
                } else {
                    ty
                }
            }
            Expr::Str(_) => scalar("str"),
            Expr::Bool(_) => scalar("bool"),
            Expr::Num(_) => scalar("f64"),
            Expr::Null => Ty::Nullable(Box::new(Ty::Unknown)),
            Expr::Optional(e) => self.infer(e, scope, guards),
            Expr::Math(_, e) => {
                self.infer(e, scope, guards);
                scalar("f64")
            }
            Expr::Not(e) => {
                self.infer(e, scope, guards);
                scalar("bool")
            }
            Expr::Cond(test, yes, no) => {
                self.infer(test, scope, guards);
                let mut pass = guards.clone();
                narrow(test, true, &mut pass);
                let mut fail = guards.clone();
                narrow(test, false, &mut fail);
                let a = self.infer(yes, scope, &pass);
                let b = self.infer(no, scope, &fail);
                if a == b { a } else { Ty::Unknown }
            }
            Expr::Bin(op, a, b) => {
                let left = self.infer(a, scope, guards);
                let mut rhs = guards.clone();
                if matches!(op, Op::And | Op::Or) {
                    narrow(a, *op == Op::And, &mut rhs);
                }
                let right = self.infer(b, scope, &rhs);
                match op {
                    Op::Coalesce => {
                        if matches!(left, Ty::Nullable(_)) {
                            right
                        } else {
                            left
                        }
                    }
                    Op::And | Op::Or => Ty::Unknown,
                    Op::Add
                        if left.scalar() == Some("string") || right.scalar() == Some("string") =>
                    {
                        scalar("str")
                    }
                    Op::Add if left.scalar().is_none() || right.scalar().is_none() => Ty::Unknown,
                    Op::Min | Op::Max | Op::Add | Op::Sub | Op::Div | Op::Mul | Op::Rem => {
                        scalar("f64")
                    }
                    _ => scalar("bool"),
                }
            }
            Expr::List(items) => {
                for item in items {
                    self.infer(item, scope, guards);
                }
                Ty::List(Box::new(Ty::Unknown))
            }
            Expr::Obj(fields) => {
                for (_, expr) in fields {
                    self.infer(expr, scope, guards);
                }
                Ty::Unknown
            }
        }
    }

    fn attributes(&mut self, attrs: &[Attr], tag: &str, scope: &Types, guards: &Guards) {
        for attr in attrs {
            let actual = match &attr.value {
                AttrValue::Bare => scalar("bool"),
                AttrValue::Static(_) => scalar("str"),
                AttrValue::Parts(parts) => {
                    let mut ty = scalar("str");
                    for part in parts {
                        if let Part::Expr(e) = part {
                            let t = self.infer(e, scope, guards);
                            if parts.len() == 1 {
                                ty = t;
                            }
                        }
                    }
                    ty
                }
                AttrValue::Object { entries } => {
                    for (_, e) in entries {
                        self.infer(e, scope, guards);
                    }
                    continue;
                }
                AttrValue::Handler { .. } => continue,
            };
            let name = attr.name.strip_prefix("bind:").unwrap_or(&attr.name);
            if let Some(expected) = self.components.get(tag).and_then(|c| c.get(name))
                && let Some(want) = label(non_null(expected))
                && let Some(found) = label(if matches!(expected, Ty::Nullable(_)) {
                    non_null(&actual)
                } else {
                    &actual
                })
                && want != found
            {
                self.error(
                    attr.pos,
                    format!("Template prop `{tag}.{name}` expects {want}, received {found}."),
                );
            }
        }
    }

    fn nodes(&mut self, nodes: &[Node], scope: &Types, guards: &Guards) {
        for node in nodes {
            match node {
                Node::Expr { expr, .. } => {
                    self.infer(expr, scope, guards);
                }
                Node::Element(e) => {
                    self.attributes(&e.attrs, &e.tag, scope, guards);
                    self.nodes(&e.children, scope, guards);
                }
                Node::Use {
                    name,
                    attrs,
                    children,
                    ..
                } => {
                    self.attributes(attrs, name, scope, guards);
                    self.nodes(children, scope, guards);
                }
                Node::Source {
                    source,
                    bind,
                    body,
                    args,
                    ..
                } => {
                    for (_, e) in args {
                        self.infer(e, scope, guards);
                    }
                    let mut inner = scope.clone();
                    inner.insert(
                        bind.clone(),
                        scope.get(source).cloned().unwrap_or(Ty::Unknown),
                    );
                    self.nodes(body, &inner, &shadow(guards, bind));
                }
                Node::Each {
                    expr,
                    item,
                    index,
                    body,
                    ..
                } => {
                    let list = self.infer(expr, scope, guards);
                    let mut inner = scope.clone();
                    let mut known = shadow(guards, item);
                    let ty = match non_null(&list) {
                        Ty::List(t) => (**t).clone(),
                        _ => Ty::Unknown,
                    };
                    inner.insert(item.clone(), ty);
                    if let Some(idx) = index {
                        known = shadow(&known, idx);
                        inner.insert(idx.clone(), scalar("usize"));
                    }
                    self.nodes(body, &inner, &known);
                }
                Node::If { branches, els, .. } => {
                    let mut remaining = guards.clone();
                    for (test, body) in branches {
                        self.infer(test, scope, &remaining);
                        let mut pass = remaining.clone();
                        narrow(test, true, &mut pass);
                        self.nodes(body, scope, &pass);
                        narrow(test, false, &mut remaining);
                    }
                    if let Some(body) = els {
                        self.nodes(body, scope, &remaining);
                    }
                }
                _ => {}
            }
        }
    }
}

fn shadow(guards: &Guards, name: &str) -> Guards {
    guards
        .iter()
        .filter(|key| key.split('.').next() != Some(name))
        .cloned()
        .collect()
}
