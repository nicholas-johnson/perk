//! Shared components.
//!
//! A page or layout imports one with `import Header from "$lib/Header.perk"`
//! (a file in `src/lib`, next to `src/routes`) or a relative path ending in
//! `.perk`. The tag `<Header>` is replaced with the component's template.
//! Props are the attributes the component reads. `<slot />` receives the
//! tag's children, and `<slot name="title" />` receives children marked
//! `slot="title"`. The first use of a component on a page keeps its
//! `$state` names. Each further use gets its own copy, prefixed so the
//! instances do not share. A top-level `let name = literal` is the default
//! for a prop. An event attribute on the tag is placed on the component's
//! root element.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::Diag;
use crate::expr::Expr;
use crate::parse::{Attr, AttrValue, Node, Part};
use crate::script::{self, ComponentImport};

#[derive(Clone)]
pub struct CompImport {
    pub name: String,
    pub path: PathBuf,
    pub spec: String,
    pub pos: usize,
}

pub struct Component {
    #[allow(dead_code)]
    pub path: PathBuf,
    pub display: String,
    pub src: String,
    pub nodes: Vec<Node>,
    pub script_body: String,
    native_functions: String,
    pub style: Option<String>,
    pub style_global: bool,
    pub style_at: Option<usize>,
    /// `$state` names declared in this file, in source order.
    pub state: Vec<String>,
    /// Those names with the literal they start from.
    pub state_init: Vec<(String, Expr)>,
    /// `let name = literal` used when the parent omits the prop.
    pub defaults: BTreeMap<String, Expr>,
    /// Names the template reads that are not state or a local binding.
    pub props: BTreeSet<String>,
    bindable: BTreeSet<String>,
    locals: BTreeMap<String, String>,
    rest: Option<String>,
    /// Names that really contribute to rendered markup, excluding callbacks.
    data_props: BTreeSet<String>,
    /// Identifiers handlers read that are not state or a local binding.
    pub handler_names: BTreeSet<String>,
    /// State names in this component and the ones it inlines.
    pub protected: BTreeSet<String>,
    /// An unnamed `<slot />`.
    pub default_slot: bool,
    /// `<slot name="…">` names, each once.
    pub named_slots: BTreeSet<String>,
    pub imports: Vec<CompImport>,
    /// Nested components first, then this file. Filled by [`Set::inline`].
    pub chain: Vec<PathBuf>,
}

pub struct Set {
    pub by_path: BTreeMap<PathBuf, Component>,
    /// How many times each component has been used on the page being expanded.
    uses: RefCell<BTreeMap<PathBuf, u32>>,
    /// Extra `$state` declarations for the second and later uses.
    scripts: RefCell<String>,
    targets: RefCell<Vec<(String,usize)>>,
}

/// `$lib` is the `lib` directory next to the routes directory (`src/lib`
/// when routes live in `src/routes`).
pub fn lib_dir(routes_dir: &Path) -> PathBuf {
    routes_dir.parent().unwrap_or(routes_dir).join("lib")
}

pub fn display_path(routes_dir: &Path, path: &Path) -> String {
    let root = routes_dir.parent().unwrap_or(routes_dir);
    if let Ok(rel) = path.strip_prefix(root) { if root.file_name().is_some_and(|n| n == "src") { format!("src/{}", rel.display()) } else { rel.display().to_string() } } else { path.display().to_string() }
}

pub fn resolve(from_file: &Path, spec: &str, lib: &Path, pos: usize) -> Result<PathBuf, Diag> {
    let path = if let Some(rest) = spec.strip_prefix("$lib/") {
        if rest.is_empty() || rest.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
            return Err(Diag::new(pos, format!("`{spec}` is not a path inside `$lib`")).help("`$lib` is `src/lib`, next to `src/routes`. Write `$lib/Header.perk` or `$lib/ui/Card.perk`"));
        }
        lib.join(rest)
    } else if spec.starts_with("./") || spec.starts_with("../") {
        normalize(&from_file.parent().unwrap_or(Path::new("")).join(spec))
    } else {
        return Err(Diag::new(pos, format!("`{spec}` is not a component path")).help("use `$lib/Header.perk` for a file in `src/lib`, or a relative path ending in `.perk`"));
    };
    if path.extension().is_none_or(|e| e != "perk") {
        return Err(Diag::new(pos, format!("`{spec}` is not a component path")).help("component files end in `.perk`"));
    }
    Ok(path)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Loads every component reachable from `roots` (route-file imports).
/// Nodes are still in each file's own coordinates; the caller shifts them
/// into the diagnostic buffer and then calls [`Set::inline`].
pub fn load(routes_dir: &Path, roots: &[(PathBuf, CompImport)], errors: &mut String, buffers: Option<&crate::tooling::Buffers>) -> Set {
    load_with_assets(routes_dir, roots, errors, buffers, &mut crate::assets::Pipeline::new(true))
}

pub fn load_with_assets(routes_dir: &Path, roots: &[(PathBuf, CompImport)], errors: &mut String, buffers: Option<&crate::tooling::Buffers>, assets: &mut crate::assets::Pipeline) -> Set {
    let mut loader = Loader { routes_dir, lib: lib_dir(routes_dir), buffers, assets };
    let mut by_path = BTreeMap::new();
    let mut stack = Vec::new();
    for (from, import) in roots {
        let as_script = ComponentImport { name: import.name.clone(), spec: import.spec.clone(), pos: import.pos };
        if let Err(d) = load_one(&mut loader, from, &as_script, Some(import.path.clone()), &mut by_path, &mut stack, errors) {
            errors.push_str(&d);
        }
    }
    Set { by_path, uses: RefCell::new(BTreeMap::new()), scripts: RefCell::new(String::new()), targets: RefCell::default() }
}

struct Loader<'a> {
    assets: &'a mut crate::assets::Pipeline,
    routes_dir: &'a Path,
    lib: PathBuf,
    buffers: Option<&'a crate::tooling::Buffers>,
}

