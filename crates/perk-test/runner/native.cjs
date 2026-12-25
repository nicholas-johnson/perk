// Translate portable Perk steps to a Maestro flow for an installed app.
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const YAML = require('yaml');
const { parse } = require('./steps.cjs');

function literal(value) {
  if (typeof value !== 'string' || value.includes('${')) throw Error('Expected a literal accessible name');
  return '^' + value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '$';
}
function flow(spec, appId, platform, timeout) {
  const commands = [];
  if (spec.mock || spec.fixtures) throw Error('Browser fixtures are unavailable for native flows');
  for (const step of spec.steps) {
    const [[op, t]] = Object.entries(step);
    if (op === 'goto' && t === '/') {
      commands.push({ launchApp: { appId, stopApp: true } });
      continue;
    }
    if (op === 'press' && typeof t === 'string') {
      commands.push({ pressKey: t });
      continue;
    }
    if (!['click', 'fill', 'expect'].includes(op))
      throw Error('Unsupported native step ' + JSON.stringify(step));
    const name = t.name ?? t.button ?? t.heading ?? t.label ?? t.link ?? t.placeholder ?? t.text;
    const override = spec.native?.[platform];
    const selector = t.testId
      ? { id: literal(t.testId) }
      : { text: literal(override && Object.hasOwn(override, name) ? override[name] : name) };
    // A test ID locates the element. Text is an additional assertion on it.
    if (op === 'expect' && t.testId && t.text) {
      if (t.visible === false) throw Error('Cannot assert text on a hidden native element');
      selector.text = literal(t.text);
    }
    if (
      t.selector ||
      t.accessibleName ||
      t.count !== undefined ||
      t.focused !== undefined ||
      t.checked !== undefined ||
      t.level !== undefined ||
      (op === 'expect' && (t.value !== undefined || (t.text && t.text !== name)))
    )
      throw Error('Use an accessible name or testId for native steps');
    if (op === 'expect') {
      if (t.disabled !== undefined) selector.enabled = !t.disabled;
      if (t.enabled !== undefined) selector.enabled = t.enabled;
      if (timeout)
        commands.push({
          extendedWaitUntil: { [t.visible === false ? 'notVisible' : 'visible']: selector, timeout },
        });
      else commands.push({ [t.visible === false ? 'assertNotVisible' : 'assertVisible']: selector });
    } else {
      commands.push({ tapOn: selector });
      if (op === 'fill') {
        if (t.value.includes('${')) throw Error('Native input must be literal');
        // A fresh field needs no backspaces. On an emulator a thousand
        // keypresses can take longer than the rest of the flow combined.
        if (t.nativeErase !== 0) commands.push({ eraseText: t.nativeErase ?? 1000 });
        if (t.value) commands.push({ inputText: t.value });
      }
    }
  }
  return YAML.stringify({ appId, name: spec.name }) + '---\n' + YAML.stringify(commands);
}

function coverage(spec, commands) {
  // Maestro includes setup records that are not user steps.
  const records = commands.filter(
    (c) =>
      c.metadata.depth === 0 && !c.command.defineVariablesCommand && !c.command.applyConfigurationCommand,
  );
  let cursor = 0;
  const steps = spec.steps.map((step, i) => {
    const op = Object.keys(step)[0];
    const length = op === 'fill'
      ? 1 + Number(step.fill.nativeErase !== 0) + Number(Boolean(step.fill.value))
      : 1;
    const group = records.slice(cursor, cursor + length);
    cursor += length;
    const kind = op === 'goto' ? 'routes' : op === 'expect' ? 'assertions' : 'interactions';
    return {
      step: i + 1,
      kind,
      op,
      hit: group.length === length && group.every((c) => c.metadata.status === 'COMPLETED'),
    };
  });
  return steps;
}
function summary(results) {
  const totals = {};
  for (const { steps } of results)
    for (const { kind, hit } of steps ?? []) {
      const t = (totals[kind] ??= { total: 0, covered: 0 });
      t.total++;
      if (hit) t.covered++;
      t.percent = (100 * t.covered) / t.total;
    }
  return totals;
}
function show(opts) {
  const data = JSON.parse(
    fs.readFileSync(path.join(process.env.PERK_RESULTS, opts.platform, 'report.json'), 'utf8'),
  );
  if (opts.uncovered) {
    console.log(
      JSON.stringify(
        data.results.flatMap((r) => r.steps.filter((s) => !s.hit).map((s) => ({ ...s, file: r.file }))),
      ),
    );
  } else console.log(opts.json ? JSON.stringify(data) : require('./coverage.cjs').format(data));
}
function run(opts, appId) {
  if (!appId) throw Error('Set native.id in perk.toml');
  if (!opts.device) throw Error('Choose the simulator UDID or emulator serial with --device');
  const dir = path.join(process.env.PERK_RESULTS, opts.platform);
  fs.mkdirSync(dir, { recursive: true });
  const results = [];
  const runDir = fs.mkdtempSync(path.join(dir, 'run-'));
  for (const root of ['tests/shared', 'tests/native']) {
    if (!fs.existsSync(root)) continue;
    for (const file of fs.readdirSync(root, { recursive: true }).sort()) {
      if (!/\.test\.ya?ml$/.test(file)) continue;
      const spec = parse(path.join(root, file));
      if (opts.filter && !new RegExp(opts.filter).test(spec.name)) continue;
      const target = path.join(dir, root, file);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, flow(spec, appId, opts.platform, opts.timeout));
      if (opts.list) {
        results.push({ name: spec.name, file });
        continue;
      }
      const artifacts = path.join(runDir, String(results.length));
      fs.mkdirSync(artifacts);
      const result = spawnSync(
        process.env.MAESTRO_BIN || 'maestro',
        [
          '--device',
          opts.device,
          '--platform',
          opts.platform,
          'test',
          target,
          '--test-output-dir',
          artifacts,
        ],
        {
          encoding: 'utf8',
          env: { ...process.env, MAESTRO_CLI_NO_ANALYTICS: '1' },
          stdio: opts.json ? 'pipe' : 'inherit',
        },
      );
      if (result.error) throw result.error;
      const log = fs
        .readdirSync(artifacts, { recursive: true })
        .find((f) => path.basename(f) === 'commands.json');
      const records = log ? JSON.parse(fs.readFileSync(path.join(artifacts, log), 'utf8')) : [];
      const steps = coverage(spec, records);
      results.push({
        name: spec.name,
        file,
        artifacts,
        steps,
        passed: result.status === 0,
        output: result.stdout,
        errors: result.stderr,
      });
    }
  }
  if (!results.length) throw Error('No matching tests in tests/shared or tests/native');
  const report = { platform: opts.platform, results, totals: summary(results) };
  if (!opts.list) fs.writeFileSync(path.join(dir, 'report.json'), JSON.stringify(report, null, 2));
  if (opts.json || opts.list) console.log(JSON.stringify(report));
  return results.some((r) => r.passed === false) ? 1 : 0;
}
module.exports = { flow, run, coverage, summary, show };
