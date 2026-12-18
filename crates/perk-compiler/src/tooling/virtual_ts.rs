//! Editor-only TypeScript views. No files are written and nothing here is
//! consulted by either code generator or the browser projection pass.
use super::{Buffers, read};
use crate::{
    component::expr_source,
    expr::Expr,
    native::jstr,
    parse::{self, Attr, AttrValue, Node, Part},
    resolvers::{Resolvers, Ty},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(serde::Serialize)]
struct View {
    path: PathBuf,
    sources: BTreeMap<String, String>,
    text: String,
    script: String,
    start: usize,
    typed: bool,
    params: Vec<String>,
    template: Vec<Segment>,
}

#[derive(serde::Serialize)]
struct Segment {
    code: String,
    // Source offsets are UTF-8 bytes. The TS worker converts the final range.
    at: Option<usize>,
    exact: bool,
}

#[derive(Default)]
struct Template(Vec<Segment>);
impl Template {
    fn push(&mut self, code: impl Into<String>, at: Option<usize>, exact: bool) {
        self.0.push(Segment {
            code: code.into(),
            at,
            exact,
        });
    }
    fn raw(&mut self, code: impl Into<String>) {
        self.push(code, None, false);
    }
    fn expr(&mut self, e: &Expr, fallback: Option<usize>) {
        fn start(e: &Expr) -> Option<usize> {
            match e {
                Expr::Path { pos, .. } => Some(*pos),
                Expr::Math(_, inner) | Expr::Not(inner) | Expr::Optional(inner) => start(inner),
                Expr::Bin(_, a, b) => start(a).or_else(|| start(b)),
                Expr::Cond(c, a, b) => start(c).or_else(|| start(a)).or_else(|| start(b)),
                _ => None,
            }
        }
        self.push(
            expr_source(e),
            start(e).or(fallback),
            matches!(e, Expr::Path { .. }),
        );
    }
    fn value(&mut self, a: &Attr) {
        match &a.value {
            AttrValue::Static(v) => self.push(jstr(v), Some(a.pos), false),
            AttrValue::Bare => self.raw("true"),
            AttrValue::Handler { js, pos } => self.push(js, Some(*pos), true),
            AttrValue::Parts(parts) => {
                if parts.len() > 1 {
                    self.raw("\"\"");
                }
                for part in parts {
                    if parts.len() > 1 {
                        self.raw("+");
                    }
                    match part {
                        Part::Expr(e) => self.expr(e, Some(a.pos)),
                        Part::Text(s) => self.raw(jstr(s)),
                    }
                }
            }
            AttrValue::Object { entries } => self.expr(&Expr::Obj(entries.clone()), Some(a.pos)),
        }
    }
    fn nodes(&mut self, nodes: &[Node]) {
        for n in nodes {
            match n {
                Node::Source {
                    source,
                    bind,
                    body,
                    id,
                    args,
                    ..
                } => {
                    for (_, arg) in args {
                        self.raw("void (");
                        self.expr(arg, None);
                        self.raw(");\n");
                    }
                    self.raw(format!(
                        "{{ const __source{id} = {source}; {{ const {bind} = __source{id};\n"
                    ));
                    self.nodes(body);
                    self.raw("}}\n");
                }
                Node::If { branches, els, .. } => {
                    for (index, (cond, body)) in branches.iter().enumerate() {
                        self.raw(if index == 0 { "if (" } else { "else if (" });
                        self.expr(cond, None);
                        self.raw("){\n");
                        self.nodes(body);
                        self.raw("}\n");
                    }
                    if let Some(body) = els {
                        self.raw("else {\n");
                        self.nodes(body);
                        self.raw("}\n");
                    }
                }
                Node::Each {
                    expr,
                    item,
                    index,
                    body,
                    id,
                    ..
                } => {
                    self.raw(format!("{{const __rows{id}="));
                    self.expr(expr, None);
                    self.raw(format!(";for(const {item} of __rows{id}){{\n"));
                    if let Some(i) = index {
                        self.raw(format!("const {i}:number=0;\n"));
                    }
                    self.nodes(body);
                    self.raw("}}\n");
                }
                Node::Use {
                    name,
                    attrs,
                    children,
                    pos,
                    ..
                } => {
                    self.push(format!("{name}({{"), Some(*pos + 1), false);
                    for a in attrs {
                        if a.name == "..." {
                            self.raw("...");
                        } else {
                            self.push(
                                format!("{}:", jstr(a.name.trim_start_matches("bind:"))),
                                Some(a.pos),
                                false,
                            );
                        }
                        self.value(a);
                        self.raw(",");
                    }
                    self.push("});\n", Some(*pos + 1), false);
                    self.nodes(children);
                }
                Node::Element(e) => {
                    for a in &e.attrs {
                        if let AttrValue::Handler { .. } = a.value {
                            self.raw(format!(
                                "__event({}, {}, ",
                                jstr(&e.tag),
                                jstr(a.name.trim_start_matches("on"))
                            ));
                        } else {
                            self.raw("void (");
                        }
                        self.value(a);
                        self.raw(");\n");
                    }
                    self.nodes(&e.children);
                }
                Node::Expr { expr, .. } => {
                    self.raw("void (");
                    self.expr(expr, None);
                    self.raw(");\n");
                }
                _ => {}
            }
        }
    }
}

