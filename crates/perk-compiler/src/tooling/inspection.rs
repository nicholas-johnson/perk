//! Inspect the actual native compilation. No generated Rust parsing or network access.
use super::*;
use serde_json::{Value, json};

/// Only the report is intended for archival. Route arguments and state literals
/// in the document belong to the local replay process.
pub struct NativeInspection {
    pub report: Value,
    pub document: Value,
    pub params: BTreeMap<String, String>,
}

pub fn native_widgets() -> Value {
    native::catalogue()
}

fn fields(shape: &codegen::Shape, path: &str, paths: &mut Vec<String>) {
    if shape.whole {
        paths.push(path.to_owned());
    } else if shape.fields.is_empty() {
        paths.push(format!("{path}.[]"));
    }
    for (name, sub) in &shape.fields {
        fields(sub, &format!("{path}.{name}"), paths);
    }
}

pub fn inspect_native(root: &Path, path: &str) -> Result<NativeInspection, String> {
    inspect(root, path, false)
}

/// Reconstruct the field selection used by 0.16 on the app's release sources.
/// Old native screens used the browser handler scanner. Keep this logic out
/// of the normal compiler and never infer a baseline from server responses.
pub fn native_baseline_016(root: &Path, path: &str) -> Result<Value, String> {
    inspect(root, path, true).map(|page| page.report)
}

fn inspect(root: &Path, path: &str, legacy: bool) -> Result<NativeInspection, String> {
    let routes = root.join("src/routes");
    let path = native::site_path(path).ok_or("expected a route such as /editors")?;
    let (rel, params) = route::native_match(&routes, &path)?;
    let app = prepared(root, &routes.join(&rel), &Buffers::new())?;
    let page = app.pages.iter().find(|p| p.rel == rel).ok_or("missing native page")?;
    let opts = crate::Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };
    let output = codegen::generate_native(&page.page, &opts, &page.params, crate::load_file_config(root)?.native.breakpoints)
        .map_err(|d| route::render_diag(&app.spans, &d))?;
    let document: Value = serde_json::from_str(&output.document).map_err(|e| e.to_string())?;
    let mut facts = output.plan.facts;
    let mut warnings = Vec::new();
    let mut projection = Vec::new();
    let mut shapes = output.plan.shapes;
    if legacy {
        let mut nodes = page.page.nodes.clone();
        let script = match &page.page.script {
            Some((src, pos)) => crate::script::parse(src, *pos).map_err(|d| route::render_diag(&app.spans, &d))?,
            None => Default::default(),
        };
        codegen::resolve_sources(&mut nodes, &script.source_imports).map_err(|d| route::render_diag(&app.spans, &d))?;
        shapes.clear();
        codegen::reads(&nodes, &mut page.params.iter().map(|p| (p.clone(), None)).collect(), &mut shapes);
    }
    for (name, shape) in &shapes {
        fields(shape, name, &mut projection);
    }
    for fact in &mut facts {
        if let Some(pos) = fact
            .as_object_mut()
            .and_then(|o| o.remove("pos"))
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            && let Some(span) = app.spans.iter().find(|s| pos >= s.base && pos < s.base + s.src.len())
        {
            let d = Diagnostic::at(Path::new(&span.display), &span.src, pos - span.base, "info", &Diag::new(0, ""));
            fact["file"] = json!(d.file);
            fact["line"] = json!(d.line);
            fact["column"] = json!(d.column);
        }
        if fact["perRow"] == true {
            warnings.push(json!({"message":"one request per distinct row argument","source":fact["source"],"file":fact["file"],"line":fact["line"]}));
        }
        if fact["kind"] == "read" {
            let mut path = fact["source"].as_str().unwrap().to_owned();
            let mut whole = None;
            for part in fact["path"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if projection.contains(&path) {
                    whole = Some(path.clone());
                }
                if whole.is_some() && part.trim_start_matches('_').contains('_') {
                    warnings.push(json!({"message":"whole-record projection camelCases nested keys","record":whole,"key":part,"file":fact["file"],"line":fact["line"]}));
                }
                path.push('.');
                path.push_str(part);
            }
        }
    }
    let report = json!({"schema":1,"projectionRules":if legacy {"0.16"} else {"0.17"},"compiler":env!("CARGO_PKG_VERSION"),"route":page.pattern,"file":format!("src/routes/{}",page.display),
        "documentVersion":document["v"],"functions":document["functions"],"storage":document["storage"],"projection":projection,"facts":facts,"warnings":warnings});
    Ok(NativeInspection { report, document, params })
}
