//! Perk compiler.
//!
//! Reads `.perk` page files from a routes directory and writes:
//! - one Rust file with a `render` function per web route, a screen for each
//!   `.native.perk` view, and a manifest,
//! - one browser module per interactive web route plus the shared runtime,
//! - one stylesheet per route that has a `<style>` block, and one per layout
//!   that has one, shared by every page under it,
//! - `src/app.css`, when the crate has one, as an unscoped app-wide sheet,
//! - with Tailwind turned on, one app-wide stylesheet linked from every route.
//!
//! Use [`build_script`] from a crate's `build.rs`, or [`Build`] to turn on
//! options such as Tailwind:
//!
//! ```no_run
//! fn main() {
//!     perk_compiler::Build::new().tailwind().run();
//! }
//! ```

mod browser;
mod module_assets;
mod asset_cache;
mod endpoints;
mod worker;
mod assets;
mod resolvers;
pub mod tooling;
mod operations;
pub use browser::JsSizes;
mod codegen;
mod testing;
mod component;
mod composition;
mod component_features;
mod markdown;
mod css;
mod expr;
mod native;
mod lower;
mod parse;
mod route;
pub use route::route_info;
mod javascript;
mod script;
mod typescript;
mod tailwind;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

pub use codegen::Options;
/// The `perk.toml` schema (shared with the runtime and the CLI).
pub use perk_config as config;
pub use perk_config::Config as FileConfig;

/// Reads `perk.toml` from a crate directory: the defaults when it is
/// missing, and an `error: <file>:<line>:<col>: …` message when it is bad.
pub fn load_file_config(dir: &std::path::Path) -> Result<FileConfig, String> {
    FileConfig::load(dir).map_err(|e| format!("{e}\n"))
}
pub use tailwind::{TAILWIND_ENV, Tailwind};

const RUNTIME_JS: &str = include_str!("runtime.js");

/// Every native screen of the app, as one JSON file under the output
/// directory: `{"v":2,"screens":[{"path","params","optional","document"}],"not_found"}`.
/// `perk native` puts it inside the phone app.
pub const NATIVE_SCREENS: &str = "perk_native/screens.json";

/// The highest supported schema version of [`NATIVE_SCREENS`] and of each screen's document.
pub use native::{DOCUMENT_VERSION as NATIVE_VERSION, NativeContract, NativeType};

/// The browser runtime. Lines between `// dev:start` and `// dev:end` are
/// hooks for the `perk dev` client; production builds leave them out.
pub fn runtime_js(dev: bool) -> String {
    browser_source(RUNTIME_JS, dev)
}

fn browser_source(source: &str, dev: bool) -> String {
    browser_variant(source, dev, true)
}

fn browser_variant(source: &str, dev: bool, keyed: bool) -> String {
    let mut out = String::with_capacity(source.len());
    let mut skipping = false;
    for line in source.split_inclusive('\n') {
        match line.trim() {
            "// dev:start" => skipping = !dev,
            "// keyed:start" => skipping = !keyed,
            "// dev:end" | "// keyed:end" => skipping = false,
            _ if !skipping => out.push_str(line),
            _ => {}
        }
    }
    if dev {
        return out;
    }
    // Only Perk's own shared modules go through this pass. Keep application
    // code and the generated import prelude intact for bundling and inspection.
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, &out, oxc_span::SourceType::mjs()).parse();
    assert!(parsed.errors.is_empty(), "invalid built-in browser module: {:?}", parsed.errors);
    let names = oxc_mangler::Mangler::default().build(&parsed.program);
    oxc_codegen::Codegen::new()
        .with_options(oxc_codegen::CodegenOptions::minify())
        .with_scoping(Some(names.scoping))
        .build(&parsed.program)
        .code
}

/// A compile error at a byte offset in a page file.
#[derive(Debug, Clone)]
pub struct Diag {
    pub pos: usize,
    pub msg: String,
    pub help: Option<String>,
}

impl Diag {
    pub fn new(pos: usize, msg: impl Into<String>) -> Self {
        Self { pos, msg: msg.into(), help: None }
    }

    pub fn help(mut self, h: impl Into<String>) -> Self {
        self.help = Some(h.into());
        self
    }

    /// Formats the diagnostic with the offending source line, rustc style.
    pub fn render(&self, file: &str, src: &str) -> String {
        let pos = src.floor_char_boundary(self.pos.min(src.len()));
        tooling::record(file, src, pos, self);
        let line_start = src[..pos].rfind('\n').map_or(0, |i| i + 1);
        let line_no = src[..pos].matches('\n').count() + 1;
        let line_end = src[pos..].find('\n').map_or(src.len(), |i| pos + i);
        let col = src[line_start..pos].chars().count() + 1;
        let gutter = " ".repeat(line_no.to_string().len());
        let mut s = format!("error: {}\n{gutter}--> {file}:{line_no}:{col}\n{gutter} |\n{line_no} | {}\n{gutter} | {}^\n", self.msg, &src[line_start..line_end], " ".repeat(col - 1));
        if let Some(h) = &self.help {
            let _ = writeln!(s, "{gutter} = help: {h}");
        }
        s
    }
}

