const fs = require('node:fs');
const path = require('node:path');
const { spawn, spawnSync } = require('node:child_process');
const { parseArgs } = require('node:util');
const { parse, convert } = require('./steps.cjs');
const out = process.env.PERK_RESULTS;
const pw = path.join(path.dirname(require.resolve('playwright/package.json')), 'cli.js');
const [command, ...args] = process.argv.slice(2);
const options = Object.fromEntries(
  [
    'visible',
    'headed',
    'json',
    'watch',
    'failed',
    'debug',
    'ui',
    'coverage',
    'uncovered',
    'open',
    'update-snapshots',
    'list',
  ].map((k) => [k, { type: 'boolean' }]),
);
for (const k of [
  'url',
  'browser',
  'filter',
  'mode',
  'to',
  'device',
  'platform',
  'timeout',
  'name',
  'role',
  'label',
  'button',
  'selector',
  'text',
  'format',
  'changed',
  'baseline',
])
  options[k] = { type: 'string' };
let server;
function stop() {
  server?.kill();
}
process.on('exit', stop);
for (const sig of ['SIGINT', 'SIGTERM']) process.once(sig, () => process.exit(130));

async function start(coverage = false) {
  const pkg = process.env.PERK_PACKAGE;
  const result = spawnSync('cargo', ['build', '-p', pkg, '--message-format=json'], {
    env: { ...process.env, PERK_TEST: coverage ? '1' : '0' },
    encoding: 'utf8',
    maxBuffer: 32 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (result.error) throw result.error;
  const messages = result.stdout
    .trim()
    .split('\n')
    .filter(Boolean)
    .map((s) => JSON.parse(s));
  if (result.status !== 0) {
    for (const m of messages) if (m.message?.rendered) console.error(m.message.rendered);
    throw Error('App build failed');
  }
  const bins = messages.filter((m) => m.target?.kind.includes('bin') && m.executable);
  const bin = bins.find((m) => m.target.name === pkg) ?? (bins.length === 1 && bins[0]);
  if (!bin) throw Error('Cannot select application binary. Use --url.');
  if (coverage) {
    const build = messages.find(
      (m) => m.reason === 'build-script-executed' && m.package_id === bin.package_id,
    );
    if (!build) throw Error('Missing Perk app build script');
    const manifest = path.join(build.out_dir, 'perk-test.json');
    process.env.PERK_TEST_MANIFEST = manifest;
    if (coverage === true) require('./coverage.cjs').prepare(manifest);
    fs.mkdirSync(out, { recursive: true });
    process.env.PERK_TEST_EVENTS = path.join(out, 'events-' + process.pid + '.jsonl');
    fs.writeFileSync(process.env.PERK_TEST_EVENTS, '', { flag: 'wx', mode: 0o600 });
    process.once('exit', () => fs.rmSync(process.env.PERK_TEST_EVENTS, { force: true }));
  }
  const addr = '127.0.0.1:0';
  const argv = ['serve', addr];
  server = spawn(bin.executable, argv, {
    stdio: ['ignore', 'pipe', 'inherit'],
    env: { ...process.env, PERK_SESSIONS_STORE: 'memory' },
  });
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('Server startup timed out. Try --url.')), 30000);
    let log = '';
    server.stdout.on('data', (chunk) => {
      log = (log + chunk).slice(-4096);
      const match = log.match(/http:\/\/127\.0\.0\.1:\d+(?=\s)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[0]);
        log = '';
      }
    });
    server.on('error', reject);
    server.on('exit', () => {
      clearTimeout(timer);
      reject(Error('App exited before announcing its URL'));
    });
  });
}

