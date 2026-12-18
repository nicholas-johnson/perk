//! Resolve script references through Oxc and template references through
//! Perk scopes. A component property belongs to the imported file, independent
//! of the local spelling of its import.
use super::{Buffers, Location, read};
use crate::{
    component,
    expr::Expr,
    parse::{self, Attr, AttrValue, Node, Part},
};
use oxc_ast::{AstKind, ast::*};
use oxc_span::{GetSpan, SourceType};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Edit {
    pub location: Location,
    pub text: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Symbol {
    file: PathBuf,
    name: String,
    // Local declarations disambiguate shadowing. A public prop or script
    // root can be looked up by file and name before indexing its declaration.
    local: Option<usize>,
}
impl Symbol {
    fn root(file: &Path, name: &str) -> Self {
        Self {
            file: file.into(),
            name: name.into(),
            local: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Declaration,
    Use,
    ObjectShorthand,
    PropShorthand,
    BoundProp,
    BoundValue,
    ValueShorthand,
}

struct Hit {
    symbol: Symbol,
    location: Location,
    kind: Kind,
}

#[derive(Default)]
struct Index {
    hits: Vec<Hit>,
    spreads: BTreeSet<PathBuf>,
    // Import and complex destructuring aliases cannot safely be rewritten
    // without also considering exports in external modules.
    blocked: Vec<Symbol>,
}

fn files(dir: &Path, result: &mut BTreeSet<PathBuf>) {
    for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(ty) = item.file_type() else { continue };
        let path = item.path();
        if ty.is_dir() {
            files(&path, result);
        } else if ty.is_file() && path.extension().is_some_and(|x| x == "perk") {
            result.insert(path);
        }
    }
}

struct Document<'a> {
    file: &'a Path,
    src: &'a str,
    imports: BTreeMap<String, PathBuf>,
    scope: Vec<Symbol>,
    index: &'a mut Index,
}

impl Document<'_> {
    fn add(&mut self, symbol: Symbol, start: usize, kind: Kind) {
        let end = start + symbol.name.len();
        if self.src.get(start..end) != Some(&symbol.name) {
            self.index.blocked.push(symbol);
            return;
        }
        let location = Location {
            file: self.file.into(),
            start,
            end,
        };
        self.index.hits.push(Hit {
            symbol,
            location,
            kind,
        });
    }
    fn local(&mut self, name: &str, start: usize) {
        let mut id = Symbol::root(self.file, name);
        id.local = Some(start);
        self.scope.push(id.clone());
        self.add(id, start, Kind::Declaration);
    }
    fn usage(&mut self, name: &str, start: usize, kind: Kind) {
        let id = self
            .scope
            .iter()
            .rev()
            .find(|s| s.name == name)
            .cloned()
            .unwrap_or_else(|| Symbol::root(self.file, name));
        self.add(id, start, kind);
    }

    fn script(&mut self, source: &str, base: usize, lib: Option<&Path>) {
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, source, SourceType::ts()).parse();
        let model = oxc_semantic::SemanticBuilder::new()
            .build(&parsed.program)
            .semantic;
        // An aliased local is a separate symbol even when its spelling
        // happens to coincide with another public key.
        let mut aliases = BTreeSet::new();
        if lib.is_some() {
            for stmt in &parsed.program.body {
                let Statement::VariableDeclaration(decl) = stmt else {
                    continue;
                };
                for var in &decl.declarations {
                    let BindingPatternKind::ObjectPattern(obj) = &var.id.kind else {
                        continue;
                    };
                    for field in &obj.properties {
                        if !field.shorthand {
                            aliases.insert(field.value.span().start);
                        }
                    }
                    if let Some(rest) = &obj.rest {
                        aliases.insert(rest.argument.span().start);
                    }
                }
            }
        }
        let scopes = model.scoping();
        for id in scopes.symbol_ids() {
            let name = scopes.symbol_name(id);
            let pos = base + scopes.symbol_span(id).start as usize;
            let mut symbol = Symbol::root(self.file, name);
            if aliases.contains(&scopes.symbol_span(id).start) {
                symbol.local = Some(pos);
                self.scope.push(symbol.clone());
            } else if lib.is_none() || scopes.symbol_scope_id(id) != scopes.root_scope_id() {
                symbol.local = Some(pos);
            }
            if scopes.symbol_flags(id).is_import() || scopes.symbol_flags(id).is_type() {
                self.index.blocked.push(symbol.clone());
            }
            self.add(symbol.clone(), pos, Kind::Declaration);
            for reference in scopes.get_resolved_references(id) {
                let node = reference.node_id();
                let start = base + model.nodes().kind(node).span().start as usize;
                let kind = match model.nodes().parent_kind(node) {
                    AstKind::ObjectProperty(p) if p.shorthand => Kind::ObjectShorthand,
                    AstKind::AssignmentTargetPropertyIdentifier(_) => Kind::ObjectShorthand,
                    _ => Kind::Use,
                };
                self.add(symbol.clone(), start, kind);
            }
        }
        let Some(lib) = lib else {
            return;
        };
        for stmt in &parsed.program.body {
            if let Statement::ImportDeclaration(import) = stmt
                && let Some(specs) = &import.specifiers
                && let Ok(target) =
                    component::resolve(self.file, import.source.value.as_str(), lib, 0)
            {
                for spec in specs {
                    if let ImportDeclarationSpecifier::ImportDefaultSpecifier(alias) = spec {
                        self.imports
                            .insert(alias.local.name.to_string(), target.clone());
                    }
                }
            }
            // Include keys from the specific TS annotation on $props(),
            // leaving unrelated types with the same field name alone.
            let Statement::VariableDeclaration(decl) = stmt else {
                continue;
            };
            for var in &decl.declarations {
                let BindingPatternKind::ObjectPattern(obj) = &var.id.kind else {
                    continue;
                };
                let is_props = matches!(&var.init,Some(Expression::CallExpression(call)) if matches!(&call.callee,Expression::Identifier(id) if id.name=="$props"));
                let members = var.id.type_annotation.as_ref().and_then(|ty| {
                    if let TSType::TSTypeLiteral(lit) = &ty.type_annotation {
                        return Some(&lit.members);
                    }
                    let name = ty.type_annotation.span().source_text(source);
                    parsed.program.body.iter().find_map(|stmt| match stmt {
                        Statement::TSTypeAliasDeclaration(alias) if alias.id.name == name => {
                            match &alias.type_annotation {
                                TSType::TSTypeLiteral(lit) => Some(&lit.members),
                                _ => None,
                            }
                        }
                        Statement::TSInterfaceDeclaration(interface)
                            if interface.id.name == name =>
                        {
                            Some(&interface.body.body)
                        }
                        _ => None,
                    })
                });
                for field in &obj.properties {
                    let name = field.key.span().source_text(source);
                    let id = Symbol::root(self.file, name);
                    if is_props && !field.shorthand {
                        self.add(
                            id.clone(),
                            base + field.key.span().start as usize,
                            Kind::Declaration,
                        );
                    }
                    if !is_props || (var.id.type_annotation.is_some() && members.is_none()) {
                        self.index.blocked.push(id);
                        continue;
                    }
                    if let Some(members) = members {
                        for member in members {
                            if let TSSignature::TSPropertySignature(sig) = member
                                && sig.key.span().source_text(source) == name
                            {
                                self.add(
                                    id.clone(),
                                    base + sig.key.span().start as usize,
                                    Kind::Use,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn expr(&mut self, expr: &Expr, kind: Kind) {
        let mut paths = vec![];
        crate::codegen::full_paths(expr, &mut paths);
        for (name, _, at) in paths {
            self.usage(name, at, kind);
        }
    }
    fn attrs(&mut self, attrs: &[Attr], target: Option<&Path>) {
        for a in attrs {
            let short = self.src.get(..a.pos).is_some_and(|s| s.ends_with('{'));
            let leading = if short {
                self.src
                    .get(a.pos..)
                    .map_or(0, |s| s.len() - s.trim_start().len())
            } else {
                0
            };
            let name = a.name.strip_prefix("bind:").unwrap_or(&a.name);
            if let Some(target) = target {
                let start = a.pos + leading + a.name.len() - name.len();
                if name == "..." || self.src.get(start..).is_none_or(|s| !s.starts_with(name)) {
                    self.index.spreads.insert(target.into());
                } else if a.name.starts_with("bind:") && matches!(a.value, AttrValue::Bare) {
                    self.add(Symbol::root(target, name), start, Kind::BoundProp);
                    self.usage(name, start, Kind::BoundValue);
                } else {
                    self.add(
                        Symbol::root(target, name),
                        start,
                        if short {
                            Kind::PropShorthand
                        } else {
                            Kind::Use
                        },
                    );
                }
            }
            let kind = if short {
                Kind::ValueShorthand
            } else {
                Kind::Use
            };
            match &a.value {
                AttrValue::Parts(parts) => {
                    for part in parts {
                        if let Part::Expr(expr) = part {
                            self.expr(expr, kind);
                        }
                    }
                }
                AttrValue::Object { entries, .. } => {
                    for (key, e) in entries {
                        let shorthand = matches!(e,Expr::Path{root,pos,..} if root==key && self.src.get(..*pos).unwrap_or_default().trim_end().ends_with(['{',',']));
                        self.expr(
                            e,
                            if shorthand {
                                Kind::ObjectShorthand
                            } else {
                                Kind::Use
                            },
                        );
                    }
                }
                AttrValue::Handler { js, pos } => {
                    // Parsing as an expression handles anonymous function handlers.
                    if !short
                        && *pos > 0
                        && self.src.get(*pos..*pos + js.len()) == Some(js.as_str())
                    {
                        self.script(&format!("({js}\n)"), *pos - 1, None);
                    }
                    for u in crate::javascript::references(js, None) {
                        self.usage(
                            &u.name,
                            pos + leading + u.start,
                            if u.shorthand {
                                Kind::ObjectShorthand
                            } else {
                                kind
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
    fn nodes(&mut self, nodes: &[Node]) {
        for n in nodes {
            let depth = self.scope.len();
            match n {
                Node::Expr { expr, .. } => self.expr(expr, Kind::Use),
                Node::Element(e) => {
                    self.attrs(&e.attrs, None);
                    self.nodes(&e.children);
                }
                Node::Use {
                    name,
                    attrs,
                    children,
                    ..
                } => {
                    let target = self.imports.get(name).cloned();
                    self.attrs(attrs, target.as_deref());
                    self.nodes(children);
                }
                Node::If { branches, els, .. } => {
                    for (cond, body) in branches {
                        self.expr(cond, Kind::Use);
                        self.nodes(body);
                    }
                    if let Some(body) = els {
                        self.nodes(body);
                    }
                }
                Node::Each {
                    expr,
                    item,
                    index,
                    key,
                    body,
                    pos,
                    ..
                } => {
                    self.expr(expr, Kind::Use);
                    if let Some(header) = self
                        .src
                        .get(*pos..)
                        .and_then(|s| s.split_once('}'))
                        .map(|x| x.0)
                        && let Some((_, suffix)) = header.rsplit_once(" as ")
                    {
                        let tail = suffix.trim_start();
                        self.local(item, pos + header.len() - tail.len());
                        if let Some(index) = index
                            && let Some((_, s)) = tail.split_once(',')
                        {
                            self.local(index, pos + header.len() - s.trim_start().len());
                        }
                    }
                    if let Some(key) = key {
                        self.expr(key, Kind::Use);
                    }
                    self.nodes(body);
                }
                Node::Source {
                    args,
                    bind,
                    pos,
                    body,
                    ..
                } => {
                    for (_, e) in args {
                        self.expr(e, Kind::Use);
                    }
                    if let Some(header) = self
                        .src
                        .get(*pos..)
                        .and_then(|s| s.split_once('>'))
                        .map(|x| x.0)
                        && let Some(i) = header.find(&format!("let:{bind}"))
                    {
                        self.local(bind, pos + i + 4);
                    } else {
                        let id = Symbol {
                            file: self.file.into(),
                            name: bind.clone(),
                            local: Some(*pos),
                        };
                        self.index.blocked.push(id.clone());
                        self.scope.push(id);
                    }
                    self.nodes(body);
                }
                _ => {}
            }
            self.scope.truncate(depth);
        }
    }
}

impl Index {
    fn build(root: &Path, buffers: &Buffers) -> Self {
        let mut result = Self::default();
        let mut paths = BTreeSet::new();
        let lib = root.join("src/lib");
        for dir in [root.join("src/routes"), lib.clone()] {
            files(&dir, &mut paths);
            paths.extend(
                buffers
                    .keys()
                    .filter(|file| {
                        file.starts_with(&dir) && file.extension().is_some_and(|x| x == "perk")
                    })
                    .cloned(),
            );
        }
        for file in &paths {
            let Ok(src) = read(Some(buffers), file) else {
                continue;
            };
            let mut doc = Document {
                file,
                src: &src,
                imports: BTreeMap::new(),
                scope: vec![],
                index: &mut result,
            };
            let page = parse::parse_file(file, &src);
            for script in super::symbols::SCRIPT.captures_iter(&src) {
                if script.get(1).is_some_and(|s| s.as_str().contains("module")) {
                    continue;
                }
                let body = script.get(2).unwrap();
                // Only the page script declares template bindings. Ignore head
                // scripts and examples inside markup comments.
                if let Ok(parsed) = &page
                    && parsed.script.as_ref().map(|(_, at)| *at) != Some(body.start())
                {
                    continue;
                }
                doc.script(body.as_str(), body.start(), Some(&lib));
            }
            if let Ok(page) = page {
                doc.nodes(&page.nodes);
            } else {
                // Never silently skip a broken caller in a multi-file edit.
                doc.index.spreads.insert(file.clone());
                doc.index.spreads.extend(doc.imports.into_values());
            }
        }
        result
    }
    fn hit(&self, file: &Path, at: usize) -> Option<&Hit> {
        self.hits
            .iter()
            .find(|h| h.location.file == file && (h.location.start..=h.location.end).contains(&at))
    }
    fn declaration(&self, id: &Symbol) -> Option<&Hit> {
        let mut local = self
            .hits
            .iter()
            .filter(|h| h.symbol == *id && h.location.file == id.file);
        local
            .clone()
            .find(|h| h.kind == Kind::Declaration)
            .or_else(|| {
                // Inferred component properties are declared by first use.
                local
                    .next()
                    .filter(|_| id.file.ancestors().any(|p| p.ends_with("src/lib")))
            })
    }
    fn safe(&self, id: &Symbol) -> bool {
        self.declaration(id).is_some()
            && !self.blocked.contains(id)
            && (id.local.is_some() || !self.spreads.contains(&id.file))
    }
}

pub fn references(
    root: &Path,
    file: &Path,
    buffers: &Buffers,
    at: usize,
    include_declaration: bool,
) -> Vec<Location> {
    let index = Index::build(root, buffers);
    let Some(hit) = index.hit(file, at) else {
        return vec![];
    };
    let Some(decl) = index.declaration(&hit.symbol) else {
        return vec![];
    };
    let mut locations = index
        .hits
        .iter()
        .filter(|h| h.symbol == hit.symbol && (include_declaration || h.location != decl.location))
        .map(|h| h.location.clone())
        .collect::<Vec<_>>();
    locations.sort_by(|a, b| (&a.file, a.start).cmp(&(&b.file, b.start)));
    locations.dedup();
    locations
}

pub fn prepare_rename(root: &Path, file: &Path, buffers: &Buffers, at: usize) -> Option<Location> {
    let index = Index::build(root, buffers);
    let h = index.hit(file, at)?;
    index.safe(&h.symbol).then(|| h.location.clone())
}

fn valid_name(name: &str) -> bool {
    if !parse::is_ident(name) || name.starts_with('$') {
        return false;
    }
    let arena = oxc_allocator::Allocator::default();
    let snippet = format!("let {name};");
    let parsed = oxc_parser::Parser::new(&arena, &snippet, SourceType::mjs()).parse();
    parsed.errors.is_empty()
        && oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program)
            .errors
            .is_empty()
}

fn shorthand_range(loc: &Location, buffers: &Buffers) -> Option<Location> {
    let src = read(Some(buffers), &loc.file).ok()?;
    let start = src.get(..loc.start)?.trim_end().strip_suffix('{')?.len();
    let end = src.len() - src.get(loc.end..)?.trim_start().strip_prefix('}')?.len();
    Some(Location {
        file: loc.file.clone(),
        start,
        end,
    })
}

pub fn rename(
    root: &Path,
    file: &Path,
    buffers: &Buffers,
    at: usize,
    new: &str,
) -> Result<Vec<Edit>, String> {
    if !valid_name(new) {
        return Err("Use a valid identifier".into());
    }
    let index = Index::build(root, buffers);
    let id = &index
        .hit(file, at)
        .ok_or("Select a local binding or component property")?
        .symbol;
    if !index.safe(id) {
        return Err(
            "Cannot safely rename this symbol. Check imports, spreads and incomplete callers."
                .into(),
        );
    }
    if new == id.name {
        return Ok(vec![]);
    }
    if index
        .hits
        .iter()
        .any(|h| h.symbol.file == id.file && h.symbol.name == new)
    {
        return Err(format!(
            "Renaming to `{new}` could shadow an existing binding or property"
        ));
    }
    let mut edits = BTreeMap::new();
    for h in index.hits.iter().filter(|h| &h.symbol == id) {
        let mut location = h.location.clone();
        let old = &id.name;
        let text = match h.kind {
            Kind::ObjectShorthand => format!("{old}: {new}"),
            Kind::BoundProp => format!("{new}={{{old}}}"),
            Kind::BoundValue => format!("{old}={{{new}}}"),
            Kind::ValueShorthand | Kind::PropShorthand => {
                location = shorthand_range(&location, buffers)
                    .ok_or("Cannot reliably expand this shorthand")?;
                if h.kind == Kind::ValueShorthand {
                    format!("{old}={{{new}}}")
                } else {
                    format!("{new}={{{old}}}")
                }
            }
            _ => new.into(),
        };
        edits.insert(
            (location.file.clone(), location.start),
            Edit { location, text },
        );
    }
    Ok(edits.into_values().collect())
}

pub fn expand_shorthand(root: &Path, file: &Path, buffers: &Buffers, at: usize) -> Option<Edit> {
    let index = Index::build(root, buffers);
    let h = index
        .hit(file, at)
        .or_else(|| index.hit(file, at.checked_add(1)?))?;
    let location = match h.kind {
        Kind::PropShorthand | Kind::ValueShorthand => shorthand_range(&h.location, buffers)?,
        Kind::BoundProp => h.location.clone(),
        _ => return None,
    };
    let name = &h.symbol.name;
    Some(Edit {
        location,
        text: format!("{name}={{{name}}}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(files: &mut Buffers, edits: Vec<Edit>) {
        for edit in edits.into_iter().rev() {
            let Location { file, start, end } = edit.location;
            files
                .get_mut(&file)
                .unwrap()
                .replace_range(start..end, &edit.text);
        }
    }

    #[test]
    fn alias_rename_separates_the_public_key_from_the_local() {
        let root = Path::new("/virtual");
        let card = root.join("src/lib/Card.perk");
        let page = root.join("src/routes/index.perk");
        let component = r#"<script lang="ts">let { title: label = "A" }: { title?: string } = $props();</script><p>{label}</p>"#;
        let caller = r#"<script>import Card from "$lib/Card.perk";</script><Card title="B"/>"#;
        let mut files = Buffers::from([
            (card.clone(), component.into()),
            (page.clone(), caller.into()),
        ]);
        let edits = rename(
            root,
            &card,
            &files,
            component.find("label").unwrap(),
            "caption",
        )
        .unwrap();
        apply(&mut files, edits);
        assert_eq!(files[&page], caller);
        assert_eq!(files[&card], component.replace("label", "caption"));
        let edits = rename(
            root,
            &page,
            &files,
            caller.find("title").unwrap(),
            "heading",
        )
        .unwrap();
        apply(&mut files, edits);
        assert_eq!(files[&page], caller.replace("title", "heading"));
        assert_eq!(
            files[&card],
            component
                .replace("label", "caption")
                .replace("title", "heading")
        );
    }

    #[test]
    fn typed_props_cross_aliases_and_shadowed_names() {
        let root = Path::new("/virtual");
        let card = root.join("src/lib/Card.perk");
        let page = root.join("src/routes/index.perk");
        let component = r#"<!-- <script>let title = "";</script> -->
        <script lang="ts">
          type Props = { title: string, size: number };
          type Other = { title: string };
          let { title, size }: Props = $props();
          function f(title: string) { return title }
        </script>
        <h2>{title}</h2>
        {#each items as title}<p>{title}</p>{/each}
        <button onclick={event => choose(title)}>pick</button>"#;
        let caller = r#"<script>import Alias from "$lib/Card.perk"; import Other from "$lib/Other.perk"; let title=$state("a");</script>
        <Alias {title} size={1}/><Other title={title}/><Alias title="title" size={2}/>"#;
        let mut files = Buffers::from([
            (card.clone(), component.into()),
            (page.clone(), caller.into()),
        ]);
        let pos = component.find("title,").unwrap();
        let refs = references(root, &card, &files, pos, false);
        assert_eq!(refs.len(), 5, "{refs:?}");
        assert!(rename(root, &card, &files, pos, "event").is_err());
        assert!(rename(root, &card, &files, pos, "size").is_err());
        assert!(rename(root, &card, &files, pos, "let").is_err());
        let edits = rename(root, &card, &files, pos, "heading").unwrap();
        apply(&mut files, edits);
        assert!(files[&page].contains(r#"<Alias heading={title} size={1}/><Other title={title}/><Alias heading="title" size={2}/>"#));
        let changed = &files[&card];
        assert!(changed.contains("type Props = { heading: string"));
        assert!(changed.contains("type Other = { title: string"));
        assert!(changed.contains("let { heading, size }"));
        assert!(changed.contains("function f(title: string) { return title }"));
        assert!(changed.contains("<h2>{heading}</h2>"));
        assert!(changed.contains("choose(heading)"));
        assert!(changed.contains("as title}<p>{title}"));
    }

    #[test]
    fn renaming_a_local_preserves_property_and_object_keys() {
        let root = Path::new("/virtual");
        let page = root.join("src/routes/index.perk");
        let src = r#"<script>import Card from "$lib/Card.perk"; let name=$state("N"); function get(){return {name}}</script>
        <Card {name}/><p>{user.name} {name}</p>
        {#each users as name (name.id)}<p>{name.text}</p>{/each}"#;
        let mut files = Buffers::from([(page.clone(), src.into())]);
        let edits = rename(root, &page, &files, src.find("name=").unwrap(), "person").unwrap();
        apply(&mut files, edits);
        assert!(files[&page].contains("return {name: person}"));
        assert!(files[&page].contains("<Card name={person}/><p>{user.name} {person}</p>"));
        let edits = rename(
            root,
            &page,
            &files,
            files[&page].find("name (").unwrap(),
            "row",
        )
        .unwrap();
        apply(&mut files, edits);
        assert!(files[&page].contains("as row (row.id)}<p>{row.text}"));
    }

    #[test]
    fn bindings_and_uncertain_callers() {
        let root = Path::new("/virtual");
        let page = root.join("src/routes/index.perk");
        let card = root.join("src/lib/Card.perk");
        let src =
            r#"<script>import Label from "$lib/Card.perk";</script><Label bind:value={value}/>"#;
        let mut files = Buffers::from([
            (page.clone(), src.into()),
            (
                card.clone(),
                "<script>let { value = $bindable() }=$props()</script><p>{value}</p>".into(),
            ),
        ]);
        let mut bare = files.clone();
        bare.insert(
            page.clone(),
            src.replace("bind:value={value}", "bind:value"),
        );
        let edits = rename(root, &page, &bare, src.find("value=").unwrap(), "label").unwrap();
        apply(&mut bare, edits);
        assert!(bare[&page].contains("bind:label={value}"));
        let edits = rename(root, &page, &files, src.find("value=").unwrap(), "label").unwrap();
        apply(&mut files, edits);
        assert!(files[&page].contains("bind:label={value}"));
        files.insert(page.clone(), src.replace("bind:value={value}", "{...obj}"));
        assert!(
            rename(
                root,
                &card,
                &files,
                files[&card].find("label").unwrap(),
                "title"
            )
            .is_err()
        );
    }
}
