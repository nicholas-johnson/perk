#!/usr/bin/env node
// From the workspace root: node examples/tests/run.cjs [--app hello] [--platform web]
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { parseArgs } = require('node:util');
const { createInterface } = require('node:readline');
const root = path.resolve(__dirname, '../..');
process.chdir(root);
const target = path.resolve(process.env.CARGO_TARGET_DIR || 'target');
const bin = name => path.join(target, 'debug', name);
const perk = bin('perk');
const args = parseArgs({ options: {
  platform: { type: 'string' }, app: { type: 'string' },
  only: { type: 'string' }, installed: { type: 'boolean' },
  'resume-ios-driver': { type: 'boolean' },
} }).values;
const apps = ['hello', 'todos', 'account-demo', 'lending-library', 'checklist'];
const advanced = new Set(['lending-library', 'checklist']);
const platforms = ['web', 'ios', 'android'];
const layer = args.only;
if (args.app && !apps.includes(args.app)) throw Error('Choose ' + apps.join(', '));
if (args.platform && !platforms.includes(args.platform)) throw Error('Choose ' + platforms.join(', '));
if (layer && !['rust', 'ui', 'paired'].includes(layer)) throw Error('Choose rust, ui or paired');
if (layer === 'paired' && (args.platform === 'web' || args.app && !advanced.has(args.app)))
  throw Error('Paired checks need ios or android and lending-library or checklist');
const packages = apps.filter(p => !args.app || args.app === p).filter(p => layer !== 'paired' || advanced.has(p));
const dir = path.join(target, 'showcase', new Date().toISOString().replaceAll(':', '-'));
fs.mkdirSync(dir, { recursive: true });
const results = [];
const children = new Set();
const env = { ...process.env, MAESTRO_CLI_NO_ANALYTICS: '1' };
// Keep a developer's dev server, sessions and upstream accounts out of the suite.
for (const key of Object.keys(env)) {
  if (/^PERK_(DEV_|SERVER_|SESSIONS_)/.test(key)) delete env[key];
}
delete env.DEMO_ACCOUNTS_ADDR;
delete env.PERK_NATIVE_SERVER;
env.PERK_SESSIONS_STORE = 'memory';
// A cold XCUITest launch can take longer than Maestro's two-minute default.
// This allowance is separate from the time to satisfy a UI assertion.
if (!args.platform || args.platform === 'ios') env.MAESTRO_DRIVER_STARTUP_TIMEOUT ??= '300000';
const tools = require('node:module').createRequire(path.join(root, 'crates/perk-test/runner/package.json'));

function child(cmd, argv, options = {}) {
  const proc = spawn(cmd, argv, { env, stdio: 'inherit', ...options });
  children.add(proc);
  proc.once('close', () => children.delete(proc));
  return proc;
}
for (const signal of ['SIGTERM', 'SIGINT']) process.once(signal, () => {
  for (const proc of children) proc.kill();
  process.exitCode = 1;
  process.exit(1);
});
async function run(cmd, argv) {
  const proc = child(cmd, argv, { stdio: ['ignore', 'pipe', 'pipe'] });
  // Perk Test keeps the latest per-app report. Keep output from each check
  // here too so rerunning a failed check doesn't replace the evidence.
  const log = path.join(dir, results.length + '.log');
  for (const channel of ['stdout', 'stderr']) {
    proc[channel].on('data', chunk => {
      process[channel].write(chunk);
      fs.appendFileSync(log, chunk);
    });
  }
  const [code, signal] = await once(proc, 'close');
  if (code !== 0) throw Error([path.basename(cmd), ...argv].join(' ') + ' exited with ' + (signal || code));
}

async function check(name, task) {
  console.log('\n--- ' + name);
  const result = { name, status: 'passed' };
  try {
    await task();
  } catch (error) {
    result.status = error.code === 'ENOENT' || error.code === 'MODULE_NOT_FOUND' ||
      error.code === 'BLOCKED' || error.code === 'EADDRINUSE' ? 'blocked' : 'failed';
    result.reason = error.message;
    console.error(error);
    process.exitCode = 1;
  }
  const log = results.length + '.log';
  if (fs.existsSync(path.join(dir, log))) result.log = log;
  results.push(result);
  fs.writeFileSync(path.join(dir, 'report.json'), JSON.stringify(results, null, 2) + '\n');
  return result.status === 'passed';
}
function blocked(reason) { throw Object.assign(Error(reason), { code: 'BLOCKED' }); }

