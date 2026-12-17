// Load this file with --extensionTestsPath in a disposable VS Code workspace.
// The test runner supplies a CLI on PATH and a project made with perk new.
const vscode = require('vscode');
const assert = require('node:assert/strict');

async function until(test) {
  for (let i = 0; i < 120; i++) {
    const value = await test();
    if (value) return value;
    await new Promise(done => setTimeout(done, 100));
  }
  throw Error('Timed out waiting for the Perk language client');
}

exports.run = async function () {
  const root = vscode.workspace.workspaceFolders[0].uri;
  const uri = vscode.Uri.joinPath(root, 'src/routes/hello.perk');
  const doc = await vscode.workspace.openTextDocument(uri);
  const editor = await vscode.window.showTextDocument(doc);
  await vscode.extensions.getExtension('perk-rs.perk').activate();
  const at = doc.positionAt(doc.getText().indexOf('data.message') + 6);
  await until(async () => {
    const locations = await vscode.commands.executeCommand('vscode.executeDefinitionProvider', uri, at);
    return locations.some(l => (l.uri || l.targetUri).path.endsWith('/src/sources.rs'));
  });
  const markup = '<script>import Card from "$lib/Card.perk";</script>\n<Card title="Title" tittle="Oops" />';
  await editor.edit(edit => edit.replace(new vscode.Range(doc.positionAt(0),doc.positionAt(doc.getText().length)),markup));
  const issue = await until(() => vscode.languages.getDiagnostics(uri).find(d => d.source === 'perk' && d.message.includes('tittle')));
  assert.equal(doc.getText(issue.range),'tittle');
  const list = await vscode.commands.executeCommand('vscode.executeCompletionItemProvider',uri,issue.range.start);
  assert.ok(list.items.some(i => i.label === 'title' && i.detail === 'component prop'));
  await vscode.commands.executeCommand('workbench.action.files.revert');
  await until(() => !vscode.languages.getDiagnostics(uri).some(d => d.source === 'perk'));
  console.log('Perk extension host smoke test passed');
};
