//! Build local browser entries once across all pages, before linking their JS.
use crate::asset_cache::{Cache, Inputs};
use oxc_ast::ast::{Argument, CallExpression, Expression, ImportDeclaration, ImportExpression};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{SourceType, Span};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Source {
    digest: String,
    deps: Vec<PathBuf>,
    complete: bool,
}

type Rewrite = (Span, String, bool);

#[derive(Default)]
struct References {
    // The flag distinguishes public useModule URLs from crate-relative ESM paths.
    entries: Vec<(Span, String, bool)>,
    imports: Vec<String>,
    opaque: bool,
}

impl<'a> Visit<'a> for References {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if matches!(&call.callee, Expression::Identifier(id) if id.name == "useModule")
            && let Some(Argument::StringLiteral(src)) = call.arguments.first()
        {
            self.entries.push((src.span, src.value.to_string(), true));
        }
        if matches!(&call.callee, Expression::Identifier(id) if id.name == "require") {
            self.opaque = true;
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_import_declaration(&mut self, import: &ImportDeclaration<'a>) {
        self.entries
            .push((import.source.span, import.source.value.to_string(), false));
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        if let Expression::StringLiteral(src) = &import.source {
            self.entries.push((src.span, src.value.to_string(), false));
            self.imports.push(src.value.to_string());
        } else {
            self.opaque = true;
        }
        walk::walk_import_expression(self, import);
    }
}

fn references(js: &str, kind: SourceType) -> References {
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, js, kind).parse();
    let mut refs = References::default();
    refs.opaque = !parsed.errors.is_empty();
    refs.visit_program(&parsed.program);
    refs.imports.extend(
        parsed
            .module_record
            .requested_modules
            .keys()
            .map(ToString::to_string),
    );
    refs
}

#[derive(Default)]
pub(crate) struct Modules {
    pub sources: BTreeSet<PathBuf>,
    graph: BTreeMap<PathBuf, Source>,
    entries: BTreeSet<String>,
    pub outputs: BTreeMap<String, String>,
    pub bundles: BTreeMap<String, String>,
}

impl Modules {
    // Follow local imports only. Package resolution belongs to the bundler.
    fn discover(&mut self, root: &Path, entry: &Path) -> Result<(), String> {
        let mut pending = vec![entry.to_owned()];
        while let Some(path) = pending.pop() {
            let path = path
                .canonicalize()
                .map_err(|e| format!("reading {}: {e}", path.display()))?;
            let rel = path
                .strip_prefix(root)
                .map_err(|_| format!("module outside project: {}", path.display()))?;
            if !self.sources.insert(rel.to_owned()) {
                continue;
            }
            let bytes =
                std::fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
            let mut digest = Inputs::default();
            digest.add(&bytes);
            let mut source = Source {
                digest: digest.finish(),
                deps: vec![],
                complete: true,
            };
            if let Ok(kind) = SourceType::from_path(&path) {
                let js = std::str::from_utf8(&bytes)
                    .map_err(|e| format!("reading {}: {e}", path.display()))?;
                // Package imports and CommonJS can have dependencies outside our graph.
                let refs = references(js, kind);
                source.complete = !refs.opaque;
                for name in refs.imports {
                    if !name.starts_with("./") && !name.starts_with("../") {
                        source.complete = false;
                        continue;
                    }
                    let dep = path
                        .parent()
                        .unwrap()
                        .join(name.split(['?', '#']).next().unwrap());
                    let resolved = if dep.is_file() {
                        Some(dep)
                    } else {
                        let extensions = ["tsx", "ts", "jsx", "js", "mjs"];
                        extensions
                            .iter()
                            .map(|ext| dep.with_extension(ext))
                            .chain(
                                extensions
                                    .iter()
                                    .map(|ext| dep.join("index").with_extension(ext)),
                            )
                            .find(|file| file.is_file())
                    };
                    if let Some(file) = resolved {
                        let file = file.canonicalize().map_err(|e| e.to_string())?;
                        pending.push(file.clone());
                        source.deps.push(file);
                    } else {
                        source.complete = false;
                    }
                }
            } else {
                source.complete = false;
            }
            self.graph.insert(path, source);
        }
        Ok(())
    }

    fn fingerprint(&self, entry: &Path, mut inputs: Inputs) -> Option<String> {
        let entry = entry.canonicalize().ok()?;
        let mut pending = vec![&entry];
        let mut seen = BTreeSet::new();
        while let Some(path) = pending.pop() {
            if !seen.insert(path) {
                continue;
            }
            let source = self.graph.get(path)?;
            if !source.complete {
                return None;
            }
            inputs.add(path.as_os_str().as_encoded_bytes());
            inputs.add(&source.digest);
            pending.extend(&source.deps);
        }
        Some(inputs.finish())
    }

