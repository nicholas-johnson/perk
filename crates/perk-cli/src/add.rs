//! `perk add`: writes a starter page, layout or component.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cargo;
use crate::{CliError, value};

pub const USAGE: &str = "\
usage: perk add <page|layout|component> <name> [-p <package>]

  page <route>      src/routes/<route>.perk. `about` serves /about, `blog/[slug]`
                    serves /blog/{slug}, and `/` is the home page
  layout <dir>      src/routes/<dir>/layout.perk, wrapping every page in <dir>
                    (`/` for the whole app)
  component <Name>  src/lib/<Name>.perk, imported with
                    `import <Name> from \"$lib/<Name>.perk\";`

  -p, --package     the application (default: the one in this directory)
";

pub fn main(args: Vec<String>) -> Result<(), CliError> {
    let mut args = args.into_iter();
    let mut package = None;
    let mut positional = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-p" | "--package" => package = Some(value(&mut args, "--package")?),
            "-h" | "--help" => return Err(CliError::Help),
            other if other.starts_with('-') && other != "/" => return Err(CliError::Usage(format!("unknown option `{other}`"))),
            _ => positional.push(arg),
        }
    }
    let [kind, name] = positional.as_slice() else {
        return Err(CliError::Usage(if positional.len() < 2 { "`add` needs a kind and a name".into() } else { format!("unexpected argument `{}`", positional[2]) }));
    };
    let plan = match kind.as_str() {
        "page" => page(name)?,
        "layout" => layout(name)?,
        "component" => component(name)?,
        other => return Err(CliError::Usage(format!("unknown kind `{other}`; use page, layout or component"))),
    };
    let ws = cargo::app(package.as_deref())?;
    let dir = ws.dir();
    for taken in &plan.conflicts {
        if dir.join(taken).exists() {
            return Err(CliError::Failed(format!("{} already exists", taken.display())));
        }
    }
    let path = dir.join(&plan.file);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    fs::write(&path, &plan.body).map_err(|e| format!("writing {}: {e}", path.display()))?;
    eprintln!("\x1b[32m     Created\x1b[0m {} in `{}`", plan.file.display(), ws.package);
    eprintln!("        {}", plan.note);
    Ok(())
}

#[derive(Debug)]
struct Plan {
    file: PathBuf,
    /// Files whose existence means the new one would clash.
    conflicts: Vec<PathBuf>,
    body: String,
    note: String,
}

/// The route's segments without slashes or `.perk`. Empty for the home page.
fn segments(route: &str) -> Result<Vec<&str>, String> {
    let route = route.trim_matches('/');
    let route = route.strip_suffix(".perk").unwrap_or(route);
    if route.is_empty() {
        return Ok(Vec::new());
    }
    let segs: Vec<&str> = route.split('/').collect();
    // Check file safety here. The compiler owns matcher names, parameter
    // grammar, optional/rest constraints and layout reset semantics.
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == segs.len();
        let base = if last { s.split('@').next().unwrap() } else { *s };
        let plain = base.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        let group = base.starts_with('(') && base.ends_with(')');
        let param = base.starts_with('[') && base.ends_with(']');
        if base.is_empty() || base.starts_with('.') || !(plain || group || param)
            || !s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.[]()=@".contains(c))
            || (!last && s.contains('@')) {
            return Err(format!("invalid route segment `{s}`"));
        }
    }
    if segs.last() == Some(&"layout") {
        return Err("`layout` names a layout file; use `perk add layout`".into());
    }
    Ok(segs)
}

fn info(file: &Path) -> Result<(String, Vec<String>), String> {
    perk_compiler::route_info(file.strip_prefix("src/routes").unwrap()).map_err(|d| d.msg)
}

fn page(route: &str) -> Result<Plan, String> {
    let segs = segments(route)?;
    if segs.last().is_some_and(|s| s.starts_with('(')) {
        return Err("a route group is a directory; give the page a name such as (shop)/index".into());
    }
    let routes = Path::new("src/routes");
    let (file, conflicts) = match segs.split_last() {
        None => (routes.join("index.perk"), vec![routes.join("index.perk")]),
        Some((last, parent)) => {
            let dir = parent.iter().fold(routes.to_path_buf(), |d, s| d.join(s));
            let flat = dir.join(format!("{last}.perk"));
            let nested = dir.join(last).join("index.perk");
            (flat.clone(), vec![flat, nested])
        }
    };
    let (pattern, params) = info(&file)?;
    let title = pattern.split('/').rev()
        .find(|s| !s.is_empty() && !s.starts_with('{'))
        .map(title_case).unwrap_or_else(|| "Home".into());
    let mut body = format!("<title>{title}</title>\n\n<h1>{title}</h1>\n");
    if let Some(p) = params.first() {
        // Show route file syntax without group directories or layout resets.
        let parts = segs.iter().filter(|s| !s.starts_with('('))
            .map(|s| s.split('@').next().unwrap()).collect::<Vec<_>>();
        let display = format!("/{}", parts.strip_suffix(&["index"]).unwrap_or(&parts).join("/"));
        body.push_str(&format!("<p>This page serves <code>{display}</code>. Here <code>{p}</code> is <strong>{{{p}}}</strong>.</p>\n"));
    } else {
        body.push_str(&format!("<p>This page serves <code>{pattern}</code>. Edit it in <code>{}</code>.</p>\n", file.display()));
    }
    Ok(Plan { note: format!("serves {pattern}"), file, conflicts, body })
}