fn load_one(loader: &mut Loader<'_>, from: &Path, import: &ComponentImport, resolved: Option<PathBuf>, by_path: &mut BTreeMap<PathBuf, Component>, stack: &mut Vec<PathBuf>, errors: &mut String) -> Result<(), String> {
    let (routes_dir, lib, buffers) = (loader.routes_dir, loader.lib.as_path(), loader.buffers);
    let path = match resolved {
        Some(path) => path,
        None => resolve(from, &import.spec, lib, import.pos).map_err(|d| {
            let src = crate::tooling::read(buffers, from).unwrap_or_default();
            let display = display_path(routes_dir, from);
            d.render(&display, &src)
        })?,
    };
    if let Some(d) = crate::native::client_mismatch(from, &path, &import.spec, import.pos) {
        let src = crate::tooling::read(buffers, from).unwrap_or_default();
        return Err(d.render(&display_path(routes_dir, from), &src));
    }
    if stack.iter().any(|p| p == &path) {
        let cycle = stack_display(routes_dir, stack, &path);
        let src = crate::tooling::read(buffers, from).unwrap_or_default();
        let d = Diag::new(import.pos, format!("component cycle: {cycle}")).help("a component cannot import itself, even through another component");
        return Err(d.render(&display_path(routes_dir, from), &src));
    }
    if by_path.contains_key(&path) {
        return Ok(());
    }
    let src = match crate::tooling::read(buffers, &path) {
        Ok(s) => s,
        Err(e) => {
            let from_src = crate::tooling::read(buffers, from).unwrap_or_default();
            let d = Diag::new(import.pos, format!("cannot read component `{}`", import.spec)).help(format!("{e}. `$lib` is `src/lib`, next to `src/routes`"));
            return Err(d.render(&display_path(routes_dir, from), &from_src));
        }
    };
    let display = display_path(routes_dir, &path);
    let mut page = match crate::parse::parse_file(&path, &src) {
        Ok(p) => p,
        Err(d) => return Err(d.render(&display, &src)),
    };
    loader.assets.lower(routes_dir, &path, &mut page).map_err(|d| d.render(&display, &src))?;
    if let Some((body, pos)) = &page.module_script {
        if let Some(i) = body.find("export const prerender = true") {
            let d = Diag::new(pos + i, "`prerender` belongs on the page, not on a component");
            return Err(d.render(&display, &src));
        }
    }
    let slots = slot_positions(&page.nodes);
    let (default_slot, named_slots) = match check_component_slots(&slots) {
        Ok(s) => s,
        Err(d) => return Err(d.render(&display, &src)),
    };
    let aliases = crate::component_features::contexts(&mut page.script, true)
        .map_err(|d| d.render(&display,&src))?;
    if !aliases.is_empty() {
        rename_nodes(&mut page.nodes, &aliases, &mut vec![]);
    }
    let declared = if let Some((body, pos)) = &mut page.script {
        crate::composition::extract_props(body, *pos).map_err(|d| d.render(&display, &src))?
    } else { Default::default() };
    let parse_script = if crate::native::is_native_file(&path) { script::parse_native } else { script::parse };
    let mut native_functions = String::new();
    let (script_body, state, state_init, mut defaults, imports) = match &page.script {
        Some((body, pos)) => match parse_script(body, *pos) {
            Ok(s) => {
                let names = s.state.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
                let defaults = s.defaults.iter().cloned().collect::<BTreeMap<_, _>>();
                let body = if crate::native::is_native_file(&path) {
                    // Local declarations are instantiated at the call site, before substituting props.
                    let mut imports = String::new();
                    for import in &s.source_imports {
                        imports.push_str(&format!("import {{ {} as {} }} from \"$sources\";\n", import.name, import.local));
                    }
                    native_functions = s.rest.clone();
                    imports
                } else { script::without_components(body) };
                (body, names, s.state, defaults, s.components)
            }
            Err(d) => return Err(d.render(&display, &src)),
        },
        None => (String::new(), Vec::new(), Vec::new(), BTreeMap::new(), Vec::new()),
    };
    let state_set: BTreeSet<String> = state.iter().chain(aliases.values()).cloned().collect();
    let local_keys: BTreeMap<_, _> = declared.locals.iter()
        .map(|(key, local)| (local.clone(), key.clone())).collect();
    if let Some(conflict) = aliases.keys().find(|name| local_keys.contains_key(*name) || state.contains(*name) || declared.rest.as_ref() == Some(*name)) {
        return Err(Diag::new(0,format!("context name `{conflict}` is already declared")).render(&display, &src));
    }
    if let Some(name) = local_keys.keys().chain(declared.rest.iter()).find(|n| state_set.contains(*n)) {
        return Err(Diag::new(0, format!("prop `{name}` is also state")).render(&display, &src));
    }
    // Exclude valid rest forwarding sites from implicit prop inference.
    if let Some(rest) = &declared.rest {
        forward_rest(&mut page.nodes, rest, None, &mut vec![]).map_err(|d| d.render(&display, &src))?;
    }
    let (props, handlers) = free_names(&page.nodes, &state_set);
    if let Some(rest) = &declared.rest && (props.contains(rest) || handlers.contains(rest)) {
        return Err(Diag::new(0, format!("use rest props as `{{...{rest}}}` on an element or component")).render(&display, &src));
    }
    if let Some(key) = props.iter().chain(&handlers).find(|key| declared.names.contains(*key) && !local_keys.contains_key(*key)) {
        return Err(Diag::new(0, format!("prop `{key}` is bound locally as `{}`", declared.locals[key])).render(&display, &src));
    }
    let public = |local: String| local_keys.get(&local).cloned().unwrap_or(local);
    let data_props: BTreeSet<_> = props.into_iter().map(public).collect();
    let handler_names = handlers.into_iter().map(public).collect();
    let mut props = data_props.clone();
    props.extend(declared.names);
    defaults.extend(declared.defaults);
    // Insert before walking imports so a cycle can see this file.
    by_path.insert(
        path.clone(),
        Component {
            path: path.clone(),
            display: display.clone(),
            src,
            nodes: page.nodes,
            script_body,
            native_functions,
            style: page.style,
            style_global: page.style_global,
            style_at: page.style_at,
            state,
            state_init,
            defaults,
            props,
            data_props,
            bindable: declared.bindable,
            locals: declared.locals,
            rest: declared.rest,
            handler_names,
            protected: state_set,
            default_slot,
            named_slots,
            imports: Vec::new(),
            chain: vec![path.clone()],
        },
    );
    stack.push(path.clone());
    let mut resolved = Vec::new();
    for nested in imports {
        match load_one(loader, &path, &nested, None, by_path, stack, errors) {
            Ok(()) => {
                if let Ok(nested_path) = resolve(&path, &nested.spec, &loader.lib, nested.pos) {
                    resolved.push(CompImport { name: nested.name, path: nested_path, spec: nested.spec, pos: nested.pos });
                }
            }
            Err(msg) => errors.push_str(&msg),
        }
    }
    stack.pop();
    if let Some(c) = by_path.get_mut(&path) {
        c.imports = resolved;
    }
    Ok(())
}

fn stack_display(routes_dir: &Path, stack: &[PathBuf], next: &Path) -> String {
    let mut parts: Vec<String> = stack.iter().map(|p| format!("`{}`", display_path(routes_dir, p))).collect();
    parts.push(format!("`{}`", display_path(routes_dir, next)));
    parts.join(" imports ")
}

impl Set {
    /// Inlines nested components into each component body. Call after the
    /// caller has shifted every component's nodes into the diagnostic buffer.
    pub fn inline(&mut self, css_scope: bool) -> Result<(), Vec<Diag>> {
        let paths: Vec<PathBuf> = self.by_path.keys().cloned().collect();
        let mut done = BTreeSet::new();
        let mut diags = Vec::new();
        for path in paths {
            self.inline_rec(&path, css_scope, &mut done, &mut Vec::new(), &mut diags);
        }
        if diags.is_empty() { Ok(()) } else { Err(diags) }
    }

    fn inline_rec(&mut self, path: &Path, css_scope: bool, done: &mut BTreeSet<PathBuf>, stack: &mut Vec<PathBuf>, diags: &mut Vec<Diag>) {
        if done.contains(path) || !self.by_path.contains_key(path) {
            return;
        }
        if stack.iter().any(|p| p == path) {
            diags.push(Diag::new(0, "component cycle"));
            return;
        }
        stack.push(path.to_path_buf());
        let deps: Vec<PathBuf> = self.by_path.get(path).map(|c| c.imports.iter().map(|i| i.path.clone()).collect()).unwrap_or_default();
        for dep in &deps {
            self.inline_rec(dep, css_scope, done, stack, diags);
        }
        stack.pop();
        let mut chain = Vec::new();
        let mut protected = BTreeSet::new();
        for dep in &deps {
            if let Some(nested) = self.by_path.get(dep) {
                for p in &nested.chain {
                    if !chain.contains(p) {
                        if let Some(n) = self.by_path.get(p) {
                            protected.extend(n.state.iter().cloned());
                        }
                        chain.push(p.clone());
                    }
                }
            }
        }
        chain.push(path.to_path_buf());
        if let Some(c) = self.by_path.get_mut(path) {
            protected.extend(c.state.iter().cloned());
            c.chain = chain;
            c.protected = protected;
            if crate::native::is_native_file(path) {
                // Stamp before expansion so nested components and caller slots keep their own sheet.
                crate::css::stamp(&mut c.nodes, Some(c.style.as_deref().unwrap_or("")));
                if c.style_global {
                    diags.push(Diag::new(c.style_at.unwrap_or(0), "a native screen has no `<style global>`").help("write `Screen { padding: 16; }`. Selectors are a widget, or a widget and a class"));
                } else if let Some(style) = &c.style {
                    if let Err(d) = crate::native::check_style(style, c.style_at.unwrap_or(0)) {
                        diags.push(d);
                    }
                }
            } else if css_scope {
                if let Err(err) = crate::css::apply(&mut c.style, c.style_global, &mut c.nodes) {
                    let pos = c.style_at.unwrap_or(0) + err.pos;
                    diags.push(Diag::new(pos, err.msg).help("selectors are scoped to this file. Wrap one in `:global(...)`, or mark the block `<style global>`"));
                }
            }
        }
        done.insert(path.to_path_buf());
    }