    pub fn collect(&mut self, js: &str, root: &Path, bundle: bool) -> Result<Vec<Rewrite>, String> {
        let mut changes = vec![];
        let lifecycle = js.contains("__MODULES__");
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let mut calls = references(js, SourceType::mjs()).entries;
        calls.sort_unstable_by_key(|(span, _, _)| span.start);
        for (span, src, public) in calls.into_iter().rev() {
            // Dynamic, remote and query-bearing URLs retain runtime resolution.
            if src.contains([':', '?', '#', '\\']) || src.starts_with("//") {
                continue;
            }
            if public && !lifecycle {
                continue;
            }
            if !public && !src.starts_with("./") {
                continue;
            }
            let name = src.strip_prefix('/').unwrap_or(&src);
            if name.is_empty() || name.split('/').any(|part| part == "..") {
                continue;
            }
            let mut entry = if public {
                PathBuf::from("public")
            } else {
                PathBuf::new()
            };
            entry.extend(
                Path::new(name)
                    .components()
                    .filter(|p| matches!(p, std::path::Component::Normal(_))),
            );
            if !public
                && !matches!(
                    entry.extension().and_then(|s| s.to_str()),
                    Some("js" | "ts" | "tsx" | "jsx" | "mjs")
                )
            {
                continue;
            }
            let path = root.join(&entry);
            if !path.is_file() && !bundle {
                continue;
            }
            let key = entry.to_string_lossy().replace('\\', "/");
            if self.entries.insert(key.clone()) {
                self.discover(&root, &path)?;
            }
            if bundle {
                changes.push((span, key, public));
            }
        }
        Ok(changes)
    }

    pub fn build(
        &mut self,
        cfg: &crate::Config,
        args: &[String],
        cache: &mut Cache,
    ) -> Result<(), String> {
        let root = &cfg.crate_dir;
        let mut inputs = cache.common.clone();
        let known = inputs.tool(root, Path::new(&args[0]));
        for arg in args {
            inputs.add(arg);
        }
        let mut misses = Vec::new();
        let mut bodies = BTreeMap::new();
        for entry in &self.entries {
            let key = if known {
                self.fingerprint(&root.join(entry), inputs.clone())
            } else {
                None
            };
            if let Some(body) = key.as_ref().and_then(|k| cache.get(entry, k)) {
                bodies.insert(entry.clone(), body);
            } else {
                misses.push((entry, key));
            }
        }
        let files: Vec<_> = misses.iter().map(|(entry, _)| entry.as_str()).collect();
        let built = bundle_all(cfg, args, &files)?;
        for ((entry, key), body) in misses.into_iter().zip(built) {
            if let Some(key) = key {
                cache.put(entry, key, &body);
            }
            bodies.insert(entry.clone(), body);
        }
        for (entry, body) in bodies {
            let file = format!("module.{}.js", crate::hash(&body));
            self.outputs.insert(entry, format!("assets/{file}"));
            self.bundles.insert(file, body);
        }
        Ok(())
    }

    pub fn link(&self, js: &mut String, changes: Vec<Rewrite>) {
        for (span, key, public) in changes {
            // useModule resolves from the deployment root. ESM imports
            // resolve relative to the generated page in _perk/assets/.
            let url = if public {
                format!("\"./_perk/{}\"", self.outputs[&key])
            } else {
                format!("\"./{}\"", &self.outputs[&key]["assets/".len()..])
            };
            js.replace_range(span.start as usize..span.end as usize, &url);
        }
    }
}

// Limit multi-entry mode to esbuild invocations whose outputs we can predict.
// Custom commands retain the one-entry/stdout contract.
fn bundle_all(
    cfg: &crate::Config,
    args: &[String],
    entries: &[&str],
) -> Result<Vec<String>, String> {
    let root = &cfg.crate_dir;
    let program = Path::new(&args[0]);
    let batch = entries.len() > 1
        && program.file_stem().is_some_and(|s| s == "esbuild")
        && args.iter().filter(|s| s.as_str() == "{entry}").count() == 1
        && args[1..].iter().all(|s| {
            matches!(
                s.as_str(),
                "{entry}"
                    | "--bundle"
                    | "--format=esm"
                    | "--minify"
                    | "--platform=browser"
                    | "--keep-names"
            ) || s.starts_with("--target=")
        });
    if !batch {
        return entries
            .iter()
            .map(|entry| bundle(root, args, entry, cfg.dev))
            .collect();
    }
    let dir = cfg.out_dir.join(format!("esbuild-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let run = || {
        let mut cmd = Command::new(if program.components().count() > 1 {
            root.join(program)
        } else {
            program.to_owned()
        });
        cmd.current_dir(root)
            .env("PERK_DEV", if cfg.dev { "1" } else { "0" })
            .args(args[1..].iter().filter(|s| s.as_str() != "{entry}"))
            .arg(format!(
                "--outdir={}",
                dir.canonicalize().map_err(|e| e.to_string())?.display()
            ));
        for (i, entry) in entries.iter().enumerate() {
            cmd.arg(format!("m{i}=./{entry}"));
        }
        let result = cmd
            .output()
            .map_err(|e| format!("running {}: {e}", args[0]))?;
        if !result.status.success() {
            return Err(format!(
                "esbuild failed ({}): {}",
                result.status,
                String::from_utf8_lossy(&result.stderr)
            ));
        }
        if std::fs::read_dir(&dir).map_err(|e| e.to_string())?.count() != entries.len() {
            return Err("esbuild must emit one self-contained JS file per entry".into());
        }
        entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let body = std::fs::read_to_string(dir.join(format!("m{i}.js")))
                    .map_err(|e| format!("reading bundle for {entry}: {e}"))?;
                if body.trim().is_empty() {
                    return Err(format!("empty bundle for {entry}"));
                }
                Ok(body)
            })
            .collect()
    };
    let result = run();
    let _ = std::fs::remove_dir_all(dir);
    result
}

