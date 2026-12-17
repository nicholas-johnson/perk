// One private local socket per app, so shell and agent commands share a page.
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { setTimeout: delay } = require('node:timers/promises');
const out = process.env.PERK_RESULTS;
const key = require('node:crypto').createHash('sha256').update(out).digest('hex').slice(0, 24);
const socket =
  process.platform === 'win32'
    ? '\\\\.\\pipe\\perk-' + key
    : path.join(require('node:os').homedir(), '.perk', 'sessions', key + '.sock');

async function daemon(session) {
  let timer,
    refs = {},
    pending = Promise.resolve();
  const server = net.createServer({ allowHalfOpen: true }, (connection) => {
    connection.on('error', () => {});
    let data = '';
    connection.setEncoding('utf8');
    connection.on('data', (chunk) => (data += chunk));
    connection.on('end', () => {
      const task = pending.then(async () => {
        clearTimeout(timer);
        const { op, args, opts } = JSON.parse(data);
        if (op === 'close') {
          server.close();
          return 'Closed';
        }
        if (op === 'record') return session.record();
        if (op === 'save') return session.save(args[0], opts.format);
        if (op === 'network') return session.network;
        if (op === 'console') return session.messages;
        if (op === 'screenshot') {
          const file = path.join(out, 'screenshot.png');
          await (await session.open()).screenshot({ path: file });
          return file;
        }
        if (op === 'open') await session.step({ goto: args[0] ?? '/' });
        else if (op === 'press') await session.step({ press: args[0] });
        else if (['click', 'fill', 'expect'].includes(op)) {
          const t = refs[args[0]] ? { ...refs[args.shift()] } : {};
          for (const key of ['role', 'name', 'label', 'button', 'selector', 'text'])
            if (opts[key]) t[key] = opts[key];
          if (!Object.keys(t).some((k) => k !== 'text') && args[0] && op !== 'fill')
            t.selector = args.shift();
          if (op === 'fill') t.value = args[0];
          if (op === 'expect' && opts.visible) t.visible = true;
          await session.step({ [op]: t });
        } else if (op !== 'snapshot') throw Error('Unknown browser command');
        const snapshot = await session.snapshot();
        refs = {};
        let n = 0;
        return snapshot
          .split('\n')
          .map((line) => {
            const match = line.match(
              /^\s*- (button|textbox|link|checkbox|combobox|radio|switch) ("(?:[^"\\]|\\.)*")/,
            );
            if (!match) return line;
            const ref = 'e' + ++n;
            refs[ref] = { role: match[1], name: JSON.parse(match[2]) };
            return line + ' [ref=' + ref + ']';
          })
          .join('\n');
      });
      pending = task
        .then(
          (value) => connection.end(JSON.stringify({ value })),
          (e) => connection.end(JSON.stringify({ error: e.message })),
        )
        .finally(idle);
    });
  });
  function idle() {
    clearTimeout(timer);
    if (server.listening) timer = setTimeout(() => server.close(), 15 * 60 * 1000);
  }

  process.umask(0o077);
  server.listen(socket);
  await once(server, 'listening');

  idle();
  await once(server, 'close');
  clearTimeout(timer);
  await session.close();
}

async function client(op, args, opts) {
  if (!op)
    throw Error(
      'Use open, snapshot, click, fill, press, expect, console, network, screenshot, record, save or close',
    );
  fs.mkdirSync(out, { recursive: true });
  const cwd = process.cwd();
  if (process.platform !== 'win32') {
    fs.mkdirSync(path.dirname(socket), { recursive: true, mode: 0o700 });
    if (Buffer.byteLength(socket) > 103) throw Error('Browser session socket path is too long');
  }

  async function connect() {
    const c = net.createConnection(socket);
    await once(c, 'connect');
    return c;
  }
  let connection;
  try {
    connection = await connect();
  } catch (error) {
    if (!['ECONNREFUSED', 'ENOENT'].includes(error.code)) throw error;
    if (!['open', 'record'].includes(op)) throw Error('Start a session with perk browser open /');
    if (error.code === 'ECONNREFUSED' && process.platform !== 'win32' && fs.lstatSync(socket).isSocket())
      fs.unlinkSync(socket);
    const log = fs.openSync(path.join(out, 'browser.log'), 'a', 0o600);
    const extra = opts.url ? ['--url', opts.url] : [];
    if (opts.browser) extra.push('--browser', opts.browser);
    if (opts.headed) extra.push('--headed');
    const child = spawn(process.execPath, [require.resolve('./cli.cjs'), 'browser', 'daemon', ...extra], {
      cwd,
      env: { ...process.env, PERK_APP_ROOT: cwd },
      detached: true,
      stdio: ['ignore', log, log],
    });
    fs.closeSync(log);
    child.unref();
    for (let i = 0; i < 100 && !connection && child.exitCode === null; i++) {
      await delay(100);
      connection = await connect().catch(() => null);
    }
    if (!connection) throw Error('Could not start the browser session. See ' + path.join(out, 'browser.log'));
  }
  let data = '';
  connection.setEncoding('utf8');
  connection.on('data', (s) => (data += s));
  connection.end(JSON.stringify({ op, args, opts }));
  await once(connection, 'end');
  const reply = JSON.parse(data);
  if (reply.error) throw Error(reply.error);
  console.log(opts.json ? JSON.stringify(reply.value) : reply.value);
}

module.exports = { client, daemon };