    /// Replaces `<Name>` in a route file with that component's template.
    /// Returns `$state` declarations for the second and later uses on this page.
    pub fn expand(&self, nodes: &mut Vec<Node>, imports: &[CompImport], state: &[String], diags: &mut Vec<Diag>) -> String {
        self.uses.borrow_mut().clear();
        self.scripts.borrow_mut().clear();
        expand_nodes(nodes, imports, self, diags, &mut Vec::new());
        if !self.targets.borrow().is_empty() {
            let names = instance_names(imports,self,&self.scripts.borrow());
            for (name,pos) in self.targets.borrow_mut().drain(..) {
                if !state.contains(&name) && !names.contains(&name) && !name.starts_with(crate::component_features::PREFIX) {
                    diags.push(Diag::new(pos, format!("component binding `{name}` requires a writable $state variable")));
                }
            }
        }
        self.scripts.borrow().clone()
    }
}

/// The component `$state` names this file introduces: the first use keeps the
/// original name, and later uses are `let __name_k` lines in `prelude`.
fn instance_names(imports: &[CompImport], set: &Set, prelude: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for import in imports {
        let Some(comp) = set.by_path.get(&import.path) else { continue };
        for path in &comp.chain {
            if let Some(nested) = set.by_path.get(path) {
                if !crate::native::is_native_file(path) { names.extend(nested.state.iter().cloned()); }
            }
        }
    }
    for line in prelude.lines() {
        if let Some(name) = prelude_binding(line) {
            names.insert(name.to_owned());
        }
    }
    names
}

fn prelude_binding(line: &str) -> Option<&str> {
    line.trim().strip_prefix("let ")?.split([' ', '=']).next().filter(|n| !n.is_empty())
}

fn instance_root(name: &str) -> &str {
    let Some(rest) = name.strip_prefix("__") else { return name };
    let Some((root, suffix)) = rest.rsplit_once('_') else { return name };
    if !root.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) { root } else { name }
}

fn fresh_instance(name: &str, taken: &BTreeSet<String>) -> String {
    let root = instance_root(name);
    let mut k = 1u32;
    loop {
        let candidate = format!("__{root}_{k}");
        if !taken.contains(&candidate) {
            return candidate;
        }
        k += 1;
    }
}

fn state_init_js(set: &Set, imports: &[CompImport], name: &str) -> Option<String> {
    let root = instance_root(name);
    for import in imports {
        let Some(comp) = set.by_path.get(&import.path) else { continue };
        for path in &comp.chain {
            let Some(nested) = set.by_path.get(path) else { continue };
            if let Some((_, expr)) = nested.state_init.iter().find(|(n, _)| n == root) {
                return Some(expr_source(expr));
            }
        }
    }
    None
}

/// Renames this file's component `$state` when an outer file on the same
/// composed page already took the name. Each use keeps its own state.
/// `claimed` gains the names this file ends up with.
pub fn disambiguate(nodes: &mut [Node], prelude: &str, imports: &[CompImport], set: &Set, claimed: &mut BTreeSet<String>, own_state: &[String]) -> String {
    let names = instance_names(imports, set, prelude);
    let mut taken = claimed.clone();
    for n in own_state {
        taken.insert(n.clone());
    }
    let mut map = BTreeMap::new();
    for name in &names {
        if taken.contains(name) {
            let fresh = fresh_instance(name, &taken);
            taken.insert(fresh.clone());
            map.insert(name.clone(), fresh);
        } else {
            taken.insert(name.clone());
        }
    }
    if !map.is_empty() {
        rename_nodes(nodes, &map, &mut Vec::new());
    }
    let mut out = prelude.to_owned();
    for (from, to) in &map {
        if prelude.lines().any(|line| prelude_binding(line) == Some(from)) {
            out = script::rename_binding(&out, from, to);
        } else if let Some(init) = state_init_js(set, imports, from) {
            out.push_str(&format!("let {to} = $state({init});\n"));
        }
    }
    claimed.extend(own_state.iter().cloned());
    for name in &names {
        claimed.insert(map.get(name).cloned().unwrap_or_else(|| name.clone()));
    }
    out
}

fn expand_nodes(nodes: &mut Vec<Node>, imports: &[CompImport], set: &Set, diags: &mut Vec<Diag>, stack: &mut Vec<PathBuf>) {
    let mut i = 0;
    while i < nodes.len() {
        expand_inside(&mut nodes[i], imports, set, diags, stack);
        let rendered = match &nodes[i] {
            Node::Use { name, attrs, children, pos, .. } => render_use(name, attrs, children, *pos, imports, set, diags, stack),
            _ => None,
        };
        if let Some(rendered) = rendered {
            let mut rest = nodes.split_off(i);
            rest.remove(0);
            let n = rendered.len();
            nodes.extend(rendered);
            nodes.extend(rest);
            i += n;
        } else {
            i += 1;
        }
    }
}

fn expand_inside(node: &mut Node, imports: &[CompImport], set: &Set, diags: &mut Vec<Diag>, stack: &mut Vec<PathBuf>) {
    match node {
        Node::Element(e) => expand_nodes(&mut e.children, imports, set, diags, stack),
        Node::If { branches, els, .. } => {
            for (_, body) in branches {
                expand_nodes(body, imports, set, diags, stack);
            }
            if let Some(body) = els {
                expand_nodes(body, imports, set, diags, stack);
            }
        }
        Node::Each { body, .. } | Node::Source { body, .. } => expand_nodes(body, imports, set, diags, stack),
        Node::Use { children, .. } => expand_nodes(children, imports, set, diags, stack),
        Node::Text(_) | Node::Expr { .. } | Node::Slot { .. } | Node::Html(_) => {}
    }
}

