//! `perk check` and `perk routes`: run the page compiler directly,
//! without Cargo, so they answer in milliseconds.

use perk_compiler::{Config, RouteSummary, compile_quiet};

use crate::cargo::{self, Workspace};
use crate::{CliError, value};

pub const CHECK_USAGE: &str = "\
usage: perk check [-p <package>]

Compiles every page, layout and component under src/routes and src/lib and
reports any errors. Rust code is not compiled; use `cargo check` for that.

  -p, --package   the application to check (default: every application in
                  the workspace)
";

pub const ROUTES_USAGE: &str = "\
usage: perk routes [-p <package>]

Lists every route, which clients it has, whether it is prerendered or rendered
per request, and the JavaScript and CSS it ships (before compression, without
Tailwind). A native-only screen is listed as `screen`.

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

fn compile_app(ws: &Workspace) -> Result<Vec<RouteSummary>, String> {
    let dir = ws.dir();
    let routes_dir = dir.join("src/routes");
    if !routes_dir.is_dir() {
        return Err(format!("`{}` has no src/routes directory", ws.package));
    }
    let file = perk_compiler::load_file_config(dir)?;
    let cfg = Config {
        routes_dir,
        out_dir: ws.target.join("perk-check").join(&ws.package),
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

pub fn check(args: Vec<String>) -> Result<(), CliError> {
    let package = package_arg(args)?;
    let apps = cargo::apps(package.as_deref())?;
    let mut failed = Vec::new();
    for ws in &apps {
        match compile_app(ws) {
            Ok(routes) => eprintln!("\x1b[32m    ok\x1b[0m {} ({} routes)", ws.package, routes.len()),
            Err(e) => {
                eprintln!("{e}");
                eprintln!("\x1b[31mfailed\x1b[0m {}", ws.package);
                failed.push(ws.package.clone());
            }
        }
    }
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
    let mut out = format!("{:<width$}  {:<clients$}  {:<8} {:>9} {:>9}\n", "route", "clients", "mode", "JS bytes", "CSS bytes");
    for r in routes {
        let mode = if r.native && !r.web {
            "screen"
        } else if r.prerender {
            "static"
        } else {
            "request"
        };
        out.push_str(&format!("{:<width$}  {:<clients$}  {:<8} {:>9} {:>9}\n", r.path, clients_of(r), mode, r.js_bytes, r.css_bytes));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_table_aligns_columns() {
        let routes = vec![
            RouteSummary { path: "/".into(), prerender: true, web: true, native: false, js_bytes: 0, css_bytes: 120 },
            RouteSummary { path: "/blog/{slug}".into(), prerender: false, web: true, native: true, js_bytes: 3100, css_bytes: 0 },
            RouteSummary { path: "/reader".into(), prerender: false, web: false, native: true, js_bytes: 0, css_bytes: 0 },
        ];
        assert_eq!(
            route_table(&routes),
            "route         clients      mode      JS bytes CSS bytes\n\
             /             web          static           0       120\n\
             /blog/{slug}  web, native  request       3100         0\n\
             /reader       native       screen           0         0\n"
        );
    }
}
