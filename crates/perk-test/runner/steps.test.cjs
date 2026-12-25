const { test } = require('node:test');
const assert = require('node:assert/strict');
const { validate, convert, parse } = require('./steps.cjs');
const { execFileSync } = require('node:child_process');
const path = require('node:path');

test('distributed schema follows the vocabulary', () => {
  assert.deepEqual(
    JSON.parse(execFileSync(process.execPath, [path.join(__dirname, 'schema-source.cjs')])),
    require('./schema.json'),
  );
  assert.ok(validate(parse(path.join(__dirname, 'home.test.yaml'))));
});

test('reject malformed or ambiguous steps before launching a browser', () => {
  for (const steps of [
    [],
    [{ goto: '/', click: { button: 'Foo' } }],
    [{ fill: { label: 'Name' } }],
    [{ expect: { selector: '#foo', role: 'button', visible: true } }],
    [{ click: { name: 'test' } }],
    [{ expect: { selector: '#foo' } }],
    [{ expect: { visible: true } }],
    [{ click: { button: 'OK', extra: 2 } }],
    [{ screenshot: '../other.png' }],
    [{ unknown: true }],
  ]) {
    assert.equal(validate({ name: 'Bad', steps }), false, JSON.stringify(steps));
  }
});

test('conversion quotes test titles and every step', () => {
  const spec = {
    name: 'Test "\\n" ${value}',
    steps: [{ goto: '/' }, { click: { button: '"' } }, { expect: { heading: 'Done' } }],
  };
  assert.ok(validate(spec));
  const source = convert(spec);
  for (const step of spec.steps) assert.ok(source.includes('perk.step(' + JSON.stringify(step) + ')'));
  assert.ok(source.includes(JSON.stringify(spec.name)));
});

test('native scenarios use literal aliases and count only completed steps', () => {
  const native = require('./native.cjs');
  const spec = {
    name: 'Switch',
    native: { ios: { Increase: 'One more' } },
    steps: [{ goto: '/' }, { click: { button: 'Increase' } }, { expect: { text: 'OK.', visible: true } }],
  };
  assert.ok(validate(spec));
  const commands = require('yaml')
    .parseAllDocuments(native.flow(spec, 'dev.perk.demo', 'ios'))[1]
    .toJS();
  assert.equal(commands[1].tapOn.text, '^One more$');
  assert.equal(commands[2].assertVisible.text, '^OK\\.$');
  const steps = native.coverage(
    spec,
    commands.map((command, i) => ({
      command,
      metadata: { depth: 0, status: i === 2 ? 'FAILED' : 'COMPLETED' },
    })),
  );
  assert.deepEqual(
    steps.map((s) => s.hit),
    [true, true, false],
  );
  assert.equal(native.summary([{ steps }]).assertions.covered, 0);
});

test('fill can skip or bound native keypresses without shifting coverage', () => {
  const native = require('./native.cjs');
  const spec = { name: 'Name', steps: [
    { fill: { label: 'Name', value: 'Ada', nativeErase: 0 } },
    { fill: { label: 'Name', value: '', nativeErase: 3 } },
    { expect: { text: 'Ready' } },
  ] };
  assert.ok(validate(spec));
  const commands = require('yaml').parseAllDocuments(native.flow(spec, 'demo', 'android'))[1].toJS();
  assert.equal(commands.length, 5);
  assert.deepEqual(commands[1], { inputText: 'Ada' });
  assert.deepEqual(commands[3], { eraseText: 3 });
  const records = commands.map((command, i) => ({
    command, metadata: { depth: 0, status: i === 4 ? 'FAILED' : 'COMPLETED' },
  }));
  assert.deepEqual(native.coverage(spec, records).map(s => s.hit), [true, true, false]);
  spec.steps[0].fill.nativeErase = -1;
  assert.equal(validate(spec), false);
});

test('native assertions require ID and literal text on the same element', () => {
  const { flow } = require('./native.cjs');
  const spec = { name: 'Loan', steps: [{ expect: { testId: 'book.1', text: 'Taken.' } }] };
  assert.ok(validate(spec));
  for (const platform of ['ios', 'android']) {
    for (const timeout of [0, 5000]) {
      const [command] = require('yaml').parseAllDocuments(flow(spec, 'dev.perk.demo', platform, timeout))[1].toJS();
      const selector = command.assertVisible ?? command.extendedWaitUntil.visible;
      assert.deepEqual(selector, { id: '^book\\.1$', text: '^Taken\\.$' });
      assert.equal(new RegExp(selector.text).test('Available'), false);
      assert.equal(new RegExp(selector.text).test('Taken.'), true);
    }
  }
  spec.steps[0].expect.visible = false;
  assert.throws(() => flow(spec, 'dev.perk.demo', 'ios'), /hidden native element/);
});

test('line and branch report keeps each arm of a conditional', () => {
  const { lcov } = require('./reports.cjs');
  const items = [true, false].map((hit) => ({ file: 'page.perk', line: 4, kind: 'branches', hit }));
  assert.match(lcov(items), /DA:4,1\nBRDA:4,0,0,1\nBRDA:4,0,1,0/);
});

test('coverage thresholds and per-test handler assertions use execution evidence', () => {
  const coverage = require('./coverage.cjs');
  const fs = require('node:fs');
  const prev = process.env.PERK_RESULTS;
  const temp = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'perk-probes-'));
  try {
    process.env.PERK_RESULTS = temp;
    const point = { kind: 'handlers', label: 'onclick', file: 'src/routes/index.perk', line: 3, route: '/' };
    const manifest = path.join(temp, 'points.json');
    fs.writeFileSync(manifest, JSON.stringify({ a: point, b: { ...point, line: 8 } }));
    coverage.prepare(manifest);
    fs.writeFileSync(
      path.join(temp, 'coverage/tests/click.json'),
      JSON.stringify({
        hits: ['a'],
        handlers: [{ key: 'a', time: 4 }],
        assertions: [{ name: 'toHaveText', time: 7 }],
        name: 'interaction',
      }),
    );
    const data = coverage.report({ handlers: 51 });
    assert.deepEqual(data.failed, ['handlers']);
    assert.equal(data.totals.handlers.percent, 50);
    assert.equal(data.items[0].assertionObserved, true);
    assert.equal(data.items[1].hit, false);
    assert.deepEqual(coverage.report({ handlers: 50 }).failed, []);
    assert.ok(fs.existsSync(path.join(temp, 'coverage/index.html')));
    assert.ok(fs.existsSync(path.join(temp, 'coverage/lcov.info')));
  } finally {
    if (prev === undefined) delete process.env.PERK_RESULTS;
    else process.env.PERK_RESULTS = prev;
    fs.rmSync(temp, { recursive: true, force: true });
  }
});
