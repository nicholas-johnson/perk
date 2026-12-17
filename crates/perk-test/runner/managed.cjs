// Exercise compiler metadata and actual runtime state through the public MCP interface.
const { Client } = require('@modelcontextprotocol/sdk/client/index.js');
const { StdioClientTransport } = require('@modelcontextprotocol/sdk/client/stdio.js');
const path = require('node:path');
const assert = require('node:assert/strict');
const command = path.resolve(process.argv[2]);
async function check(pkg, verify) {
  const client = new Client({ name: 'managed-test', version: '1.0.0' });
  try {
    await client.connect(
      new StdioClientTransport({ command, args: ['test', '-p', pkg, 'mcp'], cwd: path.resolve('../../..') }),
    );
    async function call(name, args = {}) {
      const response = await client.callTool({ name: 'perk_' + name, arguments: args }, undefined, {
        timeout: 240000,
      });
      assert(!response.isError, response.content[0].text);
      const text = response.content[0].text;
      try {
        return JSON.parse(text);
      } catch {
        return text;
      }
    }
    await verify(call);
    console.log(pkg + ' inspector passed');
  } finally {
    await client.close();
  }
}
async function main() {
  await check('hello', async (call) => {
    const routes = await call('routes');
    assert(routes.some((r) => r.route === '/'));
    await call('open', { path: '/' });
    const target = { button: 'Increase' };
    const [source] = await call('element_source', target);
    assert.equal(source.file, 'src/routes/index.perk');
    assert.equal(source.label, 'onclick');
    await call('click', target);
    assert.equal((await call('state')).count, 1);
    assert((await call('render_trace')).some((p) => p.kind === 'handlers'));
    assert((await call('render_trace')).some((p) => p.kind === 'state'));
    assert.equal((await call('test_validate', { yaml: 'name: Broken\nsteps: []' })).valid, false);
    assert(Array.isArray(await call('accessibility')));
    assert.equal((await call('tests')).code, 0);
  });
  await check('test-pages', async (call) => {
    await call('open', { path: '/components' });
    const tree = await call('component_tree');
    assert(tree.some((node) => node.file.endsWith('Card.perk')));
  });
  await check('account-demo', async (call) => {
    await call('open', { path: '/login' });
    assert((await call('actions')).includes('/login'));
    await call('select', { role: 'combobox', name: 'Account', value: 'alice' });
    await call('click', { button: 'Sign in' });
    assert((await call('source_calls')).some(([, s]) => s === 'account'));
    assert((await call('action_calls')).some(([, s]) => s === '/login'));
  });
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
