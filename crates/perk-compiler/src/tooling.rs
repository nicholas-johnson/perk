//! Editor and CLI analysis. Buffer keys and definition paths are absolute.
//! Offsets are UTF-8 bytes. This API never invokes Cargo or writes generated files.
use crate::{Diag, codegen, component, native, parse, route};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
};
mod accessibility;
mod inspection;
pub use inspection::{NativeInspection, inspect_native, native_baseline_016, native_widgets};
mod check;
pub use check::TemplateChecker;
pub mod virtual_ts;
mod symbols;
mod refactor;
pub use refactor::{Edit, references, prepare_rename, rename, expand_shorthand};
pub use symbols::{Completion, Location, complete, definition};

pub type Buffers = BTreeMap<PathBuf, String>;
pub(crate) fn read(buffers: Option<&Buffers>, path: &Path) -> std::io::Result<String> {
    if let Some(src) = buffers.and_then(|b| b.get(path)) {
        return Ok(src.clone());
    }
    std::fs::read_to_string(path)
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
    pub severity: &'static str,
    pub message: String,
    pub help: Option<String>,
}

impl Diagnostic {
    fn at(file: &Path, src: &str, start: usize, level: &'static str, d: &Diag) -> Self {
        let start = src.floor_char_boundary(start.min(src.len()));
        let tail = &src[start..];
        let length = tail
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '$' | ':'))
            .map(char::len_utf8)
            .sum::<usize>();
        let end = start + length.max(tail.chars().next().map_or(0, char::len_utf8));
        let line = src[..start].matches('\n').count() + 1;
        let column = src[..start]
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .chars()
            .count()
            + 1;
        Self {
            file: file.to_owned(),
            start,
            end,
            line,
            column,
            severity: level,
            message: d.msg.clone(),
            help: d.help.clone(),
        }
    }
}

// The compiler renders diagnostics at the point where it still has both the
// original text and the remapped file. Capture there without parsing ANSI text.
// Isolate parallel compilations and restore the previous sink on unwind.
thread_local! { static SINK:RefCell<Option<Vec<Diagnostic>>>=const {RefCell::new(None)}; }

pub(crate) fn record(file: &str, src: &str, pos: usize, d: &Diag) {
    SINK.with_borrow_mut(|sink| {
        if let Some(list) = sink {
            list.push(Diagnostic::at(Path::new(file), src, pos, "error", d))
        }
    });
}

/// Collect diagnostics while retaining the ordinary compiler result.
pub fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<Diagnostic>) {
    struct Reset(Option<Vec<Diagnostic>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            SINK.set(self.0.take())
        }
    }
    let _guard = Reset(SINK.replace(Some(Vec::new())));
    let result = f();
    (result, SINK.take().unwrap_or_default())
}

/// Accessibility diagnostics for one authored view, before expansion.
pub fn warnings(path: &Path, src: &str) -> Vec<Diagnostic> {
    parse::parse_file(path, src)
        .map(|page| accessibility::check(path, src, &page.nodes))
        .unwrap_or_default()
}

fn prepared(root: &Path, path: &Path, buffers: &Buffers) -> Result<route::Prepared, String> {
    let routes = root.join("src/routes");
    let rel = path.strip_prefix(&routes).map_err(|_| "outside routes")?;
    let mut files = vec![rel.to_owned()];
    let layout = if native::is_native_file(rel) {
        "layout.native.perk"
    } else {
        "layout.perk"
    };
    for dir in rel.ancestors().skip(1) {
        let file = dir.join(layout);
        let full = routes.join(&file);
        if file != rel && (buffers.contains_key(&full) || full.is_file()) {
            files.push(file)
        }
    }
    files.sort();
    let css = crate::load_file_config(root)
        .map(|c| c.build.css_scope)
        .unwrap_or(true);
    route::prepare_files(
        &routes,
        css,
        crate::markdown::default_render,
        files,
        Some(buffers),
    )
}

fn analyze(root: &Path, path: &Path, buffers: &Buffers) -> BTreeMap<String, codegen::Shape> {
    let mut projections = BTreeMap::new();
    let Ok(prepared) = prepared(root, path, buffers) else {
        return projections;
    };
    let opts = crate::Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };
    for page in prepared.pages {
        let result = match page.client {
            native::Client::Web => {
                codegen::generate_routed(&page.page, &opts, &page.params, page.markdown.as_ref())
                    .map(|p| projections = p.projections)
            }
            native::Client::Native => {
                codegen::generate_native(&page.page, &opts, &page.params, Default::default()).map(|p| projections = p.plan.shapes)
            }
        };
        if let Err(d) = result {
            route::render_diag(&prepared.spans, &d);
        }
    }
    projections
}

/// Check the active document and its layouts and component dependencies.
/// A parser failure on an unrelated route cannot disable the open editor.
pub fn diagnostics(root: &Path, path: &Path, buffers: &Buffers) -> Vec<Diagnostic> {
    TemplateChecker::new(root, buffers).diagnostics(path)
}

fn document_diagnostics(
    root: &Path,
    path: &Path,
    buffers: &Buffers,
    checker: &TemplateChecker<'_>,
) -> Vec<Diagnostic> {
    let Ok(src) = read(Some(buffers), path) else {
        return vec![];
    };
    let (_, mut issues) = capture(|| {
        if path.starts_with(root.join("src/routes")) {
            analyze(root, path, buffers);
        } else {
            let routes = root.join("src/routes");
            let import = component::CompImport {
                name: "Component".into(),
                spec: "./Component.perk".into(),
                path: path.to_owned(),
                pos: 0,
            };
            let mut errors = String::new();
            let mut components = component::load(
                &routes,
                &[(path.to_owned(), import)],
                &mut errors,
                Some(buffers),
            );
            if errors.is_empty() {
                let css = crate::load_file_config(root)
                    .map(|c| c.build.css_scope)
                    .unwrap_or(true);
                let mut spans = Vec::new();
                route::inline_components(
                    &mut components,
                    css,
                    &mut String::new(),
                    &mut spans,
                    &mut errors,
                );
                if errors.is_empty()
                    && let Some(view) = components.by_path.get(path)
                {
                    let mut diags = Vec::new();
                    components.expand(
                        &mut view.nodes.clone(),
                        &view.imports,
                        &view.state,
                        &mut diags,
                    );
                    for d in diags {
                        route::render_diag(&spans, &d);
                    }
                }
            }
        }
    });
    for issue in &mut issues {
        issue.file = root.join(&issue.file)
    }
    issues.extend(checker.check(path, &src));
    issues.extend(warnings(path, &src));
    issues
}

#[cfg(test)]
mod tests;