fn bundle(root: &Path, args: &[String], key: &str, dev: bool) -> Result<String, String> {
    let program = Path::new(&args[0]);
    let program = if program.components().count() > 1 {
        root.join(program)
    } else {
        program.to_owned()
    };
    let result = Command::new(program)
        .args(
            args[1..]
                .iter()
                .map(|s| if s == "{entry}" { key } else { s }),
        )
        .current_dir(root)
        .env("PERK_DEV", if dev { "1" } else { "0" })
        .output()
        .map_err(|e| format!("running {} for {key}: {e}", args[0]))?;
    if !result.status.success() {
        return Err(format!(
            "{} failed for {key} ({}): {}",
            args[0],
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    let body =
        String::from_utf8(result.stdout).map_err(|_| format!("non-UTF-8 bundle for {key}"))?;
    if body.trim().is_empty() {
        return Err(format!("empty bundle for {key}"));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_literal_module_references() {
        let js = r#"
          // useModule("./ignored.js");
          const text = 'import("./ignored.js")';
          import { start } from "./src/start.ts";
          useModule('./one.js', { when: ".one" });
          useModule(name);
          import("./two.js");
        "#;
        let refs = references(js, SourceType::mjs());
        let calls: Vec<_> = refs
            .entries
            .iter()
            .map(|(_, src, public)| (src.as_str(), *public))
            .collect();
        assert_eq!(
            calls,
            [
                ("./src/start.ts", false),
                ("./one.js", true),
                ("./two.js", false)
            ]
        );
    }

    #[test]
    fn opaque_dependencies_disable_reuse() {
        for js in ["require ('./a.js')", "import(`./pages/${page}.js`)"] {
            assert!(references(js, SourceType::mjs()).opaque);
        }
        assert!(!references("import('./a.js')", SourceType::mjs()).opaque);
    }

    #[cfg(unix)]
    #[test]
    fn failed_or_empty_commands_report_the_entry() {
        for command in ["false", "true"] {
            let message = bundle(
                Path::new("."),
                &[command.into(), "{entry}".into()],
                "public/widget.js",
                false,
            )
            .unwrap_err();
            assert!(message.contains("public/widget.js"), "{message}");
        }
    }

    #[test]
    fn follows_cycles_reexports_and_lazy_imports_once() {
        let root = std::env::temp_dir().join(format!("perk-graph-{}", std::process::id()));
        std::fs::create_dir_all(root.join("public")).unwrap();
        let root = root.canonicalize().unwrap();
        for (path, source) in [
            ("public/a.js", "export * from '../b'; import('../lazy.js')"),
            ("b.ts", "import './public/a.js';"),
            ("lazy.js", "import('./b.ts');"),
            ("unused.js", "const hidden = 1;"),
        ] {
            std::fs::write(root.join(path), source).unwrap();
        }
        let mut modules = Modules::default();
        modules.discover(&root, &root.join("public/a.js")).unwrap();
        assert_eq!(
            modules.sources,
            ["public/a.js", "b.ts", "lazy.js"].map(PathBuf::from).into()
        );
        let first = modules
            .fingerprint(&root.join("public/a.js"), Inputs::default())
            .unwrap();
        std::fs::write(root.join("b.ts"), "export const n = 1").unwrap();
        let mut modified = Modules::default();
        modified.discover(&root, &root.join("public/a.js")).unwrap();
        let second = modified
            .fingerprint(&root.join("public/a.js"), Inputs::default())
            .unwrap();
        assert_ne!(first, second);
        std::fs::write(root.join("b.ts"), "import 'unknown-package';").unwrap();
        let mut external = Modules::default();
        external.discover(&root, &root.join("public/a.js")).unwrap();
        assert!(
            external
                .fingerprint(&root.join("public/a.js"), Inputs::default())
                .is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