fn render_use(name: &str, attrs: &[crate::parse::Attr], children: &[Node], pos: usize, imports: &[CompImport], set: &Set, diags: &mut Vec<Diag>, stack: &mut Vec<PathBuf>) -> Option<Vec<Node>> {
    let Some(import) = imports.iter().find(|i| i.name == name) else {
        let known: Vec<&str> = imports.iter().map(|i| i.name.as_str()).collect();
        let help =
            if known.is_empty() { format!("add `import {name} from \"$lib/{name}.perk\"`") } else { format!("this file imports {}. Add `import {name} from \"$lib/{name}.perk\"`, or use one of those tags", known.join(", ")) };
        diags.push(Diag::new(pos, format!("unknown component `<{name}>`")).help(help));
        return Some(Vec::new());
    };
    let Some(comp) = set.by_path.get(&import.path) else {
        diags.push(Diag::new(pos, format!("unknown component `<{name}>`")));
        return Some(Vec::new());
    };
    if stack.iter().any(|p| p == &comp.path) {
        diags.push(Diag::new(pos, "component cycle"));
        return Some(Vec::new());
    }
    let mut provided: BTreeMap<String, Expr> = BTreeMap::new();
    let mut callbacks = BTreeMap::new();
    let mut spread = None;
    let mut extras = Vec::new();
    let mut events: Vec<(String, String, usize)> = Vec::new();
    let mut carried_slot: Option<String> = None;
    for a in attrs {
        if let Some(prop) = a.name.strip_prefix("bind:") {
            if !comp.bindable.contains(prop) {
                diags.push(Diag::new(pos,format!("prop `{prop}` on <{name}> must declare $bindable()")));
                continue;
            }
            let target = match &a.value {
                AttrValue::Bare => Some(prop),
                AttrValue::Parts(parts) => match parts.as_slice() {
                    [Part::Expr(Expr::Path {root,segs,..})] if segs.is_empty() => Some(root.as_str()),
                    _ => None,
                },
                _ => None,
            };
            let Some(target) = target else {
                diags.push(Diag::new(pos, "component binding needs a single writable $state variable"));
                continue;
            };
            set.targets.borrow_mut().push((target.to_owned(),pos));
            if provided.insert(prop.to_owned(), Expr::Path {root:target.to_owned(),segs:vec![],pos}).is_some() {
                diags.push(Diag::new(pos,format!("duplicate binding `{prop}`")));
            }
            continue;
        }
        if comp.bindable.contains(&a.name) {
            diags.push(Diag::new(pos,format!("use bind:{} for the $bindable prop",a.name)));
            continue;
        }
        if a.name == "..." {
            if comp.rest.is_some() {
                diags.push(Diag::new(a.pos, "rest props need statically known keys").help("pass individual fields or spread a literal record"));
                continue;
            }
            if let AttrValue::Parts(parts) = &a.value
                && let [Part::Expr(e @ Expr::Path {..})] = parts.as_slice()
                && spread.is_none() {
                spread = Some(e);
            } else {
                diags.push(Diag::new(pos, "use one field path spread per component"));
            }
            continue;
        }
        if a.name == "slot" {
            match &a.value {
                AttrValue::Static(s) if is_slot_name(s) => {
                    if carried_slot.is_some() {
                        diags.push(Diag::new(pos, "prop `slot` is set twice"));
                        continue;
                    }
                    carried_slot = Some(s.clone());
                }
                AttrValue::Static(_) => diags.push(Diag::new(pos, "`slot` needs a name").help("write `slot=\"title\"`")),
                _ => diags.push(Diag::new(pos, "`slot` must be a string").help("write `slot=\"title\"`")),
            }
            continue;
        }
        if comp.rest.is_some() && !comp.props.contains(&a.name) && !comp.handler_names.contains(&a.name) {
            let lower = a.name.to_ascii_lowercase();
            if matches!(lower.as_str(), "style" | "srcdoc")
                || !lower.bytes().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
                || lower.starts_with("on") != matches!(a.value, AttrValue::Handler { .. }) {
                diags.push(Diag::new(a.pos, format!("cannot forward `{}` through rest props", a.name)));
            } else if extras.iter().any(|other: &Attr| other.name == a.name) {
                diags.push(Diag::new(a.pos, format!("prop `{}` is set twice on `<{name}>`", a.name)));
            } else {
                extras.push(a.clone());
            }
            continue;
        }
        if let AttrValue::Handler { js, pos: at } = &a.value {
            if comp.handler_names.contains(&a.name) && !comp.data_props.contains(&a.name) {
                if callbacks.insert(a.name.clone(), js.clone()).is_some() || provided.contains_key(&a.name) {
                    diags.push(Diag::new(*at, format!("duplicate callback `{}`", a.name)));
                }
            } else if a.name.starts_with("on") && !comp.props.contains(&a.name) {
                events.push((a.name.clone(), js.clone(), *at));
            } else {
                diags.push(Diag::new(*at, format!("callback `{}` must be used in a browser handler", a.name)));
            }
            continue;
        }
        if comp.protected.contains(&a.name) && !comp.locals.contains_key(&a.name) {
            diags.push(Diag::new(pos, format!("`{}` is `$state` in `{}`, not a prop", a.name, comp.display)));
            continue;
        }
        if provided.contains_key(&a.name) || callbacks.contains_key(&a.name) {
            diags.push(Diag::new(pos, format!("prop `{}` is set twice on `<{name}>`", a.name)));
            continue;
        }
        match &a.value {
            AttrValue::Bare => {
                diags.push(Diag::new(pos, format!("prop `{}` needs a value", a.name)).help(format!("write `{0}=\"…\"` or `{0}={{expr}}`", a.name)));
            }
            AttrValue::Static(s) => {
                provided.insert(a.name.clone(), Expr::Str(s.clone()));
            }
            AttrValue::Parts(parts) => match parts.as_slice() {
                [Part::Expr(e)] => {
                    provided.insert(a.name.clone(), e.clone());
                }
                _ => {
                    diags.push(Diag::new(pos, format!("prop `{}` must be a string or one `{{expression}}`", a.name)));
                }
            },
            AttrValue::Handler { .. } | AttrValue::Object { .. } => {}
        }
    }
    for prop in &comp.props {
        if provided.contains_key(prop) || callbacks.contains_key(prop) {
            continue;
        }
        if comp.bindable.contains(prop) {
            diags.push(Diag::new(pos, format!("missing bind:{prop} on <{name}>")));
            continue;
        }
        if let Some(Expr::Path {root, segs, pos}) = spread && comp.data_props.contains(prop) {
            let mut path = segs.clone();
            path.push(prop.clone());
            provided.insert(prop.clone(), Expr::Path { root: root.clone(), segs: path, pos: *pos });
            continue;
        }
        if let Some(default) = comp.defaults.get(prop) {
            provided.insert(prop.clone(), default.clone());
            continue;
        }
        diags.push(Diag::new(pos, format!("`<{name}>` needs a `{prop}` prop")).help(format!("write `<{name} {prop}=\"…\">` or `<{name} {prop}={{expr}}>`, or `let {prop} = \"…\"` in the component")));
    }
    for name_attr in provided.keys() {
        if !comp.props.contains(name_attr) && !comp.handler_names.contains(name_attr) {
            diags.push(Diag::new(attrs.iter().find(|a| a.name == *name_attr).map_or(pos, |a| a.pos), format!("`<{name}>` has no prop `{name_attr}`")).help("a prop is a name the component's template reads"));
        }
    }
    // Resolve public keys before substitution so swaps such as { a: b, b: a }
    // never overwrite one another. Only local names enter the component body.
    let local = |key: String| comp.locals.get(&key).cloned().unwrap_or(key);
    let provided: BTreeMap<_,_> = provided.into_iter().map(|(k, v)| (local(k), v)).collect();
    let callbacks = callbacks.into_iter().map(|(k, v)| (local(k), v)).collect();
    let mut nodes = comp.nodes.clone();
    let native = crate::native::is_native_file(&comp.path);
    let mut locals = BTreeMap::new();
    if native {
        let site: u32 = set.uses.borrow().values().sum();
        for (key, init) in &comp.state_init {
            let name = format!("__perkC{site}_{key}");
            locals.insert(key.clone(), name.clone());
            writeln_script(&mut set.scripts.borrow_mut(), &format!("let {name} = $state({});\n", expr_source(init)));
        }
        let mut symbols = locals.clone();
        // A typed action can write an explicitly bound prop, just like an
        // inline assignment. Only bind: targets can become writable symbols.
        for key in &comp.bindable {
            let local = local(key.clone());
            if let Some(Expr::Path {root, segs, ..}) = provided.get(&local)
                && segs.is_empty() {
                symbols.insert(local, root.clone());
            }
        }
        let body = &comp.native_functions;
        if !body.trim().is_empty() {
            let ts = script::tokenize(body, true).unwrap_or_default();
            let words: Vec<_> = ts.iter().map(|t| &body[t.start..t.end]).collect();
            for pair in words.windows(2) {
                if pair[0]=="function" {
                    symbols.insert(pair[1].into(),format!("__perkF{site}_{}",pair[1]));
                }
            }
            let mut script=body.clone();
            for (i,t) in ts.iter().enumerate().rev() {
                let Some(name)=symbols.get(words[i]) else {continue};
                let prev=i.checked_sub(1).map(|j|words[j]).unwrap_or("");
                let next=words.get(i+1).copied().unwrap_or("");
                if matches!(prev,"."|"?.") || next==":" {continue}
                let replacement=if matches!(prev,"{"|",") && matches!(next,","|"}"){
                    format!("{}: {name}",words[i])
                } else {name.clone()};
                script.replace_range(t.start..t.end,&replacement);
            }
            writeln_script(&mut set.scripts.borrow_mut(), &format!("{script}\n"));
        }
        rename_nodes(&mut nodes, &symbols, &mut Vec::new());
    }
    if let Err(d) = subst_nodes(&mut nodes, &provided, &callbacks, &comp.protected, &mut Vec::new()) {
        diags.push(d);
    }
    if let Some(rest) = &comp.rest
        && let Err(d) = forward_rest(&mut nodes, rest, Some(&extras), &mut vec![]) {
        diags.push(d);
    }
    if comp.default_slot || !comp.named_slots.is_empty() {
        let (mut named_kids, default_kids) = match partition_slots(children) {
            Ok(v) => v,
            Err(d) => {
                diags.push(d);
                return Some(Vec::new());
            }
        };
        if let Some(missing) = named_kids.keys().find(|k| !comp.named_slots.contains(*k)) {
            diags.push(Diag::new(pos, format!("`<{name}>` has no `<slot name=\"{missing}\">`")).help("add that slot, or remove `slot` from the child"));
            return Some(Vec::new());
        }
        if meaningful(&default_kids) && !comp.default_slot {
            diags.push(Diag::new(pos, format!("`<{name}>` has no `<slot>` for its contents")).help("put `<slot />` in the component where the children should go, or give each child a `slot` name"));
            return Some(Vec::new());
        }
        let mut default_kids = Some(default_kids);
        fill_slots(&mut nodes, &mut named_kids, &mut default_kids);
    } else if meaningful(children) {
        diags.push(Diag::new(pos, format!("`<{name}>` has no `<slot>` for its contents")).help("put `<slot />` in the component where the children should go, or remove the children"));
        return Some(Vec::new());
    }
    let nth = {
        let mut uses = set.uses.borrow_mut();
        let n = uses.entry(comp.path.clone()).or_insert(0);
        let nth = *n;
        *n += 1;
        nth
    };
    if !native && nth > 0 {
        let mut map = BTreeMap::new();
        for (state_name, init) in &comp.state_init {
            let renamed = format!("__{state_name}_{nth}");
            map.insert(state_name.clone(), renamed.clone());
            let _ = writeln_script(&mut set.scripts.borrow_mut(), &format!("let {renamed} = $state({});\n", expr_source(init)));
        }
        rename_nodes(&mut nodes, &map, &mut Vec::new());
    }
    stack.push(comp.path.clone());
    expand_nodes(&mut nodes, &comp.imports, set, diags, stack);
    stack.pop();
    if !events.is_empty() && !attach_events(&mut nodes, &events) {
        diags.push(Diag::new(pos, format!("`<{name}>` has no element to receive an event")).help("the event is placed on the component's root element"));
    }
    if let Some(slot) = carried_slot {
        if !stamp_slot(&mut nodes, &slot) {
            diags.push(Diag::new(pos, format!("`<{name}>` needs an element to carry `slot`")).help("the `slot` attribute is placed on the component's root element"));
        }
    }
    if native {
        // Compiler-only boundary. Never put a synthetic widget in the UI tree.
        let attrs = locals.into_iter().map(|(name, root)| Attr {
            name, pos, value: AttrValue::Parts(vec![Part::Expr(Expr::Path { root, segs: vec![], pos })])
        }).collect();
        nodes = vec![Node::Element(crate::parse::Element {
            id: 0, tag: format!("\0{name}"), attrs, children: nodes,
            pos, void: false, scope: crate::parse::ScopeMark::Plain,
        })];
    }
    if crate::testing::enabled() && !native {
        nodes.insert(0, Node::Text(format!("\0perk-test-component:{}", comp.display)));
        nodes.push(Node::Text("\0perk-test-component:".into()));
    }
    Some(nodes)
}

