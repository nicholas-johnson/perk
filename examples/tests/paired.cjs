// Run a real browser and one installed app against the same disposable server.
// Maestro runs its JS on the host. Each named step hands control to Playwright
// and waits for its assertions before the phone proceeds.
const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs');
const http = require('node:http');
const net = require('node:net');
const path = require('node:path');
const tools = require('node:module').createRequire(path.resolve(__dirname, '../../crates/perk-test/runner/package.json'));
const { chromium } = tools('playwright');
const { expect } = tools('playwright/test');
const YAML = tools('yaml');

async function listen(server, port = 0) {
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  return server.address().port;
}

// Dropping only new requests leaves live sync's long poll connected.
async function phoneLink(port, upstream) {
  const connections = new Set();
  let online = true;
  const server = net.createServer(phone => {
    if (!online) return phone.destroy();
    const app = net.connect(upstream, '127.0.0.1');
    const close = () => {
      connections.delete(close);
      phone.destroy();
      app.destroy();
    };
    connections.add(close);
    for (const socket of [phone, app]) socket.on('error', close).on('close', close);
    phone.pipe(app).pipe(phone);
  });
  const boundPort = await listen(server, port);
  function disconnect() {
    online = false;
    for (const close of connections) close();
  }
  return {
    port: boundPort,
    disconnect,
    reconnect() { online = true; },
    close() { disconnect(); server.close(); },
  };
}

// A repeated launch is a restart, not a reference to an earlier command.
// Maestro does not expand the YAML aliases generated for shared objects.
function maestroFlow(appId, name, commands) {
  return YAML.stringify({ appId, name }) + '---\n' +
    YAML.stringify(commands, { aliasDuplicateObjects: false });
}

const launch = { launchApp: { stopApp: true } };
const tap = text => ({ tapOn: { text } });
const see = (text, timeout = 30000) => ({ extendedWaitUntil: { visible: { text }, timeout } });

async function loans({ page, step }) {
  const borrow = 'Borrow The Tide Atlas';
  const giveBack = 'Return The Tide Atlas';
  const button = name => page.getByRole('button', { name, exact: true });
  await button('Read as Alice').click();
  await expect(button(borrow)).toBeVisible();
  return [
    launch, tap('Read as Bob'), see(borrow),
    step('web-borrows', async () => {
      await button(borrow).click();
      await expect(button(giveBack)).toBeVisible();
    }),
    tap(borrow), see('Already borrowed'),
    step('web-returns', async () => {
      await button(giveBack).click();
      await expect(button(borrow)).toBeVisible();
    }),
    tap('Check availability'), see(borrow), tap(borrow), see(giveBack),
    step('stale-web-borrow', async () => {
      await button(borrow).click();
      await expect(page.getByText('Already borrowed')).toBeVisible();
      await expect(button(giveBack)).toHaveCount(0);
    }),
    tap(giveBack), see(borrow),
    step('available-again', async () => {
      await page.reload();
      await expect(button(borrow)).toBeVisible();
    }),
    tap('Sign out'), see('Read as Bob'),
  ];
}

