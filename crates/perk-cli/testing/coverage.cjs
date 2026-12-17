const path = require('node:path');
const fs = require('node:fs');
const directory = () => path.join(process.env.PERK_RESULTS, 'coverage');
const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));

function events() {
  const file = process.env.PERK_TEST_EVENTS;
  return file
    ? fs
        .readFileSync(file, 'utf8')
        .split('\n')
        .slice(0, -1)
        .map((s) => JSON.parse(s))
    : [];
}
async function collect(context) {
  const offset = events().length;
  const hits = new Set(),
    handlers = [];
  // Install before the first document. Keep server hits even if a handler
  // replaces its original branch before the test finishes.
  await context.exposeBinding('__perkHit', (_, key) => {
    if (typeof key === 'string') {
      hits.add(key);
      if (key.includes(':handlers:')) handlers.push({ key, time: Date.now() });
    }
  });
  const pending = [];
  context.on('response', (res) => {
    if (res.request().resourceType() !== 'document') return;
    pending.push(
      res
        .text()
        .then((text) => {
          for (const match of text.matchAll(/<!--pt:([\w:.]+)-->/g)) hits.add(match[1]);
        })
        .catch(() => {}),
    );
  });
  return async (info) => {
    await Promise.all(pending);
    const yaml = info.file.match(/generated\/(tests\/.*\.ya?ml)\.spec\.js$/);
    const record = {
      handlers,
      name: info.title,
      file: yaml?.[1] ?? path.relative(process.cwd(), info.file),
      hits: [...hits],
      events: events().slice(offset),
    };
    fs.writeFileSync(path.join(directory(), 'tests', info.testId + '.json'), JSON.stringify(record));
  };
}
function prepare(manifest) {
  const dir = directory();
  const points = read(manifest);
  for (const [id, p] of Object.entries(points)) {
    if (p.kind !== 'sources') continue;
    delete points[id];
    points['sources:' + p.label] = { ...p, route: '*' };
  }
  fs.rmSync(path.join(dir, 'tests'), { recursive: true, force: true });
  fs.mkdirSync(path.join(dir, 'tests'), { recursive: true });
  fs.writeFileSync(path.join(dir, 'points.json'), JSON.stringify(points));
}
function report(thresholds = {}) {
  const dir = directory();
  const points = read(path.join(dir, 'points.json'));
  const tests = fs.readdirSync(path.join(dir, 'tests')).map((f) => read(path.join(dir, 'tests', f)));
  for (const [kind, label] of events())
    if (kind === 'registered') {
      points['actions:' + label] = { kind: 'actions', route: label, label, file: 'server', line: 0 };
    }
  for (const t of tests)
    for (const [kind, label] of t.events ?? []) {
      const id = kind + ':' + label;
      if (Object.hasOwn(points, id) && !t.hits.includes(id)) t.hits.push(id);
    }
  const covered = new Set(tests.flatMap((t) => t.hits));
  const totals = {},
    items = [];
  for (const [id, point] of Object.entries(points)) {
    const group = (totals[point.kind] ??= { covered: 0, total: 0 });
    group.total++;
    const hit = covered.has(id);
    if (hit) group.covered++;
    const item = { id, ...point, hit };
    if (point.kind === 'handlers')
      item.assertionObserved = tests.some((t) =>
        t.handlers?.some(
          (h, i) =>
            h.key === id &&
            t.assertions?.some((a) => a.time >= h.time && a.time < (t.handlers[i + 1]?.time ?? Infinity)),
        ),
      );
    items.push(item);
  }
  for (const t of Object.values(totals)) t.percent = (100 * t.covered) / t.total;
  const failed = Object.keys(thresholds).filter(
    (k) =>
      k !== 'enabled' &&
      (!Object.hasOwn(totals, k) ||
        totals[k].percent < thresholds[k] ||
        thresholds[k] < 0 ||
        thresholds[k] > 100),
  );
  const data = { totals, items, tests, failed };
  fs.writeFileSync(path.join(dir, 'report.json'), JSON.stringify(data, null, 2));
  const reports = require('./reports.cjs');
  reports.html(dir, data);
  fs.writeFileSync(path.join(dir, 'lcov.info'), reports.lcov(items));
  return data;
}
function format(data) {
  return Object.entries(data.totals)
    .map(([kind, t]) => kind + ' ' + t.covered + '/' + t.total + ' (' + t.percent.toFixed(1) + '%)')
    .join('\n');
}
function latest() {
  return read(path.join(directory(), 'report.json'));
}
function show(opts) {
  const report = latest();
  if (opts.changed) {
    report.items = require('./reports.cjs').changed(report.items, opts.changed);
    report.totals = {};
    for (const item of report.items) {
      const t = (report.totals[item.kind] ??= { total: 0, covered: 0 });
      t.total++;
      if (item.hit) t.covered++;
      t.percent = (100 * t.covered) / t.total;
    }
  }
  if (opts.baseline) {
    const previous = read(opts.baseline);
    report.delta = {};
    for (const [name, t] of Object.entries(report.totals)) {
      if (previous.totals[name]) report.delta[name] = t.percent - previous.totals[name].percent;
    }
    if (!opts.json) console.log('Change in percentage points', report.delta);
  }
  const missed = report.items.filter((p) => !p.hit);
  if (opts.json) console.log(JSON.stringify(opts.uncovered ? missed : report));
  else {
    if (!opts.uncovered) console.log(format(report));
    for (const p of missed) console.log('Missed ' + p.file + ':' + p.line + ' ' + p.kind + ' ' + p.label);
  }
  if (opts.open)
    require('node:child_process').execFileSync(process.platform === 'darwin' ? 'open' : 'xdg-open', [
      path.join(directory(), 'index.html'),
    ]);
}
module.exports = { events, collect, prepare, report, show, latest, format };