fn writeln_script(buf: &mut String, line: &str) {
    buf.push_str(line);
}

fn attach_events(nodes: &mut [Node], events: &[(String, String, usize)]) -> bool {
    for n in nodes {
        if let Node::Element(e) = n {
            for (name, js, pos) in events {
                e.attrs.push(crate::parse::Attr { pos: *pos, name: name.clone(), value: AttrValue::Handler { js: js.clone(), pos: *pos } });
            }
            return true;
        }
        let nested = match n {
            Node::If { branches, els, .. } => {
                let mut found = false;
                for (_, body) in branches {
                    found = attach_events(body, events) || found;
                }
                if let Some(body) = els {
                    found = attach_events(body, events) || found;
                }
                found
            }
            Node::Each { body, .. } | Node::Source { body, .. } => attach_events(body, events),
            _ => false,
        };
        if nested {
            return true;
        }
    }
    false
}

fn rename_nodes(nodes: &mut [Node], map: &BTreeMap<String, String>, bound: &mut Vec<String>) {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
            Node::Expr { expr, .. } => rename_expr(expr, map, bound),
            Node::Element(e) => {
                if e.tag == "Button" {
                    for a in &mut e.attrs {
                        if a.name == "result" && let AttrValue::Static(name) = &mut a.value
                            && let Some(to) = map.get(name) { *name = to.clone(); }
                    }
                }
                rename_attrs(&mut e.attrs, map, bound);
                rename_nodes(&mut e.children, map, bound);
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    rename_expr(cond, map, bound);
                    rename_nodes(body, map, bound);
                }
                if let Some(body) = els {
                    rename_nodes(body, map, bound);
                }
            }
            Node::Each { expr, key, item, index, body, .. } => {
                rename_expr(expr, map, bound);
                let n = bound.len();
                bound.push(item.clone());
                if let Some(i) = index {
                    bound.push(i.clone());
                }
                if let Some(k) = key {
                    rename_expr(k, map, bound);
                }
                rename_nodes(body, map, bound);
                bound.truncate(n);
            }
            Node::Source { args, bind, body, views, .. } => {
                if let Some(name) = &mut views.status && let Some(to) = map.get(name) { *name = to.clone(); }
                for (_, e) in args {
                    rename_expr(e, map, bound);
                }
                let n = bound.len();
                bound.push(bind.clone());
                if let Some(e) = &mut views.interval { rename_expr(e, map, bound); }
                rename_nodes(body, map, bound);
                bound.truncate(n);
            }
            Node::Use { attrs, children, .. } => {
                rename_attrs(attrs, map, bound);
                rename_nodes(children, map, bound);
            }
        }
    }
}

fn rename_attrs(attrs: &mut [crate::parse::Attr], map: &BTreeMap<String, String>, bound: &[String]) {
    for a in attrs {
        match &mut a.value {
            AttrValue::Parts(parts) => {
                for p in parts {
                    if let Part::Expr(e) = p {
                        rename_expr(e, map, bound);
                    }
                }
            }
            AttrValue::Handler { js, .. } => *js = rename_handler(js, map, bound),
            AttrValue::Object { entries } => entries.iter_mut().for_each(|(_, e)| rename_expr(e, map, bound)),
            _ => {}
        }
    }
}

fn rename_expr(expr: &mut Expr, map: &BTreeMap<String, String>, bound: &[String]) {
    match expr {
        Expr::Path { root, .. } => {
            if bound.iter().any(|b| b == root) {
                return;
            }
            if let Some(next) = map.get(root) {
                *root = next.clone();
            }
        }
        Expr::Cond(test, yes, no) => {
            for e in [test, yes, no] { rename_expr(e, map, bound); }
        }
        Expr::Math(_, inner) | Expr::Optional(inner) | Expr::Not(inner) => rename_expr(inner, map, bound),
        Expr::List(xs) => xs.iter_mut().for_each(|e| rename_expr(e, map, bound)),
        Expr::Obj(fs) => fs.iter_mut().for_each(|(_, e)| rename_expr(e, map, bound)),
        Expr::Bin(_, a, b) => {
            rename_expr(a, map, bound);
            rename_expr(b, map, bound);
        }
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null => {}
    }
}

fn rename_handler(js: &str, map: &BTreeMap<String, String>, bound: &[String]) -> String {
    let mut out = js.to_owned();
    for (from, to) in map {
        if bound.iter().any(|b| b == from) {
            continue;
        }
        out = script::rename_free(&out, from, to);
    }
    out
}