// Each invocation owns a fresh session store, catalogue and checklist file.
// Never fall back to a server that happens to be listening on the same port.
async function withServer(pkg, port, test) {
  const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'perk-showcase-'));
  const proc = child(bin(pkg), ['serve', '127.0.0.1:' + port], { cwd, stdio: ['ignore', 'pipe', 'inherit'] });
  const lines = createInterface({ input: proc.stdout });
  try {
    const [line] = await Promise.race([
      once(lines, 'line'),
      once(proc, 'exit').then(() => { throw Error(pkg + ' exited before listening'); }),
    ]);
    const url = line.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0];
    if (!url) throw Error('Unexpected server greeting: ' + line);
    await test(url);
  } finally {
    lines.close();
    if (proc.pid && proc.exitCode === null && !proc.signalCode) {
      const exit = once(proc, 'exit');
      proc.kill();
      await exit;
    }
    fs.rmSync(cwd, { force: true, recursive: true });
  }
}

async function main() {
  const selected = packages.flatMap(p => ['-p', p]);
  if (!layer || layer === 'rust') {
    await check('Rust examples', () => run('cargo', ['test', '--locked', ...selected]));
    if (layer === 'rust') return;
  }
  if (!layer && !args.app) {
    await check('Test helpers', () => run(process.execPath, [
      '--test', 'crates/perk-test/runner/steps.test.cjs', 'examples/tests/paired.test.cjs',
    ]));
    if (!args.platform || args.platform === 'web') {
      await check('Gallery', () => run('cargo', ['test', '--locked', '-p', 'site', '--test', 'site']));
    }
  }
  const built = await check('Build', () => run('cargo', ['build', '--locked', '-p', 'perk-cli', ...selected]));
  for (const platform of platforms) {
    if (args.platform && args.platform !== platform) continue;
    if (platform === 'web') {
      if (layer === 'paired') continue;
      for (const pkg of packages) {
        await check(pkg + ' / web', async () => {
          if (!built) blocked('Build unavailable');
          await withServer(pkg, 0, url =>
            run(perk, ['test', '-p', pkg, '--url', url, '--timeout', '20000']));
        });
      }
      continue;
    }
    const variable = platform === 'ios' ? 'IOS_DEVICE' : 'ANDROID_SERIAL';
    const device = process.env[variable];
    const runOnDevice = (cmd, argv) => platform === 'ios' && args['resume-ios-driver']
      ? require('./ios-driver.cjs').withDriverRecovery(device, () => run(cmd, argv))
      : run(cmd, argv);
    const configs = new Map();
    const ready = await check(platform + ' tools', async () => {
      if (!device) blocked('Set ' + variable + ' to a disposable simulator or emulator ID');
      for (const pkg of packages) {
        const file = path.join('examples', pkg, 'perk.toml');
        const config = tools('smol-toml').parse(fs.readFileSync(file, 'utf8'));
        configs.set(pkg, { port: Number(new URL('http://' + config.server.addr).port), appId: config.native.id });
      }
      try {
        await run(process.env.MAESTRO_BIN || 'maestro', ['--version']);
        if (platform === 'android') await run('adb', ['-s', device, 'get-state']);
        else await run('xcrun', ['simctl', 'bootstatus', device, '-b']);
      } catch (error) {
        blocked(error.message);
      }
    });
    for (const pkg of packages) {
      const name = pkg + ' / ' + platform;
      const installed = built && ready && (args.installed || await check(name + ' install', () =>
        run(perk, ['native', 'run', platform, '--no-dev', '--device', device, '-p', pkg])));
      const options = ['-p', pkg, '--platform', platform, '--device', device, '--timeout', '30000'];
      const { port, appId } = configs.get(pkg) || {};
      if (layer !== 'paired') await check(name, async () => {
        if (!installed) blocked('Device or app unavailable');
        await withServer(pkg, port, () => runOnDevice(perk, ['test', ...options]));
      });
      if (layer !== 'ui' && advanced.has(pkg)) {
        for (let attempt = 1; attempt <= 2; ++attempt) {
          const key = pkg + '-' + platform + '-' + attempt;
          await check(name + ' + web / run ' + attempt, async () => {
            if (!installed) blocked('Device or app unavailable');
            const output = path.join(dir, key);
            fs.mkdirSync(output);
            await withServer(pkg, 0, url => require('./paired.cjs').paired({
              pkg, platform, device, appId, port, url, dir: output, run: runOnDevice,
            }));
          });
        }
      }
    }
  }
}
main().finally(() => {
  console.table(results.map(({ name, status }) => ({ name, status })));
  console.log('Results: ' + dir);
});
