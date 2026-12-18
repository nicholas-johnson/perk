//! `perk check` and `perk routes`: run the page compiler directly,
//! without Cargo, so they answer in milliseconds.

use perk_compiler::{Config, RouteSummary, compile_quiet};

use crate::cargo::{self, Workspace};
use crate::{CliError, value};

pub const CHECK_USAGE: &str = "\
usage: perk check [--json] [--typescript] [-p <package>]

  --typescript    check typed templates with Node and a locally installed TypeScript compiler
  --json          emit an array of diagnostics with UTF-8 byte ranges

Compiles every page, layout and component under src/routes and src/lib and
reports any errors. Rust code is not compiled; use `cargo check` for that.

  -p, --package   the application to check (default: every application in
                  the workspace)
";

pub const TYPES_USAGE: &str = "\
usage: perk types [--operations] [-p <package>]

Writes TypeScript declarations for web routes, browser data and action replies
to standard output. For example, `perk types > src/perk.d.ts`.
Use `perk types --operations > src/operations.d.ts` for the $operations module.

  -p, --package   the application (default: the one in this directory)
";

pub const ROUTES_USAGE: &str = "\
usage: perk routes [-p <package>]

Lists every route, which clients it has, whether it is prerendered or rendered
per request, and its JS and CSS bytes (excluding Tailwind). JS totals include
the page, core, loader, navigation, lifecycle and form modules. The final column estimates
gzipped JS bytes. A native-only screen is listed as `screen`.

  -p, --package   the application (default: the one in this directory)
";

fn package_arg(args: Vec<String>) -> Result<Option<String>, CliError> {
    let mut args = args.into_iter();
    let mut package = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-p" | "--package" => package = Some(value(&mut args, "--package")?),
            "-h" | "--help" => return Err(CliError::Help),
            other => return Err(CliError::Usage(format!("unknown option `{other}`"))),
        }
    }
    Ok(package)
}

fn check_dir(ws: &Workspace) -> std::path::PathBuf {
    ws.target.join("perk-check").join(&ws.package)
}

pub fn types(mut args: Vec<String>) -> Result<(), CliError> {
    let operations = args.iter().any(|arg| arg == "--operations");
    args.retain(|arg| arg != "--operations");
    let package = package_arg(args)?;
    let ws = cargo::app(package.as_deref())?;
    compile_app(&ws)?;
    let types = std::fs::read_to_string(check_dir(&ws).join(if operations { "operations.d.ts" } else { "perk.d.ts" })).map_err(|e| e.to_string())?;
    print!("{types}");
    Ok(())
}

fn compile_app(ws: &Workspace) -> Result<Vec<RouteSummary>, String> {
    let dir = ws.dir();
    let routes_dir = dir.join("src/routes");
    if !routes_dir.is_dir() {
        return Err(format!("`{}` has no src/routes directory", ws.package));
    }
    let file = perk_compiler::load_file_config(dir)?;
    let cfg = Config {
        routes_dir,
        out_dir: check_dir(ws),
        state_type: "crate::AppState".into(),
        sources_module: "crate::sources".into(),
        dev: false,
        crate_dir: dir.to_path_buf(),
        tailwind: None,
        css_scope: file.build.css_scope,
        static_output: file.build.output == perk_compiler::config::Output::Static,
        render_markdown: None,
    };
    compile_quiet(&cfg)
}

fn analyze_views(dir: &std::path::Path, checker: &perk_compiler::tooling::TemplateChecker, out: &mut Vec<perk_compiler::tooling::Diagnostic>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() { continue }
        if path.is_dir() { analyze_views(&path, checker, out); }
        else if path.extension().is_some_and(|e| e == "perk") && let Ok(src) = std::fs::read_to_string(&path) {
            out.extend(perk_compiler::tooling::warnings(&path, &src));
            out.extend(checker.check(&path, &src));
        }
    }
}