fn meaningful(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Text(t) => !t.trim().is_empty(),
        _ => true,
    })
}

pub(crate) fn subst_nodes(nodes: &mut [Node], props: &BTreeMap<String, Expr>, callbacks: &BTreeMap<String,String>, protected: &BTreeSet<String>, bound: &mut Vec<String>) -> Result<(), Diag> {
    for n in nodes {
        // Native status and result carry names. Forward writable props
        // through nested components just like bind:value.
        let forward = |name: &mut String| {
            if let Some(Expr::Path { root, segs, .. }) = props.get(name) && segs.is_empty() {
                *name = root.clone();
            }
        };
        if let Node::Element(e) = n && e.tag == "Button" {
            for a in &mut e.attrs {
                if a.name == "result" && let AttrValue::Static(name) = &mut a.value { forward(name); }
            }
        }
        match n {
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
            Node::Expr { expr, .. } => subst_expr(expr, props, protected, bound)?,
            Node::Element(crate::parse::Element {attrs, children, ..}) | Node::Use {attrs, children, ..} => {
                for a in attrs {
                    match &mut a.value {
                        AttrValue::Parts(parts) => {
                            for p in parts {
                                if let Part::Expr(e) = p {
                                    subst_expr(e, props, protected, bound)?;
                                }
                            }
                        }
                        AttrValue::Handler { js, pos } => {
                            *js = rewrite_handler(js, props, callbacks, bound, *pos)?;
                        }
                        AttrValue::Object { entries } => {
                            for (_, e) in entries.iter_mut() {
                                subst_expr(e, props, protected, bound)?;
                            }
                        }
                        AttrValue::Bare | AttrValue::Static(_) => {}
                    }
                }
                subst_nodes(children, props, callbacks, protected, bound)?;
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    subst_expr(cond, props, protected, bound)?;
                    subst_nodes(body, props, callbacks, protected, bound)?;
                }
                if let Some(body) = els {
                    subst_nodes(body, props, callbacks, protected, bound)?;
                }
            }
            Node::Each { expr, item, index, key, body, .. } => {
                subst_expr(expr, props, protected, bound)?;
                let n = bound.len();
                bound.push(item.clone());
                if let Some(i) = index {
                    bound.push(i.clone());
                }
                if let Some(k) = key { subst_expr(k, props, protected, bound)?; }
                subst_nodes(body, props, callbacks, protected, bound)?;
                bound.truncate(n);
            }
            Node::Source { body, bind, args, views, .. } => {
                if let Some(name) = &mut views.status { forward(name); }
                for (_, e) in args.iter_mut() {
                    subst_expr(e, props, protected, bound)?;
                }
                let n = bound.len();
                bound.push(bind.clone());
                if let Some(e) = &mut views.interval { subst_expr(e, props, protected, bound)?; }
                subst_nodes(body, props, callbacks, protected, bound)?;
                bound.truncate(n);
            }

        }
    }
    Ok(())
}

pub(crate) fn subst_expr(expr: &mut Expr, props: &BTreeMap<String, Expr>, protected: &BTreeSet<String>, bound: &[String]) -> Result<(), Diag> {
    match expr {
        Expr::Path { root, segs, pos } => {
            if bound.iter().any(|b| b == root) || !props.contains_key(root) {
                return Ok(());
            }
            if protected.contains(root) {
                return Err(Diag::new(*pos, format!("`{root}` is `$state` in a component, so it cannot be a prop")));
            }
            let mut parent = props[root].clone();
            if let Some(name) = parent.roots().iter().find(|n| bound.contains(n)) {
                return Err(Diag::new(*pos, format!("local `{name}` shadows the supplied component value")));
            }
            if segs.is_empty() {
                *expr = parent;
                return Ok(());
            }
            let mut path = &mut parent;
            while let Expr::Optional(inner) = path {
                path = inner;
            }
            if let Expr::Path { segs: parent_segs, .. } = path {
                parent_segs.extend(segs.iter().cloned());
                *expr = parent;
                Ok(())
            } else {
                Err(Diag::new(*pos, format!("prop `{root}` has no fields")).help("pass a field path, such as `user={data.author}`, or pass the field itself"))
            }
        }
        Expr::Cond(test, yes, no) => {
            for e in [test, yes, no] { subst_expr(e, props, protected, bound)?; }
            Ok(())
        }
        Expr::Math(_, inner) | Expr::Optional(inner) | Expr::Not(inner) => subst_expr(inner, props, protected, bound),
        Expr::List(xs) => {
            for e in xs {
                subst_expr(e, props, protected, bound)?;
            }
            Ok(())
        }
        Expr::Obj(fs) => {
            for (_, e) in fs {
                subst_expr(e, props, protected, bound)?;
            }
            Ok(())
        }
        Expr::Bin(_, a, b) => {
            subst_expr(a, props, protected, bound)?;
            subst_expr(b, props, protected, bound)
        }
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null => Ok(()),
    }
}

/// Pastes a prop into a handler. Only literals and field paths have a
/// JavaScript spelling that matches the template.
fn rewrite_handler(js: &str, props: &BTreeMap<String, Expr>, callbacks: &BTreeMap<String,String>, bound: &[String], pos: usize) -> Result<String, Diag> {
    let mut out = String::with_capacity(js.len());
    let mut last = 0;
    for u in crate::javascript::references_with_dependencies(js, None, props) {
        if bound.contains(&u.name) { continue; }
        if let Some(callback) = callbacks.get(&u.name) {
            if u.write { return Err(Diag::new(pos+u.start,"a callback prop is read-only")); }
            out.push_str(&js[last..u.start]);
            if u.shorthand { out.push_str(&format!("{}: ", u.name)); }
            out.push_str(&format!("({callback})"));
            last = u.end;
            continue;
        }
        let Some(expr) = props.get(&u.name) else {
            continue;
        };
        if let Some(name) = u.captured.first().or_else(|| bound.iter().find(|n| expr.roots().contains(n))) {
            return Err(Diag::new(pos + u.start, format!("local `{name}` shadows the supplied component value")));
        }
        if !inlineable(expr) {
            return Err(Diag::new(pos, format!("`{}` in this handler has to be a literal, a variable or a field", u.name)).help("the prop's value is pasted into the handler. Pass `name={user}` or `name=\"Ada\"`, not `name={a && b}`"));
        }
        out.push_str(&js[last..u.start]);
        let src = expr_source(expr);
        if u.shorthand {
            out.push_str(&format!("{}: {src}", u.name));
        } else {
            out.push_str(&src);
        }
        last = u.end;
    }
    out.push_str(&js[last..]);
    Ok(out)
}

fn inlineable(e: &Expr) -> bool {
    match e {
        Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null | Expr::Path { .. } => true,
        Expr::Optional(inner) => inlineable(inner),
        Expr::List(xs) => xs.iter().all(inlineable),
        Expr::Obj(fs) => fs.iter().all(|(_, v)| inlineable(v)),
        _ => false,
    }
}