/// The result of compiling one page in isolation (used by tests and tools).
pub struct CompiledPage {
    pub rust: String,
    pub js: Option<String>,
    pub css: Option<String>,
    pub prerender: bool,
    pub server_sources: Vec<String>,
    pub client_sources: Vec<String>,
}

impl CompiledPage {
    /// Show a standalone page with production asset names and sizes. External
    /// dependencies are bundled only in a project build.
    pub fn browser_preview(&self) -> Option<(String, JsSizes)> {
        self.js.as_ref().map(|js| browser::Browser::new(false).link(js, None, &Default::default()))
    }
}

pub fn compile_page(src: &str, opts: &Options) -> Result<CompiledPage, Diag> {
    let mut page = parse::parse(src)?;
    css::apply(&mut page.style, page.style_global, &mut page.nodes).map_err(|err| {
        Diag::new(page.style_at.unwrap_or(0) + err.pos, err.msg).help("selectors are scoped to this file. Wrap one in `:global(...)`, or mark the block `<style global>`")
    })?;
    let out = codegen::generate(&page, opts)?;
    Ok(CompiledPage { rust: out.rust, js: out.js, css: out.css, prerender: out.prerender, server_sources: out.server_sources, client_sources: out.client_sources })
}

pub struct Config {
    pub routes_dir: PathBuf,
    pub out_dir: PathBuf,
    /// Path of the application state type, e.g. `crate::AppState`.
    pub state_type: String,
    /// Module holding the source resolvers, e.g. `crate::sources`.
    pub sources_module: String,
    /// Include the runtime hooks `perk dev` uses to update pages in place.
    pub dev: bool,
    /// The crate's root directory. Tailwind runs here.
    pub crate_dir: PathBuf,
    /// Generate an app-wide Tailwind stylesheet. Off when `None`.
    pub tailwind: Option<Tailwind>,
    /// Scope `<style>` blocks to the file that wrote them. On unless
    /// `perk.toml` sets `[build] css_scope = false`.
    pub css_scope: bool,
    /// `[build] output = "static"`: every page is prerendered unless it
    /// says otherwise, which is then an error.
    pub static_output: bool,
    /// Replaces the default Markdown renderer. `None` uses GitHub-flavoured
    /// Markdown. The string is the file body after front matter is removed.
    pub render_markdown: Option<markdown::RenderFn>,
}

pub use markdown::{CatalogEntry as MarkdownPage, Heading as MarkdownHeading, Rendered as MarkdownRendered, SearchChunk as MarkdownSearch};

/// Per-route numbers reported by a build.
pub struct RouteSummary {
    pub path: String,
    pub prerender: bool,
    /// The path has a web view, compiled to HTML.
    pub web: bool,
    /// The path has a native screen (`.native.perk`).
    pub native: bool,
    pub js_bytes: usize,
    pub js: JsSizes,
    pub css_bytes: usize,
}

/// `blog/[slug].perk` and `blog/[slug].native.perk` share one module stem.
fn module_stem(rel: &std::path::Path) -> String {
    native::route_rel(rel).with_extension("").to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// Use the parser's module records, so comments and strings cannot trigger
/// bundling. TypeScript dependencies are still compiled by esbuild.
pub(crate) fn needs_browser_bundle(js: &str) -> bool {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, js, oxc_span::SourceType::ts()).parse();
    parsed.module_record.requested_modules.keys().any(|spec| {
        let bare = !spec.starts_with('.') && !spec.starts_with('/') && !spec.contains("://");
        bare || spec.ends_with(".ts") || spec.ends_with(".tsx")
    })
}

/// Runs `esbuild` when the page imports a package or a TypeScript file.
/// The server never executes the result. Without `esbuild` on `PATH`, the
/// module is left as the compiler wrote it.
fn bundle_browser(js: &str, imports: &[&str], project: &Path) -> String {
    if !needs_browser_bundle(js) {
        return js.to_owned();
    }
    let source = project.join("perk-page.mjs");
    let result = std::process::Command::new("esbuild")
        .arg("--bundle")
        .args(imports.iter().map(|name| format!("--external:./{name}")))
        .arg("--format=esm")
        .arg("--platform=browser")
        .arg(format!("--sourcefile={}", source.display()))
        .current_dir(project)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(js.as_bytes());
            }
            child.wait_with_output()
        });
    match result {
        Ok(output) if output.status.success() => String::from_utf8(output.stdout).unwrap_or_else(|_| js.to_owned()),
        _ => {
            eprintln!("perk: a page imports a package or a TypeScript file. Install esbuild and put it on PATH to bundle it for the browser.");
            js.to_owned()
        }
    }
}