fn layout(dir: &str) -> Result<Plan, String> {
    let segs = segments(dir)?;
    if segs.iter().any(|s| s.contains('@')) {
        return Err("a layout reset belongs on a page".into());
    }
    let file = segs.iter().fold(PathBuf::from("src/routes"), |d, s| d.join(s)).join("layout.perk");
    let body = "<header>\n  <a href=\"/\">Home</a>\n</header>\n<slot />\n".to_owned();
    let (pattern, _) = info(&file.with_file_name("index.perk"))?;
    let scope = if segs.is_empty() { "every page".into() } else { format!("pages under {pattern} in {}", file.parent().unwrap().display()) };
    Ok(Plan { note: format!("wraps {scope}"), conflicts: vec![file.clone()], file, body })
}

fn component(name: &str) -> Result<Plan, String> {
    let name = name.strip_suffix(".perk").unwrap_or(name);
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_alphanumeric());
    if !ok {
        return Err(format!("`{name}` isn't a component name: use PascalCase, such as `Button` or `UserCard`"));
    }
    let class = kebab(name);
    let file = PathBuf::from(format!("src/lib/{name}.perk"));
    let body = format!(
        "<div class=\"{class}\">\n  <strong>{{label}}</strong>\n  <slot />\n</div>\n\n<style>\n  .{class} {{ display: block; }}\n</style>\n"
    );
    let note = format!("use it with `import {name} from \"$lib/{name}.perk\";` and `<{name} label=\"…\">…</{name}>`");
    Ok(Plan { conflicts: vec![file.clone()], file, body, note })
}

fn title_case(s: &str) -> String {
    s.split(['-', '_', '.'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn kebab(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_map_to_files_and_urls() {
        let p = page("about").unwrap();
        assert_eq!(p.file, Path::new("src/routes/about.perk"));
        assert_eq!(p.conflicts[1], Path::new("src/routes/about/index.perk"));
        assert!(p.body.contains("<title>About</title>"));
        let p = page("/blog/[slug]").unwrap();
        assert_eq!(p.file, Path::new("src/routes/blog/[slug].perk"));
        assert_eq!(p.note, "serves /blog/{slug}");
        assert!(p.body.contains("<code>/blog/[slug]</code>"));
        assert!(p.body.contains("<strong>{slug}</strong>"));
        assert_eq!(page("/").unwrap().file, Path::new("src/routes/index.perk"));
    }

    #[test]
    fn grouped_pages_use_compiler_urls_and_bare_parameter_names() {
        let p = page("(shop)/product/[id=int]@(shop)").unwrap();
        assert_eq!(p.file, Path::new("src/routes/(shop)/product/[id=int]@(shop).perk"));
        assert_eq!(p.note, "serves /product/{id=int}");
        assert!(p.body.contains("<strong>{id}</strong>"));
        assert!(page("blog/[[slug=alpha]]").unwrap().body.contains("{slug}"));
        assert!(page("docs/[...path]").unwrap().body.contains("{path}"));
        assert!(layout("(shop)").is_ok());
        assert!(page("blog/[id=invalid]").is_err());
        assert!(page("blog/show@(missing)").is_err());
        assert!(page("(group)/../escape").is_err());
    }

    #[test]
    fn bad_routes_are_rejected() {
        assert!(page("a/[x]/[y]").is_ok());
        assert!(page("docs/[...path]").is_ok());
        assert!(page("blog/[[slug]]").is_ok());
        assert!(page("docs/[...path]/edit").is_err());
        assert!(page("a b").is_err());
        assert!(page("[1x]").is_err());
        assert!(page("blog/layout").is_err());
        assert!(page("../escape").is_err());
    }

    #[test]
    fn layouts_and_components() {
        assert_eq!(layout("/").unwrap().file, Path::new("src/routes/layout.perk"));
        assert_eq!(layout("blog").unwrap().file, Path::new("src/routes/blog/layout.perk"));
        let c = component("UserCard").unwrap();
        assert_eq!(c.file, Path::new("src/lib/UserCard.perk"));
        assert!(c.body.contains("class=\"user-card\""));
        assert!(component("button").is_err());
    }
}