pub(crate) fn expr_source(e: &Expr) -> String {
    match e {
        Expr::Str(s) => js_string(s),
        Expr::Num(n) => {
            if n.fract() == 0.0 && n.is_finite() && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Expr::Bool(b) => b.to_string(),
        Expr::Null => "null".into(),
        Expr::List(xs) => format!("[{}]", xs.iter().map(expr_source).collect::<Vec<_>>().join(", ")),
        Expr::Obj(fs) => format!("{{{}}}", fs.iter().map(|(k, v)| format!("{}: {}", js_string(k), expr_source(v))).collect::<Vec<_>>().join(", ")),
        Expr::Path { root, segs, .. } => std::iter::once(root.clone()).chain(segs.iter().cloned()).collect::<Vec<_>>().join("."),
        Expr::Cond(test, yes, no) => format!("({} ? {} : {})", expr_source(test), expr_source(yes), expr_source(no)),
        Expr::Optional(inner) => match &**inner {
            Expr::Path { root, segs, .. } => std::iter::once(root.clone()).chain(segs.iter().cloned()).collect::<Vec<_>>().join("?."),
            _ => expr_source(inner),
        },
        Expr::Math(op, x) => format!("globalThis.Math.{}({})", op.name(), expr_source(x)),
        Expr::Not(inner) => format!("!({})", expr_source(inner)),
        Expr::Bin(op, a, b) => {
            let op = match op {
                crate::expr::Op::Min => return format!("globalThis.Math.min({}, {})", expr_source(a), expr_source(b)),
                crate::expr::Op::Max => return format!("globalThis.Math.max({}, {})", expr_source(a), expr_source(b)),
                crate::expr::Op::Includes => return format!("({}).includes({})", expr_source(a), expr_source(b)),
                crate::expr::Op::Coalesce => "??",
                crate::expr::Op::Add => "+",
                crate::expr::Op::Sub => "-",
                crate::expr::Op::Mul => "*",
                crate::expr::Op::Div => "/",
                crate::expr::Op::Rem => "%",
                crate::expr::Op::And => return format!("(({}) && ({}))", expr_source(a), expr_source(b)),
                crate::expr::Op::Or => return format!("(({}) || ({}))", expr_source(a), expr_source(b)),
                crate::expr::Op::Eq => "===",
                crate::expr::Op::Ne => "!==",
                crate::expr::Op::Lt => "<",
                crate::expr::Op::Le => "<=",
                crate::expr::Op::Gt => ">",
                crate::expr::Op::Ge => ">=",
            };
            format!("({} {op} {})", expr_source(a), expr_source(b))
        }
    }
}

fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn free_names(nodes: &[Node], state: &BTreeSet<String>) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut props = BTreeSet::new();
    let mut handlers = BTreeSet::new();
    let mut bound = Vec::new();
    collect(nodes, state, &mut bound, &mut props, &mut handlers);
    (props, handlers)
}

fn collect(nodes: &[Node], state: &BTreeSet<String>, bound: &mut Vec<String>, props: &mut BTreeSet<String>, handlers: &mut BTreeSet<String>) {
    for n in nodes {
        match n {
            Node::Text(_) | Node::Slot { .. } | Node::Html(_) => {}
            Node::Expr { expr, .. } => expr_roots(expr, state, bound, props),
            Node::Element(e) => {
                walk_attrs(&e.attrs, state, bound, props, handlers);
                collect(&e.children, state, bound, props, handlers);
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    expr_roots(cond, state, bound, props);
                    collect(body, state, bound, props, handlers);
                }
                if let Some(body) = els {
                    collect(body, state, bound, props, handlers);
                }
            }
            Node::Each { expr, item, index, key, body, .. } => {
                expr_roots(expr, state, bound, props);
                let n = bound.len();
                bound.push(item.clone());
                if let Some(i) = index {
                    bound.push(i.clone());
                }
                if let Some(k) = key { expr_roots(k, state, bound, props); }
                collect(body, state, bound, props, handlers);
                bound.truncate(n);
            }
            Node::Source { bind, body, args, views, .. } => {
                for (_, e) in args {
                    expr_roots(e, state, bound, props);
                }
                let n = bound.len();
                bound.push(bind.clone());
                if let Some(e) = &views.interval { expr_roots(e, state, bound, props); }
                collect(body, state, bound, props, handlers);
                bound.truncate(n);
            }
            Node::Use { attrs, children, .. } => {
                walk_attrs(attrs, state, bound, props, handlers);
                collect(children, state, bound, props, handlers);
            }
        }
    }
}

fn walk_attrs(attrs: &[crate::parse::Attr], state: &BTreeSet<String>, bound: &[String], props: &mut BTreeSet<String>, handlers: &mut BTreeSet<String>) {
    for a in attrs {
        match &a.value {
            AttrValue::Parts(parts) => {
                for p in parts {
                    if let Part::Expr(e) = p {
                        expr_roots(e, state, bound, props);
                    }
                }
            }
            AttrValue::Handler { js, .. } => {
                for u in script::idents(js) {
                    if !bound.iter().any(|b| b == &u.name) && !state.contains(&u.name) {
                        handlers.insert(u.name.clone());
                    }
                }
            }
            AttrValue::Object { entries } => {
                for (_, e) in entries {
                    expr_roots(e, state, bound, props);
                }
            }
            AttrValue::Bare | AttrValue::Static(_) => {}
        }
    }
}

fn expr_roots(expr: &Expr, state: &BTreeSet<String>, bound: &[String], props: &mut BTreeSet<String>) {
    let mut paths = Vec::new();
    expr.paths(&mut paths);
    for (root, _) in paths {
        if !bound.iter().any(|b| b == &root) && !state.contains(&root) {
            props.insert(root);
        }
    }
}

fn is_slot_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn slot_positions(nodes: &[Node]) -> Vec<(Option<String>, usize)> {
    let mut out = Vec::new();
    slot_into(nodes, &mut out);
    out
}

fn slot_into(nodes: &[Node], out: &mut Vec<(Option<String>, usize)>) {
    for n in nodes {
        match n {
            Node::Slot { name, pos } => out.push((name.clone(), *pos)),
            Node::Element(e) => slot_into(&e.children, out),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    slot_into(body, out);
                }
                if let Some(body) = els {
                    slot_into(body, out);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => slot_into(body, out),
            Node::Text(_) | Node::Expr { .. } | Node::Html(_) => {}
        }
    }
}

fn check_component_slots(slots: &[(Option<String>, usize)]) -> Result<(bool, BTreeSet<String>), Diag> {
    let mut default_slot = false;
    let mut named = BTreeSet::new();
    for (name, pos) in slots {
        match name {
            None => {
                if default_slot {
                    return Err(Diag::new(*pos, "a component can have only one `<slot>`"));
                }
                default_slot = true;
            }
            Some(n) => {
                if !named.insert(n.clone()) {
                    return Err(Diag::new(*pos, format!("`<slot name=\"{n}\">` is already in this component")));
                }
            }
        }
    }
    Ok((default_slot, named))
}

fn partition_slots(children: &[Node]) -> Result<(BTreeMap<String, Vec<Node>>, Vec<Node>), Diag> {
    let mut named: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    let mut default = Vec::new();
    for child in children {
        let mut child = child.clone();
        match detach_slot(&mut child)? {
            Some(name) => named.entry(name).or_default().push(child),
            None => default.push(child),
        }
    }
    Ok((named, default))
}

fn detach_slot(node: &mut Node) -> Result<Option<String>, Diag> {
    let (attrs, pos) = match node {
        Node::Element(e) => (&mut e.attrs, e.pos),
        Node::Use { attrs, pos, .. } => (attrs, *pos),
        _ => return Ok(None),
    };
    let Some(i) = attrs.iter().position(|a| a.name == "slot") else {
        return Ok(None);
    };
    let attr = attrs.remove(i);
    match attr.value {
        AttrValue::Static(s) if is_slot_name(&s) => Ok(Some(s)),
        AttrValue::Static(_) => Err(Diag::new(pos, "`slot` needs a name").help("write `slot=\"title\"`")),
        _ => Err(Diag::new(pos, "`slot` must be a string").help("write `slot=\"title\"`")),
    }
}

fn fill_slots(nodes: &mut Vec<Node>, named: &mut BTreeMap<String, Vec<Node>>, default: &mut Option<Vec<Node>>) {
    let mut i = 0;
    while i < nodes.len() {
        let which = match &nodes[i] {
            Node::Slot { name, .. } => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = which {
            let kids = match name {
                Some(n) => named.remove(&n).unwrap_or_default(),
                None => default.take().unwrap_or_default(),
            };
            let n = kids.len();
            let mut rest = nodes.split_off(i);
            rest.remove(0);
            nodes.extend(kids);
            nodes.extend(rest);
            i += n;
            continue;
        }
        match &mut nodes[i] {
            Node::Element(e) => fill_slots(&mut e.children, named, default),
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    fill_slots(body, named, default);
                }
                if let Some(body) = els {
                    fill_slots(body, named, default);
                }
            }
            Node::Each { body, .. } | Node::Source { body, .. } | Node::Use { children: body, .. } => fill_slots(body, named, default),
            _ => {}
        }
        i += 1;
    }
}

