//! Language Server Protocol transport. Never invoke Cargo or project scripts.
use crate::CliError;
use lsp_server::{Connection, Message, Notification, Response};
use perk_compiler::tooling::{self, Buffers};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use url::Url;

pub const USAGE: &str =
    "usage: perk lsp [--stdio]\n\nStart the Perk language server over standard input and output.\n";

fn root(file: &Path) -> PathBuf {
    file.ancestors()
        .find(|p| {
            p.file_name().is_some_and(|n| n == "src")
                && (file.starts_with(p.join("routes")) || file.starts_with(p.join("lib")))
        })
        .and_then(Path::parent)
        .or_else(|| file.parent())
        .unwrap_or(file)
        .to_owned()
}
fn position(text: &str, at: usize) -> Value {
    let prefix = &text[..text.floor_char_boundary(at.min(text.len()))];
    json!({"line":prefix.matches('\n').count(),"character":prefix.rsplit('\n').next().unwrap().encode_utf16().count()})
}
fn offset(text: &str, pos: &Value) -> Option<usize> {
    let line = pos["line"].as_u64()? as usize;
    let col = pos["character"].as_u64()? as usize;
    let start = if line == 0 {
        0
    } else {
        text.match_indices('\n').nth(line - 1)?.0 + 1
    };
    let mut units = 0;
    let mut at = start;
    for c in text[start..].chars() {
        if units == col || c == '\n' || c == '\r' {
            break;
        }
        units += c.len_utf16();
        at += c.len_utf8();
    }
    (units == col).then_some(at)
}
fn range(text: &str, start: usize, end: usize) -> Value {
    json!({"start":position(text,start),"end":position(text,end)})
}
fn path(params: &Value) -> Option<PathBuf> {
    Url::parse(params["textDocument"]["uri"].as_str()?)
        .ok()?
        .to_file_path()
        .ok()
}

#[derive(Default)]
struct Server {
    buffers: Buffers,
    documents: BTreeMap<PathBuf, (String, i64)>,
}
impl Server {
    fn notify(&mut self, connection: &Connection, method: &str, p: &Value) -> Result<(), String> {
        let Some(file) = path(p) else { return Ok(()) };
        let doc = &p["textDocument"];
        let version = doc["version"].as_i64().unwrap_or_default();
        match method {
            "textDocument/didOpen" | "textDocument/didChange" => {
                let text = if method.ends_with("didOpen") {
                    doc["text"].as_str()
                } else {
                    if self
                        .documents
                        .get(&file)
                        .is_none_or(|(_, old)| version <= *old)
                    {
                        return Ok(());
                    }
                    p["contentChanges"]
                        .as_array()
                        .and_then(|changes| changes.last())
                        .and_then(|c| c["text"].as_str())
                };
                let Some(text) = text else { return Ok(()) };
                self.documents
                    .insert(file.clone(), (doc["uri"].as_str().unwrap().into(), version));
                self.buffers.insert(file.clone(), text.to_owned());
            }
            "textDocument/didClose" => {
                self.documents.remove(&file);
                self.buffers.remove(&file);
                publish(connection, json!({"uri":doc["uri"],"diagnostics":[]}))?;
            }
            "textDocument/didSave" => {}
            _ => return Ok(()),
        }
        // Revalidate importing pages on component edits, including closing an
        // unsaved component. Each open view owns its diagnostic lifetime.
        let project = root(&file);
        for (open, (uri, version)) in &self.documents {
            if root(open) != project {
                continue;
            }
            let src = &self.buffers[open];
            let mut diagnostics = vec![];
            for issue in tooling::diagnostics(&project, open, &self.buffers) {
                if issue.file != *open {
                    continue;
                }
                let message = if let Some(help) = issue.help {
                    format!("{}\n{help}", issue.message)
                } else {
                    issue.message
                };
                diagnostics.push(
                    json!({"source":"perk","severity":if issue.severity=="warning"{2}else{1},
                    "range":range(src,issue.start,issue.end),"message":message}),
                );
            }
            publish(
                connection,
                json!({"uri":uri,"version":version,"diagnostics":diagnostics}),
            )?;
        }
        Ok(())
    }
    fn request(&self, method: &str, p: &Value) -> Option<Value> {
        let file = path(p)?;
        let src = self.buffers.get(&file)?;
        let at = offset(src, &p["position"])?;
        let project = root(&file);
        if method == "textDocument/completion" {
            let entries = tooling::complete(&project, &file, &self.buffers, at);
            return Some(Value::Array(
                entries
                    .into_iter()
                    .map(|item| json!({"label":item.label,"detail":item.detail}))
                    .collect(),
            ));
        }
        let loc = tooling::definition(&project, &file, &self.buffers, at)?;
        let uri = Url::from_file_path(&loc.file).ok()?;
        let text = self
            .buffers
            .get(&loc.file)
            .cloned()
            .or_else(|| std::fs::read_to_string(&loc.file).ok())?;
        Some(json!({"uri":uri.as_str(),"range":range(&text,loc.start,loc.end)}))
    }
}
fn publish(connection: &Connection, params: Value) -> Result<(), String> {
    connection
        .sender
        .send(Notification::new("textDocument/publishDiagnostics".into(), params).into())
        .map_err(|e| e.to_string())
}
fn serve(connection: Connection) -> Result<(), String> {
    connection.initialize(json!({"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":1,"save":true},"completionProvider":{"triggerCharacters":[".","<",":"]},"definitionProvider":true})).map_err(|e|e.to_string())?;
    let mut server = Server::default();
    for msg in &connection.receiver {
        match msg {
            Message::Notification(n) if n.method == "exit" => break,
            Message::Notification(n) => server.notify(&connection, &n.method, &n.params)?,
            Message::Request(r) => {
                if connection.handle_shutdown(&r).map_err(|e| e.to_string())? {
                    break;
                }
                let response = match r.method.as_str() {
                    "textDocument/completion" | "textDocument/definition" => {
                        Response::new_ok(r.id, server.request(&r.method, &r.params))
                    }
                    _ => Response::new_err(r.id, -32601, "Unknown request".into()),
                };
                connection
                    .sender
                    .send(response.into())
                    .map_err(|e| e.to_string())?;
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}
pub fn main(args: Vec<String>) -> Result<(), CliError> {
    for arg in args {
        match arg.as_str() {
            "--stdio" => {}
            "-h" | "--help" => return Err(CliError::Help),
            _ => return Err(CliError::Usage(format!("unknown option `{arg}`"))),
        }
    }
    let (connection, threads) = Connection::stdio();
    serve(connection)?;
    threads.join().map_err(|e| CliError::Failed(e.to_string()))
}
