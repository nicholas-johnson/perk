//! The built-in checks must work without Node and must preserve original
//! offsets, including when a UTF-16 editor sees a non-BMP character.
use lsp_server::Message;
use serde_json::{Value, json};
use std::{
    fs,
    io::BufReader,
    process::{Command, Stdio},
};
use url::Url;

#[test]
fn nullable_paths_and_typed_props_agree_in_cli_and_unsaved_editor() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("perk-check-template-{}", std::process::id()));
    let bin = env!("CARGO_BIN_EXE_perk");
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(
        Command::new(bin)
            .arg("new")
            .arg(&dir)
            .args(["--yes", "--name", "typed", "--perk-path"])
            .arg(repo)
            .status()
            .unwrap()
            .success()
    );
    let check = || {
        Command::new(bin)
            .current_dir(&dir)
            .args(["check", "--json"])
            .output()
            .unwrap()
    };
    let file = dir.join("src/routes/index.perk");
    let uri = Url::from_file_path(&file).unwrap().to_string();
    let src = r#"<script>import { profile } from "$sources"; import Label from "$lib/Label.perk";</script>
<DataSource source={profile} load="server" let:data>
  <p>🍐 {data.nickname.length}</p>
  <Label title={data.count} />
</DataSource>"#;
    fs::write(&file, src).unwrap();
    fs::write(
        dir.join("src/lib/Label.perk"),
        r#"<script lang="ts">interface Props { title: string }
let { title }: Props = $props();</script><p>{title}</p>"#,
    )
    .unwrap();
    let mut rust = fs::OpenOptions::new()
        .append(true)
        .open(dir.join("src/sources.rs"))
        .unwrap();
    use std::io::Write;
    writeln!(rust, "\npub struct Profile {{ pub nickname: Option<String>, pub count: u32 }}\npub async fn profile() -> Profile {{ todo!() }}").unwrap();
    let result = check();
    let issues: Vec<Value> = serde_json::from_slice(&result.stdout).unwrap();
    let issues: Vec<_> = issues
        .into_iter()
        .filter(|i| i["file"] == file.to_str().unwrap() && i["severity"] == "error")
        .collect();
    assert!(!result.status.success());
    assert_eq!(issues.len(), 2, "{issues:#?}");
    for (issue, name) in issues.iter().zip(["nickname", "title"]) {
        assert_eq!(issue["start"], src.find(name).unwrap(), "{issue}");
        assert_eq!(issue["end"], src.find(name).unwrap() + name.len());
    }
    let fixed = src
        .replace("nickname.length", "nickname?.length ?? 0")
        .replace("title={data.count}", "title={data.nickname ?? 'guest'}");
    fs::write(&file, &fixed).unwrap();
    let ok = check();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stdout)
    );

    let mut server = Command::new(bin)
        .current_dir(&dir)
        .env("PATH", "")
        .args(["lsp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut send = |v: Value| {
        serde_json::from_value::<Message>(v)
            .unwrap()
            .write(&mut input)
            .unwrap()
    };
    let mut read = || serde_json::to_value(Message::read(&mut output).unwrap().unwrap()).unwrap();
    send(json!({"id":1,"method":"initialize","params":{"capabilities":{}}}));
    let _ = read();
    send(json!({"method":"initialized","params":{}}));
    send(
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"perk","version":1,"text":src}}}),
    );
    let report = read();
    let errors = report["params"]["diagnostics"].as_array().unwrap();
    assert_eq!(errors.len(), 2, "{report}");
    for (error, issue) in errors.iter().zip(issues) {
        let prefix = &src[..issue["start"].as_u64().unwrap() as usize];
        assert_eq!(
            error["range"]["start"],
            json!({"line":prefix.matches('\n').count(),"character":prefix.rsplit('\n').next().unwrap().encode_utf16().count()})
        );
        assert_eq!(error["message"], issue["message"]);
    }
    send(
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":fixed}]}}),
    );
    assert_eq!(read()["params"]["diagnostics"], json!([]));
    send(json!({"id":2,"method":"shutdown","params":null}));
    let _ = read();
    send(json!({"method":"exit","params":null}));
    drop(input);
    assert!(server.wait().unwrap().success());
    fs::remove_dir_all(dir).unwrap();
}
