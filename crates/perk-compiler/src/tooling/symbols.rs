use super::{Buffers, analyze, read};
use crate::{component, native, resolvers::Resolvers, script};
use oxc_span::{GetSpan, SourceType};
use regex::Regex;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub file: PathBuf,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Debug)]
pub struct Completion {
    pub label: String,
    pub detail: String,
    pub target: Option<Location>,
}
type Table = BTreeMap<String, Completion>;

fn add(out: &mut Table, name: &str, detail: &str, file: &Path, at: usize) {
    out.insert(
        name.into(),
        Completion {
            label: name.into(),
            detail: detail.into(),
            target: Some(Location {
                file: file.to_owned(),
                start: at,
                end: at + name.len(),
            }),
        },
    );
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}
fn token(src: &str, at: usize) -> (usize, usize) {
    let start = src[..at].trim_end_matches(word).len();
    let end = src.len() - src[at..].trim_start_matches(word).len();
    (start, end)
}

// Resolve script bindings with the same lexical scope graph used by codegen.
// A partial template can still have a complete script.
fn bindings(
    out: &mut Table,
    path: &Path,
    body: &str,
    base: usize,
    at: usize,
    include_root: bool,
) -> std::collections::BTreeSet<String> {
    let mut shadowed = std::collections::BTreeSet::new();
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, body, SourceType::ts()).parse();
    let model = oxc_semantic::SemanticBuilder::new()
        .build(&parsed.program)
        .semantic;
    let scopes = model.scoping();
    let mut symbols = vec![];
    for id in scopes.symbol_ids() {
        let scope = scopes.symbol_scope_id(id);
        let root = scope == scopes.root_scope_id();
        if root && !include_root {
            continue;
        }
        if !root {
            let range = model.nodes().kind(scopes.get_node_id(scope)).span();
            if at < base + range.start as usize || at >= base + range.end as usize {
                continue;
            }
        }
        symbols.push((scopes.scope_ancestors(scope).count(), id));
    }
    symbols.sort_by_key(|(depth, _)| *depth);
    for (_, id) in symbols {
        let name = scopes.symbol_name(id);
        if scopes.symbol_scope_id(id) != scopes.root_scope_id() {
            shadowed.insert(name.to_owned());
        }
        let start = base + scopes.symbol_span(id).start as usize;
        add(out, name, "local binding", path, start);
    }
    shadowed
}

fn members(
    root: &Path,
    path: &Path,
    buffers: &Buffers,
    src: &str,
    start: usize,
    end: usize,
) -> BTreeMap<String, crate::codegen::Shape> {
    // During "data." completion the parser needs a valid final segment.
    // A sentinel selects no other fields in the resolver.
    if start == end {
        let mut overlay = buffers.clone();
        let mut repaired = src.to_string();
        repaired.insert_str(start, "__perk_cursor");
        overlay.insert(path.to_owned(), repaired);
        analyze(root, path, &overlay)
    } else {
        analyze(root, path, buffers)
    }
}

