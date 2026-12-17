const { chromium } = require('playwright');
const fs = require('node:fs');
const path = require('node:path');
const YAML = require('yaml');
const { parse } = require('./steps.cjs');

// Only the trusted, local control page gets a binding. The app runs in a
// different browser. Preview pixels never bring app scripts into the inspector.
async function launch(session, { headless = false, record = false, run } = {}) {
  const browser = await chromium.launch({ headless });
  const ui = await browser.newPage({ viewport: { width: 1400, height: 880 } });
  let app = await session.open();
  await app.setViewportSize({ width: 900, height: 760 });
  await session.step({ goto: '/' });
  if (record) await session.record();
  const files = ['tests/browser', 'tests/shared'].flatMap((dir) =>
    fs.existsSync(dir)
      ? fs
          .readdirSync(dir, { recursive: true })
          .filter((f) => /\.test\.ya?ml$/.test(f))
          .map((f) => path.join(dir, f))
      : [],
  );
  let overlay = false;
  let pending = Promise.resolve();
  await ui.exposeBinding('control', ({ frame }, op, data) => {
    if (frame !== ui.mainFrame() || frame.url() !== 'about:blank') throw Error('Unexpected control frame');
    const task = pending.then(async () => {
      let result;
      switch (op) {
        case 'init':
          result = files;
          break;
        case 'load':
          if (!files.includes(data)) throw Error('Unknown test');
          const spec = parse(data);
          const view = app.viewportSize();
          app = await session.reset();
          await app.setViewportSize(view);
          await session.step({ goto: '/' });
          await require('./fixtures.cjs').fixtures(app, app.url()).setup(spec);
          result = spec.steps;
          break;
        case 'javascript': {
          const current = app.url();
          const viewport = app.viewportSize();
          app = await session.reset(data);
          await app.setViewportSize(viewport);
          await session.step({ goto: current });
          break;
        }
        case 'mock': {
          if (!data.path || (!data.delay && !data.status)) throw Error('Enter a path and a delay or status');
          if (data.status && (data.status < 100 || data.status > 599)) throw Error('Invalid HTTP status');
          const mock = data.status ? { status: data.status, delay: data.delay } : { delay: data.delay };
          await require('./fixtures.cjs').fixtures(app, app.url()).mockRequest(data.path, mock);
          break;
        }
        case 'unmock':
          await app.unrouteAll({ behavior: 'wait' });
          break;
        case 'overlay':
          overlay = data;
          break;
        case 'run':
          result = await run(data);
          break;
        case 'step':
          await session.step(typeof data === 'string' ? YAML.parse(data) : data);
          break;
        case 'record':
          await session.record();
          break;
        case 'save':
          result = session.save(data.name, data.format);
          if (result.endsWith('.yaml')) files.push(result);
          break;
        case 'resize':
          await app.setViewportSize(data);
          break;
        case 'scroll':
          await app.mouse.wheel(0, data);
          break;
        case 'pick':
          result = await app.evaluate(({ x, y }) => {
            const raw = document.elementFromPoint(x, y);
            const el = raw?.closest('button,a,input,select,textarea,[role],[data-testid]') || raw;
            if (!el) throw Error('No element here');
            const text = el.innerText?.trim();
            const label = el.labels?.[0]?.innerText.trim();
            const name = el.getAttribute('aria-label') || text;
            let locator;
            if (el.dataset.testid) locator = { testId: el.dataset.testid };
            else if (el.tagName === 'BUTTON' && name) locator = { button: name };
            else if (el.tagName === 'A' && name) locator = { link: name };
            else if (label) locator = { label };
            else if (el.id) locator = { selector: '#' + CSS.escape(el.id) };
            else if (text) locator = { text };
            else throw Error('Use a selector in the step editor');
            return { locator, text, value: el.value, tag: el.tagName };
          }, data);
          result.source = await session.source(result.locator).catch(() => []);
          break;
      }
      const state = await app.evaluate(() =>
        globalThis.__perkState ? JSON.parse(JSON.stringify(globalThis.__perkState)) : null,
      );
      const calls = require('./coverage.cjs').events();
      let coverage,
        items = [];
      try {
        ({ totals: coverage, items } = require('./coverage.cjs').latest());
      } catch {}
      const components = await session.components();
      const outlines = overlay
        ? await app.evaluate(
            (covered) =>
              Array.from(document.querySelectorAll('[data-perk-probes]'), (el) => {
                const ids = el.dataset.perkProbes.split(' ');
                const hits = ids.filter((id) => covered.includes(id)).length;
                const { x, y, width, height } = el.getBoundingClientRect();
                return {
                  x,
                  y,
                  width,
                  height,
                  color: hits === ids.length ? '#159462' : hits ? '#d68b09' : '#d43c32',
                };
              }),
            items.filter((p) => p.hit).map((p) => p.id),
          )
        : [];
      return {
        state,
        calls,
        components,
        outlines,
        trace: session.trace,
        coverage,
        result,
        steps: session.steps,
        recording: session.recording,
        js: session.javaScriptEnabled,
        tree: await session.snapshot(),
        url: app.url(),
        image: (await app.screenshot()).toString('base64'),
        network: session.network,
        console: session.messages,
      };
    });
    pending = task.catch(() => {});
    return task;
  });
  await ui.setContent(fs.readFileSync(path.join(__dirname, 'harness.html'), 'utf8'));
  await ui.waitForSelector('#preview[src], #status.error');
  if (await ui.locator('#status.error').count()) {
    const message = await ui.innerText('#status');
    await browser.close();
    throw Error(message);
  }
  return { browser, ui };
}
async function show(session, options) {
  let handle;
  try {
    handle = await launch(session, options);
    await new Promise((resolve) => handle.ui.once('close', resolve));
  } finally {
    await handle?.browser.close();
    await session.close();
  }
}
module.exports = { launch, show };
