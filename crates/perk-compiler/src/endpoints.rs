//! A fixed path owns one MethodRouter. Dynamic page patterns still participate
//! in conflict detection before Axum can shadow a page or panic at startup.
use crate::{Config, public_files, route::Prepared};
use std::{collections::BTreeSet, fmt::Write, fs, path::PathBuf};
use syn::visit::Visit;

#[derive(Default)]
struct Registrations(BTreeSet<String>);
impl<'ast> Visit<'ast> for Registrations {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(
            call.method.to_string().as_str(),
            "action" | "command" | "file" | "prerendered_file" | "socket"
        ) && let Some(syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(url),
            ..
        })) = call.args.first()
        {
            self.0.insert(url.value());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

pub fn compile(
    cfg: &Config,
    prepared: &Prepared,
    public: &[(String, PathBuf)],
    modules: &mut String,
    cargo: bool,
) -> Result<String, String> {
    let files = public_files(&cfg.routes_dir)?;
    let mut endpoints = files
        .iter()
        .filter_map(|(url, file)| url.strip_suffix("/+server.rs").map(|path| (path, file)))
        .peekable();
    if endpoints.peek().is_none() {
        return Ok(String::new());
    }
    let mut registrations = Registrations::default();
    for (url, file) in public_files(&cfg.crate_dir.join("src"))? {
        if !url.ends_with(".rs") || url.ends_with("/+server.rs") {
            continue;
        }
        if cargo {
            println!("cargo:rerun-if-changed={}", file.display());
        }
        if let Ok(ast) = syn::parse_file(&fs::read_to_string(file).map_err(|e| e.to_string())?) {
            registrations.visit_file(&ast);
        }
    }
    let mut routes = String::new();
    for (i, (path, file)) in endpoints.enumerate() {
        let at = format!("src/routes{path}/+server.rs");
        let path = if path.is_empty() { "/" } else { path };
        if cfg.static_output {
            return Err(format!(
                "{at}: Rust endpoints require a server, incompatible with static output"
            ));
        }
        if path.starts_with("/_perk")
            || path == "/perk-sw.js"
            || path.ends_with("/__data.json")
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
        {
            return Err(format!("{at}: use a fixed, non-reserved endpoint path"));
        }
        if registrations.0.contains(path)
            || public.iter().any(|(url, _)| url == path)
            || prepared.pages.iter().any(|page| {
                let optional = page.optional.iter().map(String::as_str).collect::<Vec<_>>();
                perk_config::routing::match_path(&page.pattern, &optional, path).is_some()
            })
        {
            return Err(format!(
                "{at}: endpoint {path} conflicts with a page, action or file"
            ));
        }
        let src = fs::read_to_string(file).map_err(|e| e.to_string())?;
        let ast = syn::parse_file(&src).map_err(|e| format!("{at}: {e}"))?;
        let name = format!("endpoint_{i}");
        let _ = writeln!(
            modules,
            "#[path = {:?}] mod {name};",
            file.display().to_string()
        );
        let mut methods = String::new();
        for item in ast.items {
            if let syn::Item::Fn(f) = item
                && matches!(f.vis, syn::Visibility::Public(_))
            {
                let method = f.sig.ident.to_string();
                if !matches!(
                    method.as_str(),
                    "get" | "put" | "post" | "patch" | "delete" | "options" | "head"
                ) || f.sig.asyncness.is_none()
                {
                    return Err(format!(
                        "{at}: export only pub async HTTP handlers such as pub async fn get()"
                    ));
                }
                let _ = write!(methods, ".{method}({name}::{method})");
            }
        }
        if methods.is_empty() {
            return Err(format!("{at}: expected a pub async HTTP handler"));
        }
        let _ = writeln!(routes, "({path:?}, ::perk::Endpoint::new(){methods}),");
    }
    Ok(routes)
}