async function checklist({ page, step, link }) {
  const button = name => page.getByRole('button', { name, exact: true });
  const title = name => page.getByRole('heading', { name, exact: true });
  await button('Red team').click();
  await page.getByLabel('New task').fill('Milk');
  await button('Add').click();
  await expect(title('Milk')).toBeVisible();

  function conflict(original, local, remote, keepMine) {
    const chosen = keepMine ? local : remote;
    return [
      step('disconnect-' + local, link.disconnect), see('Offline'),
      // A touch during a list update can be dropped. Only repeat opening
      // the editor, never the input, save, or conflict resolution.
      { retry: { maxRetries: 2, commands: [tap('Edit'), see('Rename task', 5000)] } },
      tap('Rename task'), { eraseText: original.length }, { inputText: local },
      tap('Save'), see('1 pending edit'), launch, see('Offline'), see('1 pending edit'),
      see(local + ' · pending'),
      step('rename-' + remote, async () => {
        await page.reload();
        await expect(title(original)).toBeVisible();
        await page.getByLabel('Rename task').fill(remote);
        await button('Save').click();
        await expect(title(remote)).toBeVisible();
        link.reconnect();
      }),
      // The task list can keep the edited row in view when the conflict
      // arrives above it. Scroll to the review before reading both titles.
      see('Review the changes at the top of the list before adding a task.'),
      { scrollUntilVisible: { element: { text: 'On server: ' + remote }, direction: 'UP', timeout: 15000 } },
      see('On server: ' + remote), see('Local: ' + local),
      tap(keepMine ? 'Apply my edit' : 'Use server'), see('0 pending edits'), see(chosen),
      step('verify-' + chosen, async () => {
        await page.reload();
        await expect(page.getByRole('article')).toHaveCount(1);
        await expect(title(chosen)).toBeVisible();
      }),
    ];
  }
  return [
    launch,
    // A prior aborted pairing may have left a local session behind. Only
    // sign out on the initial launch. The offline restarts must keep it.
    { runFlow: {
      when: { visible: { text: 'Sign out on this device' } },
      commands: [tap('Sign out on this device')],
    } },
    see('Red team'),
    // A tap immediately after launch can leave the team chooser on screen.
    // Stop retrying as soon as the chooser closes, even if sync is slow.
    { retry: { maxRetries: 2, commands: [
      tap('Red team'),
      { extendedWaitUntil: { notVisible: { text: 'Red team' }, timeout: 5000 } },
    ] } },
    see('Connected'), see('Milk'),
    ...conflict('Milk', 'Oat', 'Soy', true),
    ...conflict('Oat', 'Rice', 'Tea', false),
    step('disconnect-for-merge', link.disconnect), see('Offline'), tap('Mark done: Tea'), see('1 pending edit'),
    step('web-stars', async () => {
      await button('Star').click();
      await expect(button('Unstar')).toBeVisible();
      link.reconnect();
    }),
    see('0 pending edits'), see('Reopen: Tea'), see('Unstar'),
    step('verify-merge', async () => {
      await page.reload();
      await expect(button('Reopen')).toBeVisible();
      await expect(button('Unstar')).toBeVisible();
      await expect(page.getByRole('article')).toHaveCount(1);
    }),
    tap('Sign out on this device'), see('Red team'),
  ];
}

async function paired({ pkg, platform, device, appId, port, url, dir, run }) {
  const browser = await chromium.launch();
  let link, error;
  const pending = [];
  const control = http.createServer(async (req, res) => {
    const next = pending[0];
    if (!next || req.url !== next.url || req.method !== 'GET') return res.writeHead(404).end();
    pending.shift();
    try {
      console.log('Browser step:', next.name);
      await next.action();
      res.end('OK');
    } catch (e) {
      error = e;
      res.writeHead(500).end('Browser step failed');
    }
  });
  try {
    link = await phoneLink(port, Number(new URL(url).port));
    const localPort = await listen(control);
    const page = await browser.newPage();
    page.setDefaultTimeout(15000);
    await page.goto(url);
    function step(name, action) {
      const url = '/' + randomUUID();
      pending.push({ url, name, action });
      const script = name + '.js';
      fs.writeFileSync(path.join(dir, script),
        'if (http.get("http://127.0.0.1:' + localPort + url + '").status != 200) throw new Error("' + name + ' failed")\n');
      return { runScript: script };
    }
    const commands = await (pkg === 'checklist' ? checklist : loans)({ page, step, link });
    const flow = path.join(dir, 'paired.yaml');
    fs.writeFileSync(flow, maestroFlow(appId, pkg + ' with browser', commands));
    await run(process.env.MAESTRO_BIN || 'maestro', ['--device', device, '--platform', platform,
      'test', flow, '--test-output-dir', dir]);
    if (error) throw error;
    assert.equal(pending.length, 0, 'Maestro missed a browser step');
  } catch (e) {
    throw error || e;
  } finally {
    link?.close();
    control.close();
    control.closeAllConnections();
    await browser.close();
  }
}

module.exports = { paired, phoneLink, maestroFlow };
