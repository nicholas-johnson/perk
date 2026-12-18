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

pub const USAGE: &str = "usage: perk lsp [--stdio] [--typescript]\n\nStart the Perk language server over standard input and output.\n";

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
    typescript: bool,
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
        // Only the explicit --typescript mode loads a project-installed compiler.
        let typed = self
            .typescript
            .then(|| crate::typecheck::check_buffers(&project, &self.buffers));
        let checker = tooling::TemplateChecker::new(&project, &self.buffers);
        for (open, (uri, version)) in &self.documents {
            if root(open) != project {
                continue;
            }
            let src = &self.buffers[open];
            let mut diagnostics = vec![];
            let mut issues = checker.diagnostics(open);
            match &typed {
                Some(Ok(extra)) => issues.extend(extra.iter().filter(|i| i.file == *open).cloned()),
                Some(Err(message)) => diagnostics.push(
                    json!({"source":"perk","severity":1,"range":range(src,0,0),"message":message}),
                ),
                None => {}
            }
            for issue in issues {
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
    fn location(&self, loc: &tooling::Location) -> Option<(String, Value)> {
        let uri = match self.documents.get(&loc.file) {
            Some((uri, _)) => uri.clone(),
            None => Url::from_file_path(&loc.file).ok()?.to_string(),
        };
        let disk;
        let src = if let Some(src) = self.buffers.get(&loc.file) {
            src
        } else {
            disk = std::fs::read_to_string(&loc.file).ok()?;
            &disk
        };
        Some((uri, range(src, loc.start, loc.end)))
    }

    fn workspace_edit(&self, edits: Vec<tooling::Edit>) -> Result<Value, String> {
        let mut changes = BTreeMap::<String, Vec<Value>>::new();
        for edit in edits {
            let (uri, range) = self
                .location(&edit.location)
                .ok_or("Cannot read a target document")?;
            changes
                .entry(uri)
                .or_default()
                .push(json!({"range":range,"newText":edit.text}));
        }
        Ok(json!({"changes":changes}))
    }

    fn refactor(&self, method: &str, p: &Value) -> Result<Value, String> {
        let file = path(p).ok_or("Missing file URI")?;
        let src = self.buffers.get(&file).ok_or("Document is not open")?;
        let pos = if method == "textDocument/codeAction" {
            &p["range"]["start"]
        } else {
            &p["position"]
        };
        let at = offset(src, pos).ok_or("Invalid position")?;
        let root = root(&file);
        Ok(match method {
            "textDocument/references" => Value::Array(
                tooling::references(
                    &root,
                    &file,
                    &self.buffers,
                    at,
                    p["context"]["includeDeclaration"].as_bool() == Some(true),
                )
                .iter()
                .filter_map(|loc| self.location(loc))
                .map(|(uri, range)| json!({"uri":uri,"range":range}))
                .collect(),
            ),
            "textDocument/prepareRename" => {
                tooling::prepare_rename(&root, &file, &self.buffers, at)
                    .map_or(Value::Null, |loc| range(src, loc.start, loc.end))
            }
            "textDocument/rename" => self.workspace_edit(tooling::rename(
                &root,
                &file,
                &self.buffers,
                at,
                p["newName"].as_str().ok_or("Missing new name")?,
            )?)?,
            _ => {
                if p["context"]["only"].as_array().is_some_and(|kinds| {
                    !kinds
                        .iter()
                        .any(|k| matches!(k.as_str(), Some("refactor" | "refactor.rewrite")))
                }) {
                    return Ok(json!([]));
                }
                if let Some(edit) = tooling::expand_shorthand(&root, &file, &self.buffers, at) {
                    json!([{"title":"Expand attribute shorthand","kind":"refactor.rewrite","edit":self.workspace_edit(vec![edit])?}])
                } else {
                    json!([])
                }
            }
        })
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
fn serve(connection: Connection, typescript: bool) -> Result<(), String> {
    connection.initialize(json!({"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":1,"save":true},"completionProvider":{"triggerCharacters":[".","<",":"]},"definitionProvider":true,"referencesProvider":true,"renameProvider":{"prepareProvider":true},"codeActionProvider":{"codeActionKinds":["refactor.rewrite"]}})).map_err(|e|e.to_string())?;
    let mut server = Server {
        typescript,
        ..Default::default()
    };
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
                    "textDocument/references"
                    | "textDocument/prepareRename"
                    | "textDocument/rename"
                    | "textDocument/codeAction" => match server.refactor(&r.method, &r.params) {
                        Ok(result) => Response::new_ok(r.id, result),
                        Err(message) => Response::new_err(r.id, -32602, message),
                    },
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
    let mut typescript = false;
    for arg in args {
        match arg.as_str() {
            "--stdio" => {}
            "--typescript" => typescript = true,
            "-h" | "--help" => return Err(CliError::Help),
            _ => return Err(CliError::Usage(format!("unknown option `{arg}`"))),
        }
    }
    let (connection, threads) = Connection::stdio();
    serve(connection, typescript)?;
    threads.join().map_err(|e| CliError::Failed(e.to_string()))
}
