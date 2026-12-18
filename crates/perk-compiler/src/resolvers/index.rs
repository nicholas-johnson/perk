//! A small, syntax-only Rust module index. Keys are qualified names rather
//! than final segments, so unrelated records called View never alias.
use super::*;
use syn::{Fields, Item, ReturnType, UseTree, Visibility};

#[derive(Default)]
pub(super) struct Index {
    inputs: BTreeSet<PathBuf>,
    symbols: BTreeSet<String>,
    imports: BTreeMap<String, String>,
    exported: BTreeSet<String>,
    globs: Vec<(String, String, bool)>,
    pub(super) aliases: BTreeMap<String, syn::ItemType>,
    pub(super) records: BTreeMap<String, (PathBuf, syn::FieldsNamed)>,
    functions: BTreeMap<String, (PathBuf, syn::Signature)>,
    manual: Vec<(String, syn::Path)>,
    pub(super) opaque: BTreeSet<String>,
}

pub(super) fn parent(path: &str) -> &str {
    path.rsplit_once("::").map_or("", |(module, _)| module)
}

// A custom Serde representation may bear no relation to the Rust field.
fn custom(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        if a.path().is_ident("serde") {
            // Camel case is the field spelling already used by templates.
            let Ok(syn::Meta::NameValue(pair)) = a.parse_args::<syn::Meta>() else { return true };
            return !(pair.path.is_ident("rename_all") &&
                matches!(pair.value, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(ref s), .. }) if s.value()=="camelCase"));
        }
        a.path().is_ident("cfg") || a.path().is_ident("cfg_attr")
    })
}

fn omitted(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .filter(|a| a.path().is_ident("serde"))
        .any(|a| {
            let mut skip = false;
            let _ = a.parse_nested_meta(|meta| {
                skip |= meta.path.is_ident("skip") || meta.path.is_ident("skip_serializing");
                if meta.input.peek(syn::Token![=]) {
                    let _ = meta.value()?.parse::<syn::Expr>()?;
                }
                Ok(())
            });
            skip
        })
}