fn stamp_slot(nodes: &mut [Node], name: &str) -> bool {
    for n in nodes {
        if let Node::Element(e) = n {
            e.attrs.push(crate::parse::Attr { pos: e.pos, name: "slot".into(), value: AttrValue::Static(name.to_owned()) });
            return true;
        }
    }
    false
}

/// Mark rest sites before prop inference, then fill them after substitution.
/// The marker distinguishes a rest binding from a caller's same-named state.
fn forward_rest(
    nodes: &mut [Node],
    rest: &str,
    extras: Option<&[Attr]>,
    bound: &mut Vec<String>,
) -> Result<(), Diag> {
    const REST: &str = "\0perk-rest";
    for node in nodes {
        let component = matches!(node, Node::Use { .. });
        match node {
            Node::Element(crate::parse::Element {
                attrs, children, ..
            })
            | Node::Use {
                attrs, children, ..
            } => {
                let marked = |a: &Attr| a.name == REST;
                if extras.is_none() {
                    for a in attrs.iter_mut() {
                        if a.name == "..."
                            && let AttrValue::Parts(parts) = &a.value
                            && let [Part::Expr(Expr::Path { root, segs, .. })] = parts.as_slice()
                            && root == rest
                            && segs.is_empty()
                        {
                            if bound.iter().any(|n| n == rest) {
                                return Err(Diag::new(
                                    a.pos,
                                    format!("local `{rest}` shadows the rest binding"),
                                ));
                            }
                            a.name = REST.into();
                            a.value = AttrValue::Bare;
                        }
                    }
                } else if let Some(extras) = extras
                    && attrs.iter().any(marked)
                {
                    attrs.retain(|a| !marked(a));
                    for extra in extras {
                        if attrs.iter().any(|a| {
                            let key = a.name.strip_prefix("bind:").unwrap_or(&a.name);
                            if component {
                                key == extra.name
                            } else {
                                key.eq_ignore_ascii_case(&extra.name)
                            }
                        }) {
                            continue;
                        }
                        if !component
                            && extra.name.eq_ignore_ascii_case("type")
                            && attrs.iter().any(|a| a.name.starts_with("bind:"))
                        {
                            return Err(Diag::new(
                                extra.pos,
                                "set the input type directly on a bound input",
                            ));
                        }
                        if bound.is_empty() {
                            attrs.push(extra.clone());
                            continue;
                        }
                        let mut names = BTreeSet::new();
                        let mut handlers = BTreeSet::new();
                        walk_attrs(
                            std::slice::from_ref(extra),
                            &BTreeSet::new(),
                            &[],
                            &mut names,
                            &mut handlers,
                        );
                        if let Some(name) = bound
                            .iter()
                            .find(|n| names.contains(*n) || handlers.contains(*n))
                        {
                            return Err(Diag::new(
                                extra.pos,
                                format!("local `{name}` shadows a forwarded prop"),
                            ));
                        }
                        attrs.push(extra.clone());
                    }
                }
                forward_rest(children, rest, extras, bound)?;
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    forward_rest(body, rest, extras, bound)?;
                }
                if let Some(body) = els {
                    forward_rest(body, rest, extras, bound)?;
                }
            }
            Node::Each {
                body, item, index, ..
            } => {
                let count = bound.len();
                bound.push(item.clone());
                bound.extend(index.iter().cloned());
                forward_rest(body, rest, extras, bound)?;
                bound.truncate(count);
            }
            Node::Source { body, bind, .. } => {
                bound.push(bind.clone());
                forward_rest(body, rest, extras, bound)?;
                bound.pop();
            }
            _ => {}
        }
    }
    Ok(())
}
#[cfg(test)]
mod rest_tests {
    use crate::tests::compile_tree;

    #[test]
    fn aliases_defaults_and_nested_rest_are_static() {
        let tree = compile_tree("rest-static", &[
            ("lib/Card.perk", r#"<script lang="ts">
                import Item from "./Item.perk";
                let { label: text = "fallback", ...rest }: { label?: string, id: string } = $props();
            </script><Item {...rest} caption={text} />"#),
            ("lib/Item.perk", r#"<script>let { caption: title, ...attrs } = $props();</script>
                <p title="fixed" {...attrs}>{title}</p>"#),
            ("index.perk", r#"<script>import Card from "$lib/Card.perk";</script>
                <Card title="ignored" {...{ id: "first" }} />
                <Card id="second" label="hello" data-item="marker"/>"#),
        ]).unwrap();
        assert!(tree.js.is_empty());
        for text in ["fixed", "first", "second", "hello", "fallback", "marker"] {
            assert!(tree.rust.contains(text), "{text}");
        }
        assert!(!tree.rust.contains("ignored"));
    }

    #[test]
    fn bindable_alias_and_explicit_event_survive_rest() {
        let tree = compile_tree("rest-binding", &[
            ("lib/Edit.perk", r#"<script>let { current: text = $bindable(), ...rest } = $props();</script>
                <div><input {...rest} bind:value={text} /></div>"#),
            ("index.perk", r#"<script>import Edit from "$lib/Edit.perk"; let draft = $state("first");</script>
                <Edit bind:current={draft} value="ignored" onclick={() => draft = "clicked"} />"#),
        ]).unwrap();
        assert!(tree.js.contains("$s.draft = this.value"));
        assert!(tree.js.contains("$s.draft = \"clicked\""));
        assert!(!tree.rust.contains("ignored"));
        assert!(!tree.rust.contains("clicked"));
    }

    #[test]
    fn path_projection_uses_external_name_and_handler_uses_alias() {
        let tree = compile_tree("alias-source", &[
            ("lib/Pick.perk", r#"<script>let { title: label, onpick: select } = $props();</script>
                <button onclick={select}>{label}</button>"#),
            ("index.perk", r#"<script>import Pick from "$lib/Pick.perk"; import { results } from "$sources"; let selected = $state("");</script>
              <DataSource source={results} load="server" let:data>
                {#each data.items as row}<Pick {...row} onpick={() => selected = row.id} />{/each}
              </DataSource>"#),
        ]).unwrap();
        assert!(tree.rust.contains("v_row.title"));
        assert!(!tree.rust.contains("v_row.label"));
        assert!(tree.js.contains("$s.selected = row.id"));
    }

    #[test]
    fn unsafe_or_unresolved_rest_and_ambiguous_aliases_are_diagnosed() {
        for (props, body, values, message) in [
            ("a: x, b: x", "", "", "duplicate local"),
            ("a: x, a: y", "", "", "duplicate prop"),
            ("...rest", "{rest.title}", "", "use rest props"),
            (
                "...rest",
                "<div {...rest}/>",
                "{...data}",
                "statically known",
            ),
            (
                "...rest",
                "<div {...rest}/>",
                "ONCLICK=\"bad\"",
                "cannot forward",
            ),
            (
                "...rest",
                "<iframe {...rest}/>",
                "srcdoc=\"bad\"",
                "cannot forward",
            ),
            (
                "...rest",
                "{#each items as row}<p {...rest}/>{/each}",
                "items={rows} title={row}",
                "shadows",
            ),
        ] {
            let card = format!("<script>let {{ {props} }} = $props();</script>{body}");
            let page =
                format!(r#"<script>import Card from "$lib/Card.perk";</script><Card {values}/>"#);
            let err = compile_tree(
                "rest-reject",
                &[("lib/Card.perk", &card), ("index.perk", &page)],
            )
            .unwrap_err();
            assert!(err.contains(message), "{err}");
        }
    }
}
