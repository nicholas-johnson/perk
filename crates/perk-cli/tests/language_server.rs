//! Drive the shipped binary over stdio, with a real CLI project on disk.
use lsp_server::Message;
use serde_json::{Value, json};
use std::{
    fs,
    io::BufReader,
    process::{Command, Stdio},
};
use url::Url;

#[test]
fn unsaved_buffers_use_compiler_ranges_and_navigate_to_rust() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("perk lsp {}", std::process::id()));
    let binary = env!("CARGO_BIN_EXE_perk");
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    assert!(
        Command::new(binary)
            .arg("new")
            .arg(&dir)
            .args(["--name", "sample", "--perk-path"])
            .arg(repo)
            .status()
            .unwrap()
            .success()
    );
    let path = dir.join("src/routes/index.perk");
    let uri = Url::from_file_path(&path).unwrap().to_string();
    let broken =
        "<script>import Card from '$lib/Card.perk';</script>\n😀<Card title='X' tittle='Y' />";
    fs::write(&path, broken).unwrap();
    let cli = Command::new(binary)
        .current_dir(&dir)
        .args(["check", "--json"])
        .output()
        .unwrap();
    assert!(!cli.status.success());
    let diagnostics: Value = serde_json::from_slice(&cli.stdout).unwrap();
    let issue = &diagnostics[0];
    assert_eq!(issue["start"], broken.find("tittle").unwrap());
    assert_eq!(
        issue["column"],
        broken
            .lines()
            .nth(1)
            .unwrap()
            .split("tittle")
            .next()
            .unwrap()
            .chars()
            .count()
            + 1
    );
    let mut server = Command::new(binary)
        .args(["lsp", "--stdio"])
        .current_dir(&dir)
        .env("PATH", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let mut send = |value: Value| {
        serde_json::from_value::<Message>(value)
            .unwrap()
            .write(&mut input)
            .unwrap()
    };
    let mut read = || serde_json::to_value(Message::read(&mut output).unwrap().unwrap()).unwrap();
    send(json!({"id":1,"method":"initialize","params":{"capabilities":{}}}));
    assert_eq!(
        read()["result"]["capabilities"]["positionEncoding"],
        "utf-16"
    );
    send(json!({"method":"initialized","params":{}}));
    send(
        json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"languageId":"perk","version":1,"text":broken}}}),
    );
    let report = read();
    let error = &report["params"]["diagnostics"][0];
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains(issue["message"].as_str().unwrap())
    );
    assert_eq!(
        error["range"]["start"],
        json!({"line":1,"character":issue["column"]})
    );
    let updated = "<script>import { greeting } from '$sources';</script>\n<DataSource source={greeting} load=\"client\" let:data><p>{data.appName}</p></DataSource>";
    send(
        json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":updated}]}}),
    );
    assert_eq!(read()["params"]["diagnostics"], json!([]));
    let pos =
        json!({"line":1,"character":updated.lines().nth(1).unwrap().find("appName").unwrap()});
    send(
        json!({"id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":uri},"position":pos}}),
    );
    let result = read();
    assert_eq!(result["result"].as_array().unwrap().len(), 1);
    assert_eq!(result["result"][0]["label"], "appName");
    assert_eq!(result["result"][0]["detail"], "string");
    send(
        json!({"id":3,"method":"textDocument/definition","params":{"textDocument":{"uri":uri},"position":pos}}),
    );
    let reply = read();
    assert!(
        reply["result"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("/src/sources.rs")
    );
    let rust = fs::read_to_string(dir.join("src/sources.rs")).unwrap();
    assert_eq!(
        reply["result"]["range"]["start"]["line"],
        rust.lines()
            .position(|line| line.contains("pub app_name:"))
            .unwrap()
    );
    send(json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":uri}}}));
    assert_eq!(read()["params"]["diagnostics"], json!([]));
    send(json!({"id":4,"method":"shutdown","params":null}));
    assert_eq!(read()["id"], 4);
    send(json!({"method":"exit","params":null}));
    drop(send);
    drop(input);
    assert!(server.wait().unwrap().success());
    assert_eq!(fs::read_to_string(path).unwrap(), broken);
    fs::remove_dir_all(dir).unwrap();
}
