//! One explicit wire contract generates Rust argument/result structs and the
//! browser client. No resolver or application state is reflected into a response.
use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Operations {
    query: BTreeMap<String, Operation>,
    command: BTreeMap<String, Operation>,
}

type Fields = BTreeMap<String, Scalar>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    #[serde(default)]
    input: Fields,
    output: Fields,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scalar {
    String,
    Bool,
    I32,
    U32,
}

impl Scalar {
    fn types(&self) -> (&'static str, &'static str) {
        match self {
            Self::String => ("String", "string"),
            Self::Bool => ("bool", "boolean"),
            Self::I32 => ("i32", "number"),
            Self::U32 => ("u32", "number"),
        }
    }
}

fn ts(fields: &Fields) -> String {
    let mut s = String::from("{ ");
    for (name, value) in fields {
        let _ = write!(s, "{name}: {}; ", value.types().1);
    }
    s + "}"
}

fn valid_name(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        && !matches!(s, "self" | "crate" | "super" | "then" | "constructor")
}

impl Operations {
    pub fn load(root: &Path, cargo: bool) -> Result<Self, String> {
        let path = root.join("src/operations.toml");
        if cargo {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        match fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
            Ok(src) => Self::parse(&src).map_err(|e| format!("src/operations.toml: {e}")),
        }
    }

    fn parse(src: &str) -> Result<Self, String> {
        let ops: Self = toml::from_str(src).map_err(|e| e.to_string())?;
        for (name, op) in ops.all() {
            for field in std::iter::once(name)
                .chain(op.input.keys())
                .chain(op.output.keys())
            {
                if !valid_name(field) {
                    return Err(format!("invalid operation or field name `{field}`"));
                }
            }
            if ops.query.contains_key(name) && ops.command.contains_key(name) {
                return Err(format!("`{name}` cannot be both a query and a command"));
            }
            if op.output.is_empty() {
                return Err(format!("declare output fields for `{name}`"));
            }
            crate::javascript::validate(&format!("function {name}() {{}}"), 0, false)
                .map_err(|_| format!("invalid client function name `{name}`"))?;
        }
        Ok(ops)
    }

    fn all(&self) -> impl Iterator<Item = (&String, &Operation)> {
        self.query.iter().chain(&self.command)
    }

    pub fn types(&self, ambient: bool) -> String {
        if self.all().next().is_none() {
            return String::new();
        }
        let mut s = if ambient {
            "declare module \"$operations\" {\n"
        } else {
            "export interface Operations {\n"
        }
        .to_owned();
        for (name, op) in self.all() {
            let args = if op.input.is_empty() {
                String::new()
            } else {
                format!("input: {}", ts(&op.input))
            };
            let prefix = if ambient { "export function " } else { "" };
            let _ = writeln!(s, "  {prefix}{name}({args}): Promise<{}>;", ts(&op.output));
        }
        s + "}\n"
    }