pub fn check(mut args: Vec<String>) -> Result<(), CliError> {
    use perk_compiler::tooling::{Diagnostic, capture};
    let json = args.iter().any(|s| s == "--json");
    let typescript = args.iter().any(|s| s == "--typescript");
    args.retain(|s| s != "--json" && s != "--typescript");
    let package = package_arg(args)?;
    let apps = cargo::apps(package.as_deref())?;
    let mut failed = Vec::new();
    let mut all = Vec::new();
    for ws in &apps {
        let (result, mut issues) = capture(|| compile_app(ws));
        let mut analysis = Vec::new();
        let buffers = perk_compiler::tooling::Buffers::new();
        let checker = perk_compiler::tooling::TemplateChecker::new(ws.dir(), &buffers);
        for dir in ["src/routes", "src/lib"] {
            analyze_views(&ws.dir().join(dir), &checker, &mut analysis);
        }
        if typescript {
            match crate::typecheck::check(ws.dir()) {
                Ok(typed) => analysis.extend(typed),
                Err(message) => analysis.push(Diagnostic {
                    file: ws.dir().join("package.json"), start:0, end:0, line:1, column:1,
                    severity:"error", message, help:None,
                }),
            }
        }
        let valid = result.is_ok() && !analysis.iter().any(|i| i.severity == "error");
        if !valid { failed.push(ws.package.clone()); }
        match result {
            Ok(routes) => if !json && valid { eprintln!("\x1b[32m    ok\x1b[0m {} ({} routes)", ws.package, routes.len()); },
            Err(e) => {
                if !json { eprintln!("{e}"); }
                if !issues.iter().any(|i| i.severity == "error") {
                    issues.push(Diagnostic {file: "perk.toml".into(), start:0, end:0, line:1, column:1, severity:"error",message:e, help:None});
                }
            }
        }
        if !json {
            for issue in &analysis {
                eprintln!("{}: {}:{}:{}: {} {}", issue.severity, issue.file.display(), issue.line, issue.column, issue.message, issue.help.as_deref().unwrap_or(""));
            }
        }
        issues.extend(analysis);
        issues.sort_by(|a,b| (&a.file,a.start).cmp(&(&b.file,b.start)));
        for mut issue in issues {
            issue.file = ws.dir().join(issue.file);
            all.push(issue);
        }
    }
    if json { println!("{}",serde_json::to_string(&all).map_err(|e|e.to_string())?); }
    if failed.is_empty() { Ok(()) } else { Err(CliError::Failed(format!("pages failed to compile in {}", failed.join(", ")))) }
}

pub fn routes(args: Vec<String>) -> Result<(), CliError> {
    let package = package_arg(args)?;
    let ws = cargo::app(package.as_deref())?;
    let routes = compile_app(&ws)?;
    print!("{}", route_table(&routes));
    Ok(())
}

fn clients_of(r: &RouteSummary) -> &'static str {
    match (r.web, r.native) {
        (true, true) => "web, native",
        (false, true) => "native",
        _ => "web",
    }
}

fn route_table(routes: &[RouteSummary]) -> String {
    let width = routes.iter().map(|r| r.path.len()).max().unwrap_or(0).max("route".len());
    let clients = routes.iter().map(|r| clients_of(r).len()).max().unwrap_or(0).max("clients".len());
    let mut out = format!("{:<width$}  {:<clients$}  {:<8} {:>9} {:>9}  JS breakdown (page/core/load/nav/life/forms)  gzip\n", "route", "clients", "mode", "JS bytes", "CSS bytes");
    for r in routes {
        let mode = if r.native && !r.web {
            "screen"
        } else if r.prerender {
            "static"
        } else {
            "request"
        };
        let js = r.js;
        let parts = format!("{}/{}/{}/{}/{}/{}", js.page, js.runtime, js.loading, js.navigation, js.lifecycle, js.forms);
        out.push_str(&format!("{:<width$}  {:<clients$}  {:<8} {:>9} {:>9}  {parts:<44} {}\n", r.path, clients_of(r), mode, r.js_bytes, r.css_bytes, js.gzip));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_table_aligns_columns() {
        let routes = vec![
            RouteSummary { path: "/".into(), prerender: true, web: true, native: false, js_bytes: 0, js: Default::default(), css_bytes: 120 },
            RouteSummary { path: "/blog/{slug}".into(), prerender: false, web: true, native: true, js_bytes: 3100, js: perk_compiler::JsSizes { page: 100, runtime: 3000, gzip: 900, ..Default::default() }, css_bytes: 0 },
            RouteSummary { path: "/reader".into(), prerender: false, web: false, native: true, js_bytes: 0, js: Default::default(), css_bytes: 0 },
        ];
        let table = route_table(&routes);
        assert!(table.contains("/blog/{slug}  web, native  request       3100         0  100/3000/0/0"));
        assert!(table.contains("/reader       native       screen           0         0  0/0/0/0"));
        assert!(table.lines().nth(2).unwrap().ends_with(" 900"));
    }
}
