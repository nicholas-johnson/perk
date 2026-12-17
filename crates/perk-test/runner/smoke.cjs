// Run with node smoke.cjs [path to perk] from this directory after building hello.
const { Client } = require('@modelcontextprotocol/sdk/client/index.js');
const { StdioClientTransport } = require('@modelcontextprotocol/sdk/client/stdio.js');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const path = require('node:path');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const cwd = path.resolve('../../../examples/hello');
async function main() {
  const app = spawn(path.resolve('../../../target/debug/hello'), ['serve', '127.0.0.1:0'], { cwd });
  const client = new Client({ name: 'integration', version: '1.0.0' });
  try {
    const url = (await once(app.stdout, 'data'))[0].toString().match(/http:\S+/)[0];
    const command = process.argv[2] ? path.resolve(process.argv[2]) : process.execPath;
    const args = [...(process.argv[2] ? [] : [require.resolve('./cli.cjs')]), 'test', 'mcp', '--url', url];
    const transport = new StdioClientTransport({ command, args, cwd });
    await client.connect(transport);
    const call = async (name, args = {}) => {
      const response = await client.callTool({ name: 'perk_' + name, arguments: args });
      assert(!response.isError, response.content[0].text);
      return response.content[0].text;
    };
    console.log((await client.listTools()).tools.map((t) => t.name));
    assert.match(await call('open', { path: '/' }), /Hello, world/);
    await call('test_record');
    assert.match(await call('fill', { label: 'What should I call you?', value: 'Ada' }), /Hello, Ada/);
    assert.match(await call('click', { button: 'Increase' }), /That's one/);
    await call('expect', { selector: '#count', text: '1' });
    const name = 'recorded-' + process.pid;
    const file = path.join(cwd, await call('test_save', { name }));
    try {
      assert.equal(require('./steps.cjs').parse(file).steps.length, 4);
    } finally {
      fs.unlinkSync(file);
    }
    console.log('Recording passed');
    process.chdir(cwd);
    const session = require('./session.cjs').create({}, async () => url);
    let view;
    try {
      view = await require('./harness.cjs').launch(session, { headless: true });
      const ui = view.ui;
      ui.setDefaultTimeout(30000);
      await ui.selectOption('#file', 'tests/browser/counter.test.yaml');
      await ui.waitForSelector('li.current, #status.error');
      assert.equal(await ui.innerText('#status'), 'Ready');
      await ui.click('#play');
      await ui.waitForFunction(
        () => !document.querySelector('li.current') || document.querySelector('.error'),
      );
      assert.equal(await ui.innerText('#status'), 'Ready');
      const rect = await (await session.open()).getByRole('button', { name: 'Increase' }).boundingBox();
      const box = await ui.locator('#preview').boundingBox();
      await ui.mouse.click(
        box.x + ((rect.x + rect.width / 2) * box.width) / 900,
        box.y + ((rect.y + rect.height / 2) * box.height) / 760,
      );
      await ui.waitForFunction(() => document.querySelector('#element').innerText.includes('Increase'));
      await ui.click('#click');
      await ui.waitForFunction(() => document.querySelector('#details').innerText.includes("That's one."));
      await ui.check('#overlay');
      await ui.waitForFunction(() => document.querySelector('#status').innerText === 'Ready');
      await ui.uncheck('#js');
      await ui.waitForFunction(
        () =>
          document.querySelector('#status').innerText === 'Ready' && !document.querySelector('#js').checked,
      );
      assert.equal(await (await session.open()).locator('#count').innerText(), '0');
      console.log('Harness passed');
    } finally {
      await view?.browser.close();
      await session.close();
    }
  } finally {
    await client.close();
    app.kill();
  }
}
main().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