fn collect(dir: &Path, files: &mut BTreeSet<PathBuf>) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect(&entry.path(), files)?;
        } else if ty.is_file() {
            files.insert(entry.path());
        }
    }
    Ok(())
}

#[derive(serde::Serialize)]
pub struct Project {
    views: Vec<View>,
}

impl Project {
    pub fn has_typescript(&self) -> bool {
        self.views.iter().any(|view| view.typed)
    }
}

// Virtual types follow actual reads, including server-only values. Browser
// declarations still use only browser projections. Never add Rust-only fields
// to a draft merely because the underlying record contains them.
fn projected(types: &Resolvers, ty: &Ty, shape: &crate::codegen::Shape) -> String {
    match ty {
        Ty::Unknown => "unknown".into(),
        Ty::Nullable(t) => format!("({} | null)", projected(types, t, shape)),
        Ty::List(t) => format!("Array<{}>", projected(types, t, shape)),
        Ty::Named(_) => {
            if let Some(s) = ty.scalar() {
                return s.into();
            }
            if shape.whole || types.fields(ty).is_none() {
                return "unknown".into();
            }
            let mut fields = String::new();
            for (name, sub) in &shape.fields {
                if let Some(f) = types.field(ty, name) {
                    fields.push_str(&format!("{}:{};", jstr(name), projected(types, &f.ty, sub)));
                }
            }
            format!("{{{fields}}}")
        }
    }
}

/// Construct a virtual project from the same original and unsaved sources.
pub fn project(root: &Path, buffers: &Buffers) -> std::io::Result<Project> {
    let mut files = BTreeSet::new();
    let routes = root.join("src/routes");
    let lib = root.join("src/lib");
    for dir in [&routes, &lib] {
        collect(dir, &mut files)?;
    }
    files.extend(
        buffers
            .keys()
            .filter(|p| p.starts_with(&routes) || p.starts_with(&lib))
            .cloned(),
    );
    let mut project = Project { views: vec![] };
    let types = Resolvers::with_buffers(root, buffers);
    for path in files {
        if path.extension().is_none_or(|ext| ext != "perk") || crate::native::is_native_file(&path)
        {
            continue;
        }
        let text = read(Some(buffers), &path)?;
        let Ok(page) = parse::parse(&text) else {
            continue;
        };
        let start = page.script.as_ref().map(|(_, start)| *start).unwrap_or(0);
        let script = if start == 0 {
            String::new()
        } else {
            text[start..]
                .split("</script>")
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let typed = text[..start].rsplit("<script").next().is_some_and(|attrs| {
            attrs.split_whitespace().any(|attr| {
                matches!(
                    attr.trim_end_matches('>'),
                    "lang=\"ts\"" | "lang='ts'" | "lang=ts"
                )
            })
        });
        let params = path
            .strip_prefix(&routes)
            .ok()
            .and_then(|rel| crate::route::route_info(rel).ok())
            .map(|(_, params)| params)
            .unwrap_or_default();
        let mut sources = BTreeMap::new();
        if (typed || script.contains(".perk"))
            && let Some((body, offset)) = &page.script
            && let Ok(parsed) = crate::script::parse(body, *offset)
            && !parsed.source_imports.is_empty()
        {
            let mut shapes = super::analyze(root, &path, buffers);
            let mut explicit = BTreeMap::new();
            crate::codegen::reads(&page.nodes, &mut vec![], &mut explicit);
            for import in parsed.source_imports {
                let shape = shapes.entry(import.name.clone()).or_default();
                if let Some(fields) = explicit.get(&import.local) {
                    shape.merge(fields);
                }
                let ty = types
                    .functions
                    .get(&import.name)
                    .map(|f| projected(&types, &f.ty, shape))
                    .unwrap_or_else(|| "unknown".into());
                sources.insert(import.local, ty);
            }
        }
        let mut template = Template::default();
        template.nodes(&page.nodes);
        project.views.push(View {
            sources,
            path,
            text,
            script,
            start,
            typed,
            params,
            template: template.0,
        });
    }
    Ok(project)
}
