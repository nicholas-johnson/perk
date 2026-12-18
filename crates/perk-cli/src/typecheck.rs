//! Only invoked on explicit --typescript opt-in. TypeScript checks virtual
//! documents on the development machine, separate from Rust code generation.
use perk_compiler::tooling::{Buffers, Diagnostic, virtual_ts};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn check_buffers(root: &Path, buffers: &Buffers) -> Result<Vec<Diagnostic>, String> {
    let project = virtual_ts::project(root, buffers).map_err(|e| e.to_string())?;
    if !project.has_typescript() {
        return Ok(vec![]);
    }
    let input = serde_json::to_vec(&project).map_err(|e| e.to_string())?;
    let mut child = Command::new("node")
        .args(["-e", include_str!("typecheck.cjs")])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("--typescript requires Node.js on PATH: {e}"))?;
    let sent = child.stdin.take().unwrap().write_all(&input);
    let result = child.wait_with_output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }
    sent.map_err(|e| e.to_string())?;
    let reports: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout)
        .map_err(|e| format!("invalid TypeScript response: {e}"))?;
    reports
        .into_iter()
        .map(|r| {
            let number = |key: &str| {
                r[key]
                    .as_u64()
                    .map(|n| n as usize)
                    .ok_or("invalid TypeScript diagnostic offset")
            };
            Ok(Diagnostic {
                file: PathBuf::from(r["file"].as_str().ok_or("missing TypeScript document")?),
                start: number("start")?,
                end: number("end")?,
                line: number("line")?,
                column: number("column")?,
                severity: "error",
                message: r["message"]
                    .as_str()
                    .ok_or("missing TypeScript message")?
                    .into(),
                help: None,
            })
        })
        .collect()
}

pub fn check(root: &Path) -> Result<Vec<Diagnostic>, String> {
    check_buffers(root, &Buffers::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_typescript_checks_unsaved_sources_without_running_them() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("perk-ts-{}", std::process::id()));
        let routes = root.join("src/routes");
        let lib = root.join("src/lib");
        std::fs::create_dir_all(&routes).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        // Optional developer dependency. Exercise in CI with NODE_PATH set.
        if !Command::new("node")
            .args(["-e", "require.resolve('typescript')"])
            .current_dir(&root)
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let path = routes.join("index.perk");
        let card = lib.join("Card.perk");
        let src = r#"<script lang="ts">
import Card from "$lib/Card.perk";
import {feed} from "$sources";
let label: string = $state(1);
throw new Error("never run");
</script>
<DataSource source={feed} load="server" let:data>
{#each data.rows as row}
😀<Card count={row.title} />
{row.title.missing}
{/each}
</DataSource>"#;
        let mut buffers=Buffers::from([
            (path.clone(),src.into()),
            (card.clone(),r#"<script lang="ts">interface Props {count:number} let {count}: Props = $props();</script>{count}"#.into()),
            (root.join("src/sources.rs"),"struct Feed{rows:Vec<Row>} struct Row{title:String} pub async fn feed(_: &Ctx)->Result<Feed,Error>{todo!()}".into()),
        ]);
        let caller = routes.join("caller.perk");
        let js = r#"<script>import Card from "$lib/Card.perk";</script><Card count="text" />"#;
        buffers.insert(caller.clone(), js.into());
        let issues = check_buffers(&root, &buffers).unwrap();
        assert!(
            issues
                .iter()
                .any(|i| i.file == caller && &js[i.start..i.end] == "count"),
            "{issues:?}"
        );
        let locations: Vec<_> = issues
            .iter()
            .filter(|issue| issue.file == path)
            .map(|issue| &src[issue.start..issue.end])
            .collect();
        assert_eq!(locations, ["label", "count", "missing"], "{issues:?}");
        buffers.insert(
            path,
            src.replace("$state(1)", "$state(\"ok\")")
                .replace(".missing", ".length"),
        );
        buffers.insert(
            card,
            r#"<script lang="ts">let {count}: {count:string} = $props();</script>{count}"#.into(),
        );
        assert_eq!(check_buffers(&root, &buffers).unwrap(), []);
        std::fs::remove_dir_all(root).unwrap();
    }
}
