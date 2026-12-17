// Verify the installed CLI against a disposable project and a local HTTP server.
// Usage: node integration.cjs /path/to/perk
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const assert = require('node:assert/strict');
const cli = path.resolve(process.argv[2]);
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'perk-runner-'));
const cwd = path.join(temp, 'sample');
const server = require('node:http').createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html' });
  res.end(
    '<!doctype html><html lang="en"><title>Sample</title><main><h1>Hello</h1><button>Save</button></main></html>',
  );
});
async function invoke(args, dir = cwd, code = 0) {
  const c = spawn(cli, args, { cwd: dir, stdio: ['ignore', 'pipe', 'pipe'] });
  let output = '',
    errors = '';
  c.stdout.on('data', (chunk) => (output += chunk));
  c.stderr.on('data', (chunk) => (errors += chunk));
  assert.equal((await once(c, 'close'))[0], code, errors + output);
  return output;
}
async function main() {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const url = 'http://127.0.0.1:' + server.address().port;
  const run = (args = [], code = 0) => invoke(['test', '--url', url, ...args], cwd, code);
  await invoke(['new', 'sample', '--perk-path', path.resolve('../../..')], temp);
  await invoke(['test', 'init']);
  await invoke(['test', 'validate']);
  const file = 'tests/browser/home.test.yaml';
  fs.writeFileSync(
    path.join(cwd, file),
    `name: Page checks
steps:
  - goto: /
  - expect: { heading: Hello }
  - accessibility: true
  - screenshot: page.png
`,
  );
  await run(['--update-snapshots']);
  const result = JSON.parse(await run(['--json']));
  assert.equal(result.stats.expected, 1);
  const source = await invoke(['test', 'convert', file, '--to', 'typescript']);
  assert.match(source, /perk.step/);
  fs.writeFileSync(
    path.join(cwd, file),
    'name: Page checks\nsteps:\n  - goto: /\n  - expect: { heading: Missing }\n',
  );
  const failed = JSON.parse(await run(['--json', '--mode', 'no-js'], 1));
  assert.equal(failed.stats.unexpected, 1);
  const errors = path.join(cwd, 'target/perk-test/results/sample/failures');
  const diagnostic = JSON.parse(fs.readFileSync(path.join(errors, fs.readdirSync(errors)[0]), 'utf8'));
  assert.equal(diagnostic.file, file);
  assert.equal(diagnostic.line, 4);
  assert.equal(diagnostic.lastStep.expect.heading, 'Missing');
  fs.writeFileSync(
    path.join(cwd, file),
    'name: Page checks\nsteps:\n  - goto: /\n  - expect: { heading: Hello }\n',
  );
  assert.equal(JSON.parse(await run(['--json', '--failed'])).stats.expected, 1);
  console.log('Scaffolding, validation, visual baseline, axe, failure diagnostics and rerun passed');
}
main()
  .catch((error) => {
    console.error(error);
    process.exitCode = 1;
  })
  .finally(() => {
    server.close();
    fs.rmSync(temp, { recursive: true, force: true });
  });