impl Index {
    pub fn load(src: &Path, buffers: &Buffers) -> Self {
        let mut index = Self::default();
        let has_root = ["lib.rs", "main.rs"]
            .iter()
            .any(|file| index.file("crate", &src.join(file), src, buffers));
        // Standalone editor projects can contain only the source module and
        // its siblings. With a crate root, follow its actual mod declarations.
        if !has_root {
            let disk = std::fs::read_dir(src)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path());
            let siblings = disk
                .chain(buffers.keys().cloned())
                .filter_map(|path| {
                    let first = path.strip_prefix(src).ok()?.components().next()?;
                    let part = Path::new(first.as_os_str());
                    let name = part.file_stem()?.to_str()?;
                    if matches!(name, "routes" | "lib" | "main") || !crate::parse::is_ident(name) {
                        return None;
                    }
                    Some(name.to_owned())
                })
                .collect::<BTreeSet<_>>();
            for name in siblings {
                index.child(&format!("crate::{name}"), &src.join(name), buffers);
            }
        } else if !index.symbols.contains("crate::sources") {
            index.child("crate::sources", &src.join("sources"), buffers);
        }
        index
    }

    fn child(&mut self, module: &str, dir: &Path, buffers: &Buffers) {
        if !self.file(module, &dir.with_extension("rs"), dir, buffers) {
            self.file(module, &dir.join("mod.rs"), dir, buffers);
        }
    }

    pub(super) fn file(
        &mut self,
        module: &str,
        path: &Path,
        dir: &Path,
        buffers: &Buffers,
    ) -> bool {
        let Ok(text) = crate::tooling::read(Some(buffers), path) else {
            return false;
        };
        self.inputs.insert(path.to_owned());
        if let Ok(file) = syn::parse_file(&text) {
            self.items(module, path, dir, buffers, file.items);
        }
        true
    }

    fn items(
        &mut self,
        module: &str,
        file: &Path,
        dir: &Path,
        buffers: &Buffers,
        items: Vec<Item>,
    ) {
        if module.matches("::").count() >= 32 {
            return;
        }
        for item in items {
            let name = |id: &syn::Ident| format!("{module}::{id}");
            match item {
                Item::Mod(m) if !custom(&m.attrs) => {
                    let key = name(&m.ident);
                    let subdir = dir.join(m.ident.to_string().trim_start_matches("r#"));
                    self.symbols.insert(key.clone());
                    if let Some((_, items)) = m.content {
                        self.items(&key, file, &subdir, buffers, items);
                    } else if !m.attrs.iter().any(|a| a.path().is_ident("path")) {
                        self.child(&key, &subdir, buffers);
                    }
                }
                Item::Fn(f)
                    if f.sig.asyncness.is_some()
                        && !matches!(f.vis, Visibility::Inherited)
                        && !custom(&f.attrs) =>
                {
                    let key = name(&f.sig.ident);
                    self.symbols.insert(key.clone());
                    self.exported.insert(key.clone());
                    self.functions.insert(key, (file.into(), f.sig));
                }
                Item::Struct(s) => {
                    let key = name(&s.ident);
                    self.symbols.insert(key.clone());
                    if let Fields::Named(fields) = s.fields
                        && !custom(&s.attrs)
                        && s.generics.type_params().next().is_none()
                    {
                        self.records.insert(key, (file.into(), fields));
                    }
                }
                Item::Type(t) if !custom(&t.attrs) => {
                    let key = name(&t.ident);
                    self.symbols.insert(key.clone());
                    self.aliases.insert(key, t);
                }
                Item::Use(u) if !custom(&u.attrs) => {
                    self.import(
                        module,
                        String::new(),
                        &u.tree,
                        !matches!(u.vis, Visibility::Inherited),
                    );
                }
                Item::Impl(i) => {
                    if let Some((_, tr, _)) = i.trait_
                        && tr.segments.last().is_some_and(|s| s.ident == "Serialize")
                        && let Type::Path(p) = *i.self_ty
                    {
                        self.manual.push((module.into(), p.path));
                    }
                }
                _ => {}
            }
        }
    }

    fn import(&mut self, module: &str, prefix: String, tree: &UseTree, public: bool) {
        let (original, local) = match tree {
            UseTree::Path(p) => {
                let base = match p.ident.to_string().as_str() {
                    "self" => module.to_owned(),
                    "super" => parent(if prefix.is_empty() { module } else { &prefix }).to_owned(),
                    id if prefix.is_empty() => id.to_owned(),
                    id => format!("{prefix}::{id}"),
                };
                return self.import(module, base, &p.tree, public);
            }
            UseTree::Group(g) => {
                for branch in &g.items {
                    self.import(module, prefix.clone(), branch, public);
                }
                return;
            }
            UseTree::Glob(_) => {
                self.globs.push((module.into(), prefix, public));
                return;
            }
            UseTree::Name(n) => (&n.ident, None),
            UseTree::Rename(n) => (&n.ident, Some(&n.rename)),
        };
        let target = if original == "self" {
            prefix
        } else if prefix.is_empty() {
            original.to_string()
        } else {
            format!("{prefix}::{original}")
        };
        let local = local
            .map(ToString::to_string)
            .unwrap_or_else(|| target.rsplit("::").next().unwrap().into());
        let key = format!("{module}::{local}");
        if public {
            self.exported.insert(key.clone());
        }
        self.symbols.insert(key.clone());
        self.imports.insert(key, target);
    }

    fn expand(&self, mut path: String) -> String {
        for _ in 0..32 {
            let mut prefix = path.as_str();
            loop {
                if let Some(target) = self.imports.get(prefix) {
                    path = format!("{target}{}", &path[prefix.len()..]);
                    break;
                }
                if prefix.is_empty() {
                    return path;
                }
                prefix = parent(prefix);
            }
        }
        String::new()
    }

    pub(super) fn resolve(&self, module: &str, path: &syn::Path) -> String {
        let mut parts = path.segments.iter().map(|p| p.ident.to_string()).peekable();
        let mut base = module;
        while parts.peek().is_some_and(|p| p == "super") {
            base = parent(base);
            parts.next();
        }
        if parts.peek().is_some_and(|p| p == "self") {
            parts.next();
        }
        let Some(first) = parts.next() else {
            return String::new();
        };
        let local = format!("{base}::{first}");
        let mut key = if path.leading_colon.is_none() && self.symbols.contains(&local) {
            local
        } else {
            first
        };
        for part in parts {
            key.push_str("::");
            key.push_str(&part);
        }
        self.expand(key)
    }

    pub fn finish(mut self) -> Resolvers {
        // Expand only unambiguous wildcard imports. Explicit names win.
        let mut wild = BTreeMap::new();
        for (module, source, public) in &self.globs {
            let source = self.expand(source.clone());
            for target in self.symbols.iter().filter(|k| parent(k) == source) {
                let key = format!("{module}::{}", target.rsplit("::").next().unwrap());
                if self.symbols.contains(&key) {
                    continue;
                }
                if *public && self.exported.contains(target) {
                    self.exported.insert(key.clone());
                }
                wild.entry(key)
                    .and_modify(|t: &mut String| {
                        if t != target {
                            t.clear()
                        }
                    })
                    .or_insert(target.clone());
            }
        }
        self.symbols.extend(wild.keys().cloned());
        self.imports.extend(wild);
        self.opaque = self
            .manual
            .iter()
            .map(|(module, path)| self.resolve(module, path))
            .collect();
        let field = |path: &PathBuf, id: &syn::Ident, ty| {
            let range = id.span().byte_range();
            Field {
                path: path.clone(),
                offset: range.start,
                end: range.end,
                ty,
            }
        };
        let mut out = Resolvers::default();
        for (name, (path, fields)) in &self.records {
            if self.opaque.contains(name) {
                continue;
            }
            let record = out.records.entry(name.clone()).or_default();
            for f in &fields.named {
                let Some(id) = &f.ident else { continue };
                if omitted(&f.attrs) {
                    continue;
                }
                let ty = if custom(&f.attrs) {
                    Ty::Unknown
                } else {
                    self.ty(parent(name), &f.ty, false)
                };
                record.insert(
                    id.to_string().trim_start_matches("r#").into(),
                    field(path, id, ty),
                );
            }
        }
        for exported in &self.exported {
            let Some(local) = exported
                .strip_prefix("crate::sources::")
                .filter(|s| !s.contains("::"))
            else {
                continue;
            };
            let key = self.expand(exported.clone());
            if let Some((path, f)) = self.functions.get(&key)
                && let ReturnType::Type(_, ret) = &f.output
            {
                let ty = self.ty(parent(&key), ret, true);
                out.functions
                    .insert(local.into(), field(path, &f.ident, ty));
            }
        }
        out.inputs = self.inputs;
        out
    }
}