/// 64-bit FNV-1a for content-addressed assets and CSS scope ids.
pub(crate) fn hash(s: &str) -> String {
    hash_bytes(s.as_bytes())
}

pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", h >> 32)
}

/// Above this many bytes in all, `public/` gets a warning: every file is
/// built into the binary.
const PUBLIC_WARN_BYTES: u64 = 10 * 1024 * 1024;

/// Every file under `public/`: `(url path, file)`, sorted. Editor and
/// system clutter is skipped; other dotfiles, such as `.nojekyll`, are kept.
fn public_files(dir: &std::path::Path) -> Result<Vec<(String, PathBuf)>, String> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
        let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), ".DS_Store" | "Thumbs.db" | ".git") || name.ends_with('~') || name.ends_with(".swp") {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out)?;
            } else {
                let rel = p.strip_prefix(root).unwrap();
                let url: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                out.push((format!("/{}", url.join("/")), p.canonicalize()?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if dir.is_dir() {
        walk(dir, dir, &mut out).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    }
    Ok(out)
}

/// A content type from a file name, for `public/`.
fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "xml" => "application/xml",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Compiles every page under `routes_dir`. On failure, returns rendered
/// diagnostics for all pages that failed. `layout.perk` files wrap the pages
/// in their directory; they are not routes.
pub fn compile(cfg: &Config) -> Result<Vec<RouteSummary>, String> {
    compile_inner(cfg, true)
}

/// [`compile`] for tools such as `perk check`: the same output, without
/// the `cargo:rerun-if-changed` lines a build script prints.
pub fn compile_quiet(cfg: &Config) -> Result<Vec<RouteSummary>, String> {
    compile_inner(cfg, false)
}

fn compile_inner(cfg: &Config, cargo_directives: bool) -> Result<Vec<RouteSummary>, String> {
    let render = cfg.render_markdown.unwrap_or(markdown::default_render);
    let prepared = route::prepare(&cfg.routes_dir, cfg.css_scope, render)?;
    if cargo_directives {
        for path in prepared.component_files.iter().chain(&prepared.assets.inputs) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let opts = Options { state_type: &cfg.state_type, sources_module: &cfg.sources_module };
    let asset_dir = cfg.out_dir.join("perk_assets");
    fs::create_dir_all(&asset_dir).map_err(|e| e.to_string())?;

    let operations = operations::Operations::load(&cfg.crate_dir, cargo_directives)?;
    let mut browser = browser::Browser::new(cfg.dev);
    let mut assets: Vec<(String, &str, String)> = Vec::new();
    let testing = cargo_directives && testing::enabled();
    let mut points = std::collections::BTreeMap::new();
    let file_config = load_file_config(&cfg.crate_dir)?;
    let registration = worker::registration(!cfg.dev && file_config.build.service_worker, &mut assets);
    let mut modules = String::new();
    let mut routes = String::new();
    let mut summaries = Vec::new();
    let mut errors = String::new();

    let types = resolvers::Resolvers::load(&cfg.crate_dir);
    if cargo_directives {
        for input in &types.inputs {
            println!("cargo:rerun-if-changed={}", input.display());
        }
    }
    let generate = |file: &route::PreparedPage| {
        codegen::generate_probed(
            &file.page, &opts, &file.params, file.markdown.as_ref(), &types,
            testing.then_some(file.pattern.as_str()), registration.as_ref().map(|r| r.0.as_str()),
        )
    };
    // Direct page checks skip the configured module command.
    let build = &file_config.build;
    let command = build.module_command.as_deref().filter(|_| cargo_directives);
    let mut processed = module_assets::Modules::default();
    let mut web = std::collections::BTreeMap::new();
    let mut cache = if cargo_directives && (command.is_some() || cfg.tailwind.is_some()) {
        Some(asset_cache::Cache::open(cfg, &build.asset_inputs)?)
    } else { None };
    if command.is_some() || cfg.tailwind.is_some() {
        // Generate once, before app-wide CSS, so layout and component calls
        // participate in scanning even when they occur on the last route.
        for file in prepared.pages.iter().filter(|p| p.client != native::Client::Native) {
            let page = generate(file);
            let changes = match page.as_ref().ok().and_then(|p| p.js.as_ref()) {
                Some(js) => processed.collect(js, &cfg.crate_dir, command.is_some())
                    .map_err(|e| format!("src/routes/{}: {e}", file.display))?,
                None => vec![],
            };
            web.insert(&file.rel, (page, changes));
        }
        if let (Some(args), Some(cache)) = (command, &mut cache) {
            processed.build(cfg, args, cache)?;
        }
        for (page, changes) in web.values_mut() {
            if let Ok(page) = page && let Some(js) = &mut page.js {
                processed.link(js, std::mem::take(changes));
            }
        }
        if cargo_directives {
            for path in processed.sources.iter().chain(&build.asset_inputs) {
                println!("cargo:rerun-if-changed={}", cfg.crate_dir.join(path).display());
            }
        }
        assets.extend(processed.bundles.into_iter().map(|(name, js)| (name, "text/javascript; charset=utf-8", js)));
    }

    // App-wide stylesheets, linked from every page before its own `<style>`.
    let mut global_css: Vec<String> = Vec::new();
    let mut global_css_bytes = 0;
    if let Some(tw) = &cfg.tailwind {
        let css = match &mut cache {
            Some(cache) => tw.cached(&cfg.crate_dir, &processed.sources, cache)?,
            None => tw.run_with_sources(&cfg.crate_dir, &processed.sources)?,
        };
        let name = format!("tailwind.{}.css", hash(&css));
        processed.outputs.insert("tailwind".into(), format!("assets/{name}"));
        global_css_bytes += css.len();
        global_css.push(format!("/_perk/assets/{name}"));
        assets.push((name, "text/css; charset=utf-8", css));
    }
    // `src/app.css`: one unscoped stylesheet for the whole app.
    let app_css_path = cfg.crate_dir.join("src/app.css");
    if app_css_path.is_file() {
        let css = fs::read_to_string(&app_css_path).map_err(|e| format!("reading {}: {e}", app_css_path.display()))?;
        if !css.trim().is_empty() {
            let name = format!("app.{}.css", hash(&css));
            global_css_bytes += css.len();
            global_css.push(format!("/_perk/assets/{name}"));
            assets.push((name, "text/css; charset=utf-8", css));
        }
    }
    let mut declarations = typescript::PRELUDE.to_owned();
    let mut layout_sheets: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut not_found = "None".to_owned();
    let mut error_page_render = "None".to_owned();
    let mut native_not_found = "None".to_owned();
    let mut screens = String::new();
    let mut native_only = String::new();
    // Native files sort before the web file of the same route (`n` < `p`).
    struct PendingNative {
        layouts: Vec<String>,
        stem: String,
        pattern: String,
        params: Vec<String>,
        optional: Vec<String>,
        has_data: bool,
        paired: bool,
        document: String,
    }
    let mut pending: Vec<PendingNative> = Vec::new();
    let mut native_not_found_document: Option<String> = None;
    let mut native_version = 1;

    // Groups and layout resets can put the two views in different directories.
    // Compile all native views before associating them by public pattern.
    let mut files = prepared.pages.iter().collect::<Vec<_>>();
    files.sort_by_key(|f| f.client != native::Client::Native);
    let mut stems = std::collections::BTreeMap::new();
    let mut used = std::collections::BTreeSet::new();
    for file in &files {
        let mut stem = module_stem(&file.rel);
        if !used.insert((file.client.as_str(), stem.clone())) {
            stem.push_str(&format!("_{}", hash(&file.display)));
        }
        stems.insert(&file.rel, stem);
    }
    for file in files {
        let stem = stems[&file.rel].clone();
        let display = &file.display;
        if file.client == native::Client::Native {
            let page = match codegen::generate_native(&file.page, &opts, &file.params, file_config.native.breakpoints) {
                Ok(p) => p,
                Err(d) => {
                    errors.push_str(&route::render_diag(&prepared.spans, &d));
                    continue;
                }
            };
            if cfg.static_output && !file.not_found && page.has_data {
                let _ = writeln!(errors, "error: src/routes/{display}: a native screen that loads a source needs a server; perk.toml sets `[build] output = \"static\"`\n");
            }
            let pairs: Vec<String> = file.params.iter().map(|p| format!("({p:?}.into(), self.{}.clone())", codegen::raw_ident(p))).collect();
            let params_impl = if file.not_found {
                String::new()
            } else {
                format!("impl ::perk::RouteParams for Params {{\n    const PATTERN: &'static str = {:?};\n    fn pairs(&self) -> ::std::vec::Vec<(::std::string::String, ::std::string::String)> {{ vec![{}] }}\n}}\n", file.pattern, pairs.join(", "))
            };
            let _ = writeln!(
                modules,
                "/// Compiled from `src/routes/{display}`.\n#[allow(unused, unused_mut, non_snake_case, non_upper_case_globals, clippy::all)]\npub mod native_{stem} {{\n{}{params_impl}}}\n",
                page.rust
            );
            if page.plan.requires_v2 { native_version = native::DOCUMENT_VERSION; }
            if file.not_found {
                native_not_found = format!("Some(native_{stem}::DOCUMENT)");
                native_not_found_document = Some(page.document);
                continue;
            }
            pending.push(PendingNative { layouts: file.layouts.clone(), stem, pattern: file.pattern.clone(), params: file.params.clone(), optional: file.optional.clone(), has_data: page.has_data, paired: false, document: page.document });
            continue;
        }
        let page = match web.remove(&file.rel).map(|(page, _)| page).unwrap_or_else(|| generate(file)) {
            Ok(p) => p,
            Err(d) => {
                errors.push_str(&route::render_diag(&prepared.spans, &d));
                continue;
            }
        };
        if let Some(probes) = page.probes {
            probes.manifest(&prepared.spans, display, &mut points);
        }
        let path = file.pattern.clone();
        if !file.not_found && !file.error_page {
            let _ = writeln!(declarations, "  {path:?}: {};", page.declaration);
        }
        let prerender = !file.error_page && (file.not_found || file.page.prerender.unwrap_or(cfg.static_output));
        if cfg.static_output && !file.not_found && !file.error_page {
            let at = format!("src/routes/{display}");
            if file.page.prerender == Some(false) {
                let _ = writeln!(errors, "error: {at}: `prerender = false`, but perk.toml sets `[build] output = \"static\"`\n");
            }
            for s in &page.client_sources {
                let _ = writeln!(errors, "error: {at}: `{s}` loads with `load=\"client\"`, which needs a server; perk.toml sets `[build] output = \"static\"`\n  = help: use `load=\"server\"`; the data is read when the site is built\n");
            }
        }
        if page.streaming && (prerender || cfg.static_output) {
            let _ = writeln!(errors, "error: src/routes/{display}: streamed sources require a request-rendered page; use load=\"server\" for static HTML");
        }
        if page.post_form && prerender {
            let at = format!("src/routes/{display}");
            if cfg.static_output && !file.not_found && !file.error_page {
                let _ = writeln!(errors, "error: {at}: a `<form method=\"post\">` needs a server; perk.toml sets `[build] output = \"static\"`\n");
            } else {
                let help = if file.not_found { "`404.perk` is always prerendered; remove the form" } else { "remove `prerender`, or remove the form" };
                let _ = writeln!(errors, "error: {at}: a `<form method=\"post\">` on a prerendered page gets a CSRF token that will not validate\n  = help: {help}\n");
            }
        }

        let mut sizes = JsSizes::default();
        let entry = page.js.map(|js| operations.link(js, cfg.static_output, cfg.dev)
            .map_err(|e| format!("src/routes/{display}: {e}"))).transpose()?;
        let js_url = entry.as_ref().map(|js| {
            let (js, report) = browser.link(js, Some(&cfg.crate_dir), &processed.outputs);
            sizes = report;
            let name = format!("{stem}.{}.js", hash(&js));
            assets.push((name.clone(), "text/javascript; charset=utf-8", js));
            format!("/_perk/assets/{name}")
        });
        let mut helper = String::new();
        if page.parallel {
            let js = browser_source(include_str!("parallel.js"), cfg.dev);
            let name = format!("parallel.{}.js", hash(&js));
            sizes.page += js.len();
            sizes.gzip += browser::gzip_len(&js);
            if !assets.iter().any(|(n, _, _)| n == &name) {
                assets.push((name.clone(), "text/javascript; charset=utf-8", js));
            }
            helper = format!("const PARALLEL_JS: &str = {name:?};");
        }
        if let Some((_, raw, gzip)) = &registration {
            sizes.page += raw;
            sizes.gzip += gzip;
        }
        let js_bytes = sizes.total();
        let mut css_bytes = global_css_bytes + page.css.as_ref().map_or(0, String::len);
        let mut css_urls = global_css.clone();
        for (layout, css) in &file.layout_css {
            let name = format!("{layout}.{}.css", hash(css));
            css_bytes += css.len();
            if layout_sheets.insert(name.clone()) {
                assets.push((name.clone(), "text/css; charset=utf-8", css.clone()));
            }
            css_urls.push(format!("/_perk/assets/{name}"));
        }
        if let Some(css) = &page.css {
            let name = format!("{stem}.{}.css", hash(css));
            assets.push((name.clone(), "text/css; charset=utf-8", css.to_string()));
            css_urls.push(format!("/_perk/assets/{name}"));
        }

        let pairs: Vec<String> = file.params.iter().map(|p| format!("({p:?}.into(), self.{}.clone())", codegen::raw_ident(p))).collect();
        let params_impl = if file.not_found || file.error_page {
            String::new()
        } else {
            format!("impl ::perk::RouteParams for Params {{\n    const PATTERN: &'static str = {path:?};\n    fn pairs(&self) -> ::std::vec::Vec<(::std::string::String, ::std::string::String)> {{ vec![{}] }}\n}}\n", pairs.join(", "))
        };
        let _ = writeln!(
            modules,
            "/// Compiled from `src/routes/{display}`.\n#[allow(unused, unused_mut, non_snake_case, non_upper_case_globals, clippy::all)]\npub mod page_{stem} {{\n{helper}const CSS: &[&str] = &{:?};\nconst JS: Option<&str> = {:?};\n{}{params_impl}}}\n",
            css_urls, js_url, page.rust
        );
        if file.not_found {
            not_found = format!("Some(page_{stem}::render_boxed)");
            continue;
        }
        if file.error_page {
            if file.rel == std::path::Path::new("error.perk") {
                error_page_render = format!("Some(page_{stem}::render_boxed)");
            }
            continue;
        }
        let params = &file.params;
        let optional = &file.optional;
        let data = if page.has_data { format!("Some(page_{stem}::data_boxed)") } else { "None".into() };
        let native_data = match pending.iter_mut().find(|n| n.pattern == path) {
            Some(n) => {
                n.paired = true;
                if n.has_data { format!("Some(native_{}::data_boxed)", n.stem) } else { "None".into() }
            }
            None => "None".into(),
        };
        let has_native = native_data != "None" || pending.iter().any(|n| n.pattern == path && n.paired);
        let trailing_slash = file.page.trailing_slash.unwrap_or("never");
        // Error boundaries follow the source directory, including pathless groups.
        let error_pages = file.rel.ancestors().skip(1)
            .filter(|dir| !dir.as_os_str().is_empty())
            .filter_map(|dir| stems.get(&dir.join("error.perk")))
            .map(|name| format!("page_{name}::render_boxed"))
            .collect::<Vec<_>>().join(", ");
        let layouts = &file.layouts;
        let _ = writeln!(routes, "::perk::Route {{ path: {path:?}, params: &{params:?}, prerender: {prerender}, render: page_{stem}::render_boxed, data: {data}, native_data: {native_data}, optional: &{optional:?}, js_bytes: {js_bytes}, css_bytes: {css_bytes}, trailing_slash: {trailing_slash:?}, layouts: &{layouts:?}, error_pages: vec![{error_pages}] }},");
        summaries.push(RouteSummary { path, prerender, web: true, native: has_native, js_bytes, js: sizes, css_bytes });
    }
    for n in &pending {
        let params = &n.params;
        let optional = &n.optional;
        let layouts = &n.layouts;
        let _ = writeln!(screens, "            ::perk::Screen {{ path: {:?}, params: &{params:?}, optional: &{optional:?}, layouts: &{layouts:?}, document: native_{}::DOCUMENT }},", n.pattern, n.stem);
        if !n.paired {
            if n.has_data {
                let _ = writeln!(native_only, "            ::perk::NativeData {{ path: {:?}, params: &{params:?}, optional: &{optional:?}, data: native_{}::data_boxed }},", n.pattern, n.stem);
            }
            summaries.push(RouteSummary { path: n.pattern.clone(), prerender: false, web: false, native: true, js_bytes: 0, js: JsSizes::default(), css_bytes: 0 });
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    assets.extend(browser.assets());

    // Every native screen in one file: what `perk native` puts inside the app.
    let screens_path = cfg.out_dir.join(NATIVE_SCREENS);
    fs::create_dir_all(screens_path.parent().unwrap()).map_err(|e| e.to_string())?;
    let names = |list: &[String]| list.iter().map(|n| native::jstr(n)).collect::<Vec<_>>().join(",");
    let screen_list: Vec<String> =
        pending.iter().map(|n| format!("{{\"path\":{},\"params\":[{}],\"optional\":[{}],\"document\":{}}}", native::jstr(&n.pattern), names(&n.params), names(&n.optional), n.document)).collect();
    let screens_json = format!("{{\"v\":{},\"screens\":[{}],\"not_found\":{}}}\n", native_version, screen_list.join(","), native_not_found_document.as_deref().unwrap_or("null"));
    fs::write(&screens_path, screens_json).map_err(|e| e.to_string())?;

    // `public/`: copied as it is, at the same paths.
    let public = public_files(&cfg.crate_dir.join("public"))?;
    let endpoints = endpoints::compile(cfg, &prepared, &public, &mut modules, cargo_directives)?;
    let mut public_bytes = 0u64;
    let mut public_out = String::new();
    if command.is_some() || cfg.tailwind.is_some() {
        let json = serde_json::to_string_pretty(&processed.outputs).map_err(|e| e.to_string())?;
        fs::write(cfg.out_dir.join("asset-manifest.json"), &json).map_err(|e| e.to_string())?;
        let _ = writeln!(public_out,
            r#"            ::perk::PublicFile {{ path: "/_perk/asset-manifest.json", content_type: "application/json", body: include_bytes!(concat!(env!("OUT_DIR"), "/asset-manifest.json")), etag: {:?} }},"#,
            hash(&json));
    }
    if registration.is_some() {
        if public.iter().any(|(url, _)| url == "/perk-sw.js") || summaries.iter().any(|r| r.path == "/perk-sw.js") {
            return Err("service_worker reserves /perk-sw.js".into());
        }
        worker::emit(cfg, &assets, &prepared.assets, &mut public_out)?;
    }
    for (name, bytes) in &prepared.assets.files {
        fs::write(asset_dir.join(name), bytes).map_err(|e| e.to_string())?;
        let _ = writeln!(
            public_out,
            r#"            ::perk::PublicFile {{ path: "/_perk/assets/{name}", content_type: {:?}, body: include_bytes!(concat!(env!("OUT_DIR"), "/perk_assets/{name}")), etag: {:?} }},"#,
            content_type(name),
            hash_bytes(bytes)
        );
    }
    for (url, file) in &public {
        let clash = if url.starts_with("/_perk/") {
            Some("`/_perk/` belongs to Perk".to_owned())
        } else if url == "/404.html" && not_found != "None" {
            Some("`src/routes/404.perk` is written as `404.html`".to_owned())
        } else {
            summaries.iter().find(|r| r.path == *url).map(|r| format!("the page `{}` has the same path", r.path))
        };
        if let Some(why) = clash {
            let _ = writeln!(errors, "error: public{url}: {why}\n");
            continue;
        }
        let bytes = fs::read(file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        public_bytes += bytes.len() as u64;
        let _ = writeln!(
            public_out,
            "            ::perk::PublicFile {{ path: {url:?}, content_type: {:?}, body: include_bytes!({:?}), etag: {:?} }},",
            content_type(url),
            file.display().to_string(),
            hash_bytes(&bytes)
        );
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    if cargo_directives && public_bytes > PUBLIC_WARN_BYTES {
        println!("cargo:warning=public/ holds {} MB, all built into the binary; serve large media from a CDN", public_bytes / (1024 * 1024));
    }

    let st = &cfg.state_type;
    let mut out = String::from("// @generated by perk-compiler. Do not edit.\n\n");
    out.push_str(&markdown_rs(&prepared.catalog, prepared.samples));
    out.push_str(&operations.rust(st));
    out.push_str(&modules);
    let _ = writeln!(out, "pub fn manifest() -> ::perk::Manifest<{st}> {{\n    ::perk::Manifest {{\n        endpoints: vec![{endpoints}],\n        routes: vec![\n{routes}        ],\n        assets: vec![");
    for (name, ct, body) in &assets {
        fs::write(asset_dir.join(name), body).map_err(|e| e.to_string())?;
        let _ = writeln!(out, "            ::perk::Asset {{ path: \"/_perk/assets/{name}\", content_type: {ct:?}, body: include_str!(concat!(env!(\"OUT_DIR\"), \"/perk_assets/{name}\")) }},");
    }
    let _ = writeln!(out, "        ],\n        public: vec![\n{public_out}        ],\n        screens: vec![\n{screens}        ],\n        native_data: vec![\n{native_only}        ],\n        not_found: {not_found},\n        error_page: {error_page_render},\n        native_not_found: {native_not_found},\n        static_output: {},\n    }}\n}}", cfg.static_output);
    declarations.push_str("}\n");
    declarations.push_str(&operations.types(false));
    fs::write(cfg.out_dir.join("operations.d.ts"), operations.types(true)).map_err(|e| e.to_string())?;
    fs::write(cfg.out_dir.join("perk.d.ts"), declarations).map_err(|e| e.to_string())?;
    fs::write(cfg.out_dir.join("perk_generated.rs"), out).map_err(|e| e.to_string())?;
    if testing {
        let json = serde_json::to_vec(&points).map_err(|e| e.to_string())?;
        fs::write(cfg.out_dir.join("perk-test.json"), json).map_err(|e| e.to_string())?;
    }
    if let Some(cache) = cache { cache.save()?; }
    Ok(summaries)
}

/// The generated catalog of Markdown pages. Apps that have none still get an
/// empty list, so the names exist in every build.
fn markdown_rs(pages: &[markdown::CatalogEntry], samples: usize) -> String {
    let mut out = String::from(
        "pub struct MarkdownHeading { pub level: u8, pub id: &'static str, pub text: &'static str }\n\
pub struct MarkdownSearch { pub heading: &'static str, pub anchor: &'static str, pub text: &'static str }\n\
pub struct MarkdownPage {\n\
    pub url: &'static str,\n\
    pub slug: &'static str,\n\
    pub title: &'static str,\n\
    pub description: &'static str,\n\
    pub section: &'static str,\n\
    pub order: i32,\n\
    pub level: &'static str,\n\
    pub duration: &'static str,\n\
    pub source: &'static str,\n\
    pub headings: &'static [MarkdownHeading],\n\
    pub search: &'static [MarkdownSearch],\n\
}\n",
    );
    out.push_str("pub static MARKDOWN: &[MarkdownPage] = &[\n");
    for p in pages {
        let headings: Vec<String> = p
            .headings
            .iter()
            .map(|h| format!("MarkdownHeading {{ level: {}, id: {:?}, text: {:?} }}", h.level, h.id, h.text))
            .collect();
        let search: Vec<String> = p
            .search
            .iter()
            .map(|s| format!("MarkdownSearch {{ heading: {:?}, anchor: {:?}, text: {:?} }}", s.heading, s.anchor, s.text))
            .collect();
        let _ = writeln!(
            out,
            "    MarkdownPage {{ url: {:?}, slug: {:?}, title: {:?}, description: {:?}, section: {:?}, order: {}, level: {:?}, duration: {:?}, source: {:?}, headings: &[{}], search: &[{}] }},",
            p.url,
            p.slug,
            p.title,
            p.description,
            p.section,
            p.order,
            p.level,
            p.duration,
            p.source,
            headings.join(", "),
            search.join(", ")
        );
    }
    let _ = writeln!(out, "];\npub const MARKDOWN_SAMPLES: usize = {samples};\n");
    out
}

/// Entry point for `build.rs`: compiles `src/routes` into `$OUT_DIR`, using
/// `crate::AppState` and `crate::sources`. Exits with diagnostics on error.
///
/// Same as `Build::new().run()`.
pub fn build_script() {
    Build::new().run();
}

/// Build options for `build.rs`. [`Build::run`] reads `[build]` from the
/// crate's `perk.toml`; options set here win over the file.
///
/// ```no_run
/// fn main() {
///     perk_compiler::Build::new().tailwind().run();
/// }
/// ```
#[derive(Clone, Default)]
pub struct Build {
    tailwind: Option<Tailwind>,
    render_markdown: Option<markdown::RenderFn>,
}

impl Build {
    pub fn new() -> Self {
        Self::default()
    }

    /// Turns on Tailwind CSS: every page links one minified, app-wide
    /// stylesheet holding the utilities its templates use. The same as
    /// `[build] tailwind = true` in `perk.toml`.
    ///
    /// The input is `[build] tailwind_input`, else `src/tailwind.css` if the crate has one, and otherwise
    /// `@import "tailwindcss"` scanning `src/routes`. The CLI is
    /// `$PERK_TAILWIND`, `node_modules/.bin/tailwindcss`, or `tailwindcss`
    /// on `PATH`, in that order.
    pub fn tailwind(self) -> Self {
        self.tailwind_with(Tailwind { minify: true, ..Tailwind::default() })
    }

    /// Turns on Tailwind CSS with explicit settings.
    pub fn tailwind_with(mut self, tw: Tailwind) -> Self {
        self.tailwind = Some(tw);
        self
    }

    /// Renders `.md` routes with `render` instead of the default Markdown
    /// converter. `render` receives the file body after front matter, and the
    /// path of the file relative to `src/routes`.
    pub fn render_markdown(mut self, render: markdown::RenderFn) -> Self {
        self.render_markdown = Some(render);
        self
    }

    /// Compiles `src/routes` into `$OUT_DIR`. Exits with diagnostics on error.
    pub fn run(self) {
        let crate_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("run from build.rs"));
        println!("cargo:rerun-if-changed=src/routes");
        println!("cargo:rerun-if-changed=src/lib");
        println!("cargo:rerun-if-changed=perk.toml");
        println!("cargo:rerun-if-changed=src/app.css");
        println!("cargo:rerun-if-changed=public");
        println!("cargo:rerun-if-env-changed=PERK_DEV");
        println!("cargo:rerun-if-env-changed=PERK_TEST");
        let file = match FileConfig::load(&crate_dir) {
            Ok(file) => file.build,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("run from build.rs"));
        // The app's `perk::config!()` reads this copy at run time.
        let text = std::fs::read_to_string(crate_dir.join(config::FILE_NAME)).unwrap_or_default();
        if let Err(e) = fs::write(out_dir.join(config::FILE_NAME), text) {
            eprintln!("error: writing {}: {e}", out_dir.join(config::FILE_NAME).display());
            std::process::exit(1);
        }
        let mut tailwind = self.tailwind;
        if tailwind.is_none() && file.tailwind {
            tailwind = Some(Tailwind { minify: true, ..Tailwind::default() });
        }
        if let Some(tw) = &mut tailwind
            && tw.input.is_none()
        {
            tw.input = file.tailwind_input.clone();
        }
        if let Some(tw) = &tailwind {
            println!("cargo:rerun-if-env-changed={TAILWIND_ENV}");
            println!("cargo:rerun-if-changed=src/tailwind.css");
            if let Some(p) = &tw.input {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
        let cfg = Config {
            routes_dir: crate_dir.join("src/routes"),
            out_dir,
            state_type: "crate::AppState".into(),
            sources_module: "crate::sources".into(),
            crate_dir,
            tailwind,
            // `perk dev` sets this for its builds.
            dev: std::env::var("PERK_DEV").is_ok_and(|v| v == "1"),
            css_scope: file.css_scope,
            static_output: file.output == config::Output::Static,
            render_markdown: self.render_markdown,
        };
        if let Err(e) = compile(&cfg) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod script_tests;

#[cfg(all(feature = "playground", target_arch = "wasm32"))]
mod playground;