pub(super) static SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<script(\s[^>]*)?>(.*?)(?:</script>|$)").unwrap());
static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<DataSource\b[^>]*>|</DataSource\s*>|\{#each\s+[^}]*\}|\{/each\}|\{#if\b[^}]*\}|\{/if\}|\{:else[^}]*\}|\{@const\s+[^}]*\}").unwrap()
});
static SOURCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"source\s*=\s*\{\s*(\w+)").unwrap());
static LET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"let:(\w+)").unwrap());
static EACH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{#each\s+([\w.]+)\s+as\s+(\w+)(?:\s*,\s*(\w+))?").unwrap());
static CONST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{@const\s+(\w+)").unwrap());
static COMPONENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<([A-Z]\w*)\s").unwrap());

fn locals(path: &Path, before: &str, out: &mut Table, aliases: &mut BTreeMap<String, String>) {
    let mut stack = vec![];
    for m in BLOCK.find_iter(before) {
        let text = m.as_str();
        if text.starts_with("</") || text.starts_with("{/") || text.starts_with("{:") {
            if let Some((names, imports)) = stack.pop() {
                *out = names;
                *aliases = imports
            }
            if text.starts_with("{:") {
                stack.push((out.clone(), aliases.clone()))
            }
            continue;
        }
        if text.ends_with("/>") {
            continue;
        }
        if !text.starts_with("{@") {
            stack.push((out.clone(), aliases.clone()))
        }
        let mut bind = |name: regex::Match, detail: &str, value: Option<String>| {
            add(out, name.as_str(), detail, path, m.start() + name.start());
            aliases.remove(name.as_str());
            if let Some(value) = value {
                aliases.insert(name.as_str().to_string(), value);
            }
        };
        if let (Some(src), Some(local)) = (SOURCE.captures(text), LET.captures(text)) {
            bind(
                local.get(1).unwrap(),
                "source binding",
                Some(src[1].to_owned()),
            );
        } else if let Some(parts) = EACH.captures(text) {
            bind(
                parts.get(2).unwrap(),
                "list item",
                Some(parts[1].to_owned()),
            );
            if let Some(index) = parts.get(3) {
                bind(index, "index", None)
            }
        } else if let Some(parts) = CONST.captures(text) {
            bind(parts.get(1).unwrap(), "template constant", None)
        }
    }
}

// Complete only the current directory and keep imports on the same client.
fn component_paths(routes: &Path, path: &Path, buffers: &Buffers, before: &str) -> Option<Table> {
    let (_, tail) = before.rsplit_once("from")?;
    let spec = tail.trim_start().strip_prefix(['\'', '"'])?;
    if spec.contains(['\'', '"', '\n']) {
        return None;
    }
    let (dir, _) = spec.rsplit_once('/')?;
    let prefix = format!("{dir}/");
    let placeholder = component::resolve(
        path,
        &format!("{prefix}file.perk"),
        &component::lib_dir(routes),
        0,
    )
    .ok()?;
    let parent = placeholder.parent()?;
    let mut result = Table::new();
    if !parent.starts_with(routes.parent()?) {
        return Some(result);
    }
    let disk = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path());
    for file in disk.chain(
        buffers
            .keys()
            .filter(|p| p.parent() == Some(parent))
            .cloned(),
    ) {
        if file == path || file.is_symlink() {
            continue;
        }
        let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file.is_dir() {
            let label = format!("{name}/");
            result.insert(
                label.clone(),
                Completion {
                    label,
                    detail: "directory".into(),
                    target: None,
                },
            );
        } else if name.ends_with(".perk")
            && native::is_native_file(path) == native::is_native_file(&file)
        {
            add(&mut result, name, "component", &file, 0);
        }
    }
    Some(result)
}

fn lookup(root: &Path, path: &Path, buffers: &Buffers, at: usize, def: bool) -> Table {
    let mut names = Table::new();
    let Ok(src) = read(Some(buffers), path) else {
        return names;
    };
    if !src.is_char_boundary(at) {
        return names;
    }
    let (start, end) = token(&src, at);
    let before = &src[..start];
    let routes = root.join("src/routes");
    if !def && let Some(paths) = component_paths(&routes, path, buffers, before) {
        return paths;
    }
    let types = Resolvers::with_buffers(root, buffers);
    let mut aliases = BTreeMap::new();
    let mut imports = vec![];
    if let Ok(rel) = path.strip_prefix(&routes)
        && let Ok((_, params)) = crate::route_info(&native::route_rel(rel))
    {
        for name in params {
            add(&mut names, &name, "route parameter", path, 0)
        }
    }
    for caps in SCRIPT.captures_iter(&src) {
        if caps.get(1).is_some_and(|s| s.as_str().contains("module")) {
            continue;
        }
        let body = caps.get(2).unwrap();
        let shadowed = bindings(&mut names, path, body.as_str(), body.start(), at, true);
        if let Ok(parsed) = script::parse(body.as_str(), body.start()) {
            imports = parsed
                .components
                .into_iter()
                .filter(|c| !shadowed.contains(&c.name))
                .collect();
            for source in parsed.source_imports {
                // A function parameter may shadow a resolver import.
                if shadowed.contains(&source.local) {
                    continue;
                }
                aliases.insert(source.local.clone(), source.name.clone());
                if let Some(field) = types.functions.get(&source.name) {
                    add(
                        &mut names,
                        &source.local,
                        "Rust resolver",
                        &field.path,
                        field.offset,
                    );
                    if let Some(target) =
                        names.get_mut(&source.local).and_then(|c| c.target.as_mut())
                    {
                        target.end = field.end
                    }
                }
            }
        }
        if body.range().contains(&at)
            && before
                .rsplit_once("import")
                .is_some_and(|(_, tail)| tail.contains('{') && !tail.contains('}'))
        {
            for (name, field) in &types.functions {
                add(&mut names, name, "Rust resolver", &field.path, field.offset)
            }
        }
    }
    let tag = before
        .rfind('<')
        .map(|i| &before[i..])
        .filter(|text| !text.contains('>'));
    let component_tag = tag
        .and_then(|s| COMPONENT.captures(s))
        .map(|c| c[1].to_owned());
    for import in imports {
        let Ok(file) =
            component::resolve(path, &import.spec, &component::lib_dir(&routes), import.pos)
        else {
            continue;
        };
        if component_tag.as_ref() == Some(&import.name)
            && tag.is_some_and(|s| s.matches('{').count() == s.matches('}').count())
        {
            let root_import = component::CompImport {
                name: import.name,
                spec: import.spec,
                path: file.clone(),
                pos: import.pos,
            };
            let set = component::load(
                &routes,
                &[(path.to_owned(), root_import)],
                &mut String::new(),
                Some(buffers),
            );
            let mut props = Table::new();
            if let Some(c) = set.by_path.get(&file) {
                for prop in &c.props {
                    let offset = c
                        .src
                        .match_indices(prop)
                        .find(|(i, _)| token(&c.src, *i) == (*i, *i + prop.len()))
                        .map_or(0, |(i, _)| i);
                    add(&mut props, prop, "component prop", &file, offset);
                }
            }
            return props;
        }
        add(&mut names, &import.name, "component", &file, 0);
    }
    if !SCRIPT
        .captures_iter(&src)
        .any(|c| c.get(2).unwrap().range().contains(&at))
    {
        locals(path, before, &mut names, &mut aliases);
        if let Ok(page) = crate::parse::parse_file(path, &src) {
            super::accessibility::visit(&page.nodes, false, &mut |element, _| {
                for attr in &element.attrs {
                    if let crate::parse::AttrValue::Handler { js, pos } = &attr.value
                        && (*pos..*pos + js.len()).contains(&at)
                        && src.get(*pos..*pos + js.len()) == Some(js.as_str())
                    {
                        let mut inner = Table::new();
                        bindings(&mut inner, path, js, *pos, at, false);
                        for (name, item) in inner {
                            aliases.remove(&name);
                            names.insert(name, item);
                        }
                    }
                }
            });
        }
    }
    if let Some(prefix) = before.strip_suffix('.') {
        let prefix = prefix.strip_suffix('?').unwrap_or(prefix);
        let mut expr = prefix[prefix
            .trim_end_matches(|c| word(c) || c == '.' || c == '?')
            .len()..]
            .replace("?.", ".");
        for _ in 0..aliases.len() + 1 {
            let head = expr.split('.').next().unwrap_or_default();
            let Some(next) = aliases.get(head) else { break };
            if next == head {
                break;
            }
            expr = format!("{next}{}", &expr[head.len()..]);
        }
        let mut parts = expr.split('.');
        let source = parts.next().unwrap_or_default();
        let fields = parts.collect::<Vec<_>>();
        let mut ty = types.functions.get(source).map(|f| &f.ty);
        for key in &fields {
            ty = ty.and_then(|t| types.field(t, key)).map(|f| &f.ty)
        }
        let mut result = Table::new();
        if def {
            let name = &src[start..end];
            if let Some(field) = ty.and_then(|t| types.field(t, name)) {
                add(&mut result, name, "Rust field", &field.path, field.offset);
                if let Some(target) = result.get_mut(name).and_then(|c| c.target.as_mut()) {
                    target.end = field.end;
                }
            }
            return result;
        }
        let shapes = members(root, path, buffers, &src, start, end);
        let mut shape = shapes.get(source);
        for key in fields {
            shape = shape.and_then(|s| s.fields.get(key))
        }
        if let Some(shape) = shape {
            for name in shape
                .fields
                .keys()
                .filter(|s| s.as_str() != "__perk_cursor")
            {
                let field = ty.and_then(|t| types.field(t, name));
                let detail = field
                    .and_then(|f| f.ty.scalar())
                    .unwrap_or("projected field");
                result.insert(
                    name.clone(),
                    Completion {
                        label: name.clone(),
                        detail: detail.into(),
                        target: None,
                    },
                );
            }
        }
        return result;
    }
    if before.ends_with('<') {
        let tags = if native::is_native_file(path) {
            native::WIDGETS
        } else {
            &[
                "DataSource",
                "input",
                "button",
                "form",
                "label",
                "section",
                "div",
                "span",
                "p",
                "a",
            ] as &[&str]
        };
        for tag in tags {
            names.entry(tag.to_string()).or_insert(Completion {
                label: tag.to_string(),
                detail: "element".into(),
                target: None,
            });
        }
    }
    names
}

pub fn complete(root: &Path, path: &Path, buffers: &Buffers, at: usize) -> Vec<Completion> {
    lookup(root, path, buffers, at, false)
        .into_values()
        .collect()
}

pub fn definition(root: &Path, path: &Path, buffers: &Buffers, at: usize) -> Option<Location> {
    let text = read(Some(buffers), path).ok()?;
    if !text.is_char_boundary(at) {
        return None;
    }
    if let Some(body) = SCRIPT
        .captures_iter(&text)
        .filter_map(|c| c.get(2))
        .find(|m| m.range().contains(&at))
        && let Ok(parsed) = script::parse(body.as_str(), body.start())
    {
        for import in parsed.components {
            if let Some(i) = text[import.pos..].find(&import.spec)
                && (import.pos + i..import.pos + i + import.spec.len()).contains(&at)
            {
                let file =
                    component::resolve(path, &import.spec, &root.join("src/lib"), import.pos)
                        .ok()?;
                return Some(Location {
                    file,
                    start: 0,
                    end: 0,
                });
            }
        }
    }
    let (start, end) = token(&text, at);
    lookup(root, path, buffers, at, true)
        .remove(&text[start..end])?
        .target
}
