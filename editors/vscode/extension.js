// Perk owns parsing and type inference. This client only connects VS Code
// and Cursor to the same local CLI the project uses in a terminal.
const vscode = require("vscode");
const { LanguageClient, TransportKind } = require("vscode-languageclient/node");

let client;
async function activate() {
  const settings = vscode.workspace.getConfiguration("perk");
  if (!settings.get("languageServer.enabled", true)) return;
  client = new LanguageClient("perk", "Perk", {
    command: settings.get("languageServer.path", "perk"),
    args: settings.get("languageServer.typescript", false) && vscode.workspace.isTrusted ? ["lsp", "--typescript"] : ["lsp"],
    transport: TransportKind.stdio
  }, { documentSelector: [{ language: "perk", scheme: "file" }] });
  try {
    await client.start();
  } catch (error) {
    client = undefined;
    vscode.window.showWarningMessage("Could not start perk lsp. Check perk.languageServer.path and your CLI version. " + error.message);
  }
}
async function deactivate() {
  if (client) await client.stop();
}
module.exports = { activate, deactivate };