function generate() {
  const dest = path.join(out, 'generated');
  fs.rmSync(dest, { recursive: true, force: true });
  fs.mkdirSync(dest, { recursive: true });
  let count = 0;
  for (const root of ['tests/browser', 'tests/shared']) {
    const files = fs.existsSync(root)
      ? fs
          .readdirSync(root, { recursive: true })
          .filter((f) => /\.test\.ya?ml$/.test(f))
          .sort()
      : [];
    for (const file of files) {
      const spec = parse(path.join(root, file));
      const target = path.join(dest, root, file + '.spec.js');
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(
        target,
        convert(spec).replace(
          'import { test, expect } from "perk-test";',
          'const {test} = require("perk-test");',
        ),
      );
    }
    count += files.length;
  }
  return count;
}

function run(argv) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [pw, ...argv], { stdio: 'inherit' });
    child.on('error', reject);
    child.on('exit', (code) => resolve(code ?? 1));
  });
}

async function main() {
  const {
    values: opts,
    positionals: [action, file, ...extra],
  } = parseArgs({ args, options, allowPositionals: true });
  const config = fs.existsSync('perk.toml')
    ? require('smol-toml').parse(fs.readFileSync('perk.toml', 'utf8'))
    : {};
  const settings = config.test ?? {};
  if (opts.timeout !== undefined) {
    opts.timeout = Number(opts.timeout);
    if (!Number.isSafeInteger(opts.timeout) || opts.timeout < 1)
      throw Error('Expected timeout in milliseconds');
    settings.timeout = opts.timeout;
  } else opts.timeout = settings.timeout;
  if (opts.platform && opts.platform !== 'web') {
    if (!['ios', 'android'].includes(opts.platform)) throw Error('Choose web, ios or android');
    if (command === 'coverage') return require('./native.cjs').show(opts);
    if (command !== 'test' || action)
      throw Error('Native runs use perk test --platform ios|android --device <id>');
    return require('./native.cjs').run(opts, config.native?.id);
  }
  if (opts.browser) settings.browser = opts.browser;
  if (opts.headed) settings.headless = false;
  settings.javaScriptEnabled = opts.mode !== 'no-js';
  if (opts.mode && !['server', 'browser', 'no-js'].includes(opts.mode))
    throw Error('Unknown test mode ' + opts.mode);
  if (opts.mode === 'server') {
    const argv = ['test', '-p', process.env.PERK_PACKAGE, '--tests'];
    if (opts.filter) argv.push(opts.filter);
    const child = spawn('cargo', argv, { stdio: 'inherit' });
    return (await require('node:events').once(child, 'exit'))[0] ?? 1;
  }
  if (opts.watch) {
    let running = false,
      dirty = false,
      timer;
    async function rerun() {
      if (running) {
        dirty = true;
        return;
      }
      running = true;
      do {
        dirty = false;
        const child = spawn(process.execPath, [__filename, command, ...args.filter((a) => a !== '--watch')], {
          stdio: 'inherit',
        });
        await require('node:events').once(child, 'close');
      } while (dirty);
      running = false;
    }
    for (const dir of ['src', 'tests', 'public', 'perk.toml', 'Cargo.toml', 'build.rs']) {
      if (fs.existsSync(dir))
        fs.watch(dir, { recursive: fs.statSync(dir).isDirectory() }, () => {
          clearTimeout(timer);
          timer = setTimeout(rerun, 250);
        });
    }
    return rerun();
  }
  if (command === 'browser') {
    const browser = require('./browser.cjs');
    if (action === 'daemon' && process.env.PERK_APP_ROOT) {
      return browser.daemon(
        require('./session.cjs').create(settings, async () => opts.url ?? (await start('inspect'))),
      );
    }
    return browser.client(action, file === undefined ? [] : [file, ...extra], opts);
  }
  if (command === 'coverage') return require('./coverage.cjs').show(opts);
  if (command !== 'test') throw Error('Unknown command ' + command);
  if (action === 'init') {
    fs.mkdirSync('tests/browser', { recursive: true });
    for (const name of ['schema.json', 'home.test.yaml']) {
      const dest = path.join('tests/browser', name);
      if (!fs.existsSync(dest)) fs.copyFileSync(path.join(__dirname, name), dest, fs.constants.COPYFILE_EXCL);
    }
    return;
  }
  if (action === 'convert') {
    if (!file || (opts.to && opts.to !== 'typescript'))
      throw Error('Expected a YAML file and --to typescript');
    process.stdout.write(convert(parse(file)));
    return;
  }
  if (action === 'install') {
    // Other projects can still depend on browser revisions this runner doesn't use.
    process.env.PLAYWRIGHT_SKIP_BROWSER_GC = '1';
    return run(['install', settings.browser ?? 'chromium']);
  }
  if (action === 'validate') {
    const count = file
      ? (parse(file), 1)
      : ['tests/browser', 'tests/shared', 'tests/native', 'tests/fixtures'].reduce((total, dir) => {
          if (!fs.existsSync(dir)) return total;
          const files = fs
            .readdirSync(dir, { recursive: true })
            .filter((f) => (dir === 'tests/fixtures' ? /\.ya?ml$/.test(f) : /\.test\.ya?ml$/.test(f)));
          for (const f of files) parse(path.join(dir, f));
          return total + files.length;
        }, 0);
    console.log(opts.json ? JSON.stringify({ valid: true, count }) : count + ' valid YAML tests');
    return;
  }
  if (opts.ui || ['inspect', 'record', 'mcp', 'snapshot'].includes(action)) {
    const childArgs = [];
    if (opts.url) childArgs.push('--url', opts.url);
    if (opts.browser) childArgs.push('--browser', opts.browser);
    if (opts.mode) childArgs.push('--mode', opts.mode);
    const session = require('./session.cjs').create(
      settings,
      async () => opts.url ?? (await start('inspect')),
    );
    if (opts.ui || action === 'inspect' || action === 'record') {
      return require('./harness.cjs').show(session, {
        record: action === 'record',
        run: async (filter) => {
          const flags = opts.url ? [] : ['--coverage'];
          if (filter) flags.push('--filter', filter);
          const child = spawn(process.execPath, [__filename, 'test', ...childArgs, ...flags], {
            stdio: ['ignore', 'pipe', 'pipe'],
          });
          let output = '';
          for (const stream of [child.stdout, child.stderr]) stream.on('data', (chunk) => (output += chunk));
          await require('node:events').once(child, 'close');
          return output;
        },
      });
    }
    if (action === 'mcp') return require('./mcp.cjs').serve(session, childArgs);
    try {
      await session.step({ goto: file || '/' });
      console.log(await session.snapshot());
    } finally {
      await session.close();
    }
    return;
  }
  if (action || file || extra.length) throw Error('Unknown test command ' + action);
  generate();
  opts.coverage = !opts.list && !!(opts.coverage || (!opts.url && settings.coverage?.enabled));
  if (opts.coverage && opts.url)
    throw Error('Compiler coverage needs a Perk-managed test build. Omit --url.');
  const url = opts.url ?? (opts.list ? 'http://localhost' : await start(opts.coverage));
  process.env.PERK_OPTIONS = JSON.stringify({ ...opts, settings, url });
  const argv = ['test', '--config', path.join(__dirname, 'config.cjs')];
  if (opts.filter) argv.push('--grep', opts.filter);
  if (opts.failed) argv.push('--last-failed');
  for (const flag of ['debug', 'list', 'update-snapshots']) if (opts[flag]) argv.push('--' + flag);
  if (!opts.list) fs.rmSync(path.join(out, 'failures'), { recursive: true, force: true });
  const code = await run(argv);
  if (opts.coverage) {
    const coverage = require('./coverage.cjs');
    const data = coverage.report(settings.coverage);
    console.error(coverage.format(data));
    if (data.failed.length) {
      console.error('Coverage thresholds failed: ' + data.failed.join(', '));
      return 1;
    }
  }
  return code;
}
main()
  .finally(stop)
  .then((code) => {
    process.exitCode = code ?? 0;
  })
  .catch((e) => {
    if (args.includes('--json') && !args.includes('mcp')) console.log(JSON.stringify({ error: e.message }));
    else console.error(e.message);
    process.exitCode = 1;
  });