    pub fn rust(&self, state: &str) -> String {
        if self.all().next().is_none() {
            return String::new();
        }
        let mut s =
            String::from("pub mod operations {\nuse ::perk::__private::serde_json as __json;\n");
        for (name, op) in self.all() {
            let _ = writeln!(s, "pub mod r#{name} {{");
            for (kind, fields, derive) in [
                ("Input", &op.input, "Deserialize"),
                ("Output", &op.output, "Serialize"),
            ] {
                let _ = writeln!(
                    s,
                    r#"#[derive(::perk::__private::serde::{derive})]
#[serde(crate = "::perk::__private::serde", deny_unknown_fields)]
pub struct {kind} {{"#
                );
                for (field, ty) in fields {
                    let _ = writeln!(s, "pub r#{field}: {},", ty.types().0);
                }
                s.push_str("}\n");
            }
            let _ = writeln!(
                s,
                r#"pub(super) async fn invoke(ctx: ::perk::RequestContext<{state}>, input: super::__json::Value)
-> Result<super::__json::Value, ::perk::Error> {{
    if !input.is_object() {{ return Err(::perk::Error::BadRequest("Expected an object.".into())); }}
    let args: Input = super::__json::from_value(input).map_err(|_| ::perk::Error::BadRequest("Invalid {name} arguments.".into()))?;
    let result: Output = crate::operations::r#{name}(ctx, args).await?;
    Ok(super::__json::to_value(result)?)
}}
}}"#
            );
        }
        let _ = writeln!(
            s,
            "pub fn register(app: ::perk::App<{state}>) -> ::perk::App<{state}> {{\napp"
        );
        for name in self.command.keys() {
            let _ = writeln!(s, ".command(\"/_perk/command/{name}\", r#{name}::invoke)");
        }
        if !self.query.is_empty() {
            s.push_str(
                r#".command("/_perk/query", |ctx, body| async move {
    let bad = || ::perk::Error::BadRequest("Expected 1 to 32 queries.".into());
    let rows = body.as_array().filter(|a| (1..=32).contains(&a.len())).ok_or_else(bad)?;
    let mut replies = Vec::with_capacity(rows.len());
    for row in rows {
        let [name, input] = row.as_array().ok_or_else(bad)?.as_slice() else { return Err(bad()) };
        let result = match name.as_str().ok_or_else(bad)? {
"#,
            );
            for name in self.query.keys() {
                let _ = writeln!(
                    s,
                    "{name:?} => r#{name}::invoke(ctx.clone(), input.clone()).await,"
                );
            }
            s.push_str(
                r#"            _ => Err(::perk::Error::BadRequest("Unknown query.".into())),
        };
        replies.push(match result {
            Ok(value) => __json::json!({"value":value}),
            Err(error) => __json::json!({"error":error.public_message(), "status":error.status()}),
        });
    }
    Ok(__json::Value::Array(replies))
})"#,
            );
        }
        s + "\n}\n}\n"
    }

    // Replace only real, named imports in the generated page module. One
    // closure per page owns the batch queue and contains only requested calls.
    pub fn link(&self, mut js: String, static_output: bool, dev: bool) -> Result<String, String> {
        if !js.contains("$operations") {
            return Ok(js);
        }
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, &js, oxc_span::SourceType::mjs()).parse();
        let mut names = Vec::new();
        let mut calls = Vec::new();
        let mut ranges = Vec::new();
        let mut queries = false;
        for statement in &parsed.program.body {
            let Statement::ImportDeclaration(import) = statement else {
                continue;
            };
            if import.source.value != "$operations" {
                continue;
            }
            if static_output {
                return Err("remote operations require a running Rust server".into());
            }
            let named = "import operations by name from `$operations`";
            let specs = import
                .specifiers
                .as_ref()
                .filter(|s| !s.is_empty())
                .ok_or(named)?;
            for specifier in specs {
                let ImportDeclarationSpecifier::ImportSpecifier(item) = specifier else {
                    return Err(named.into());
                };
                let name = item.imported.name();
                let name = name.as_str();
                let op = self
                    .query
                    .get(name)
                    .or_else(|| self.command.get(name))
                    .ok_or_else(|| format!("unknown operation `{name}` in src/operations.toml"))?;
                let (argument, input) = if op.input.is_empty() {
                    ("", "{}")
                } else {
                    ("input", "input")
                };
                let call = if self.query.contains_key(name) {
                    queries = true;
                    format!("query({name:?},{input})")
                } else {
                    format!("post(\"/_perk/command/{name}\",{input})")
                };
                calls.push(format!("({argument})=>{call}"));
                names.push(item.local.name.to_string());
            }
            ranges.push(import.span.start as usize..import.span.end as usize);
        }
        let Some(first) = ranges.first() else {
            return Ok(js);
        };
        let at = first.start;
        let batch = if queries {
            include_str!("queries.js")
        } else {
            ""
        };
        let client = format!(
            "(()=>{{{}\n{batch}\nreturn [{}]}})();",
            include_str!("post.js"),
            calls.join(",")
        );
        let helper = format!(
            "const [{}]={}\n",
            names.join(","),
            crate::browser_source(&client, dev)
        );
        for range in ranges.into_iter().rev() {
            js.replace_range(range, "");
        }
        js.insert_str(at, &helper);
        Ok(js)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCHEMA: &str = r#"
        [query.profile]
        output = { name = "string" }
        [command.edit]
        input = { days = "u32" }
        output = { saved = "bool" }
    "#;

    #[test]
    fn operation_imports_are_explicit_and_page_local() {
        let ops = Operations::parse(SCHEMA).unwrap();
        let untouched = "const text = 'import { edit } from \"$operations\"';";
        assert_eq!(ops.link(untouched.into(), false, false).unwrap(), untouched);
        let src = "import { edit as save } from '$operations'; save({days: 1});";
        let js = ops.link(src.into(), false, false).unwrap();
        assert!(js.contains("/_perk/command/edit") && !js.contains("/_perk/query"));
        assert!(!js.contains("profile"));
        crate::javascript::validate(&js, 0, false).unwrap();
        assert!(ops.link(src.into(), true, false).is_err());
        assert!(
            ops.link(src.replace("edit", "absent"), false, false)
                .is_err()
        );
        let types = ops.types(true);
        assert!(types.contains("edit(input: { days: number; }): Promise<{ saved: boolean; }>"));
        assert!(types.contains("profile(): Promise<{ name: string; }>"));
    }

    #[test]
    fn queries_split_at_the_limit_and_fail_independently() {
        use std::process::Command;
        if Command::new("node").arg("--version").output().is_err() {
            assert!(std::env::var_os("CI").is_none());
            return;
        }
        let source = r#"
            import { profile as read } from "$operations";
            import assert from "node:assert/strict";
            globalThis.location = new URL("https://example.test");
            const batches = [];
            globalThis.fetch = async (url, options) => {
                assert.equal(url.pathname, "/_perk/query");
                const items = JSON.parse(options.body);
                batches.push(items.length);
                return {ok: true, json: async () => items.map((_, i) => i === 1
                    ? {error: "Denied", status: 403} : {value: {name: "Ada"}})};
            };
            const replies = await Promise.allSettled(Array.from({length: 33}, () => read()));
            assert.deepEqual(batches, [32, 1]);
            assert.equal(replies[1].reason.status, 403);
            assert.equal(replies[0].value.name, "Ada");
            assert.equal(replies[32].value.name, "Ada");
        "#;
        let js = Operations::parse(SCHEMA)
            .unwrap()
            .link(source.into(), false, false)
            .unwrap();
        assert!(!js.contains("/_perk/command/"));
        let output = Command::new("node")
            .args(["--input-type=module", "-e", &js])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn reject_ambiguous_or_invalid_operations() {
        for invalid in [
            SCHEMA.replace("u32", "unknown"),
            SCHEMA.replace("command.edit", "command.profile"),
            SCHEMA.replace("command.edit", "command.bad-name"),
            SCHEMA.replace("days", "self"),
            SCHEMA.replace("query.profile", "query.await"),
        ] {
            assert!(Operations::parse(&invalid).is_err(), "{invalid}");
        }
    }
}
