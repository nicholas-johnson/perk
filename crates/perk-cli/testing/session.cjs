const fs = require('node:fs');
const YAML = require('yaml');
const { execute, validate, convert } = require('./steps.cjs');

function create(settings, getUrl) {
  let browser,
    page,
    origin,
    history = [],
    recording = false;
  const network = [],
    messages = [],
    trace = [];
  let manifest = {};
  const push = (list, value) => {
    if (list.length >= 200) list.shift();
    list.push(value);
  };
  async function open() {
    if (page) return page;
    origin ??= new URL(await getUrl()).origin;
    browser ??= await require('playwright')[settings.browser ?? 'chromium'].launch({
      headless: settings.headless ?? true,
    });
    page = await browser.newPage({ baseURL: origin, javaScriptEnabled: settings.javaScriptEnabled ?? true });
    if (process.env.PERK_TEST_MANIFEST)
      manifest = JSON.parse(fs.readFileSync(process.env.PERK_TEST_MANIFEST, 'utf8'));
    await page.exposeFunction('__perkHit', (id) => {
      if (Object.hasOwn(manifest, id)) push(trace, { id, ...manifest[id] });
    });
    page.setDefaultTimeout(settings.timeout ?? 5000);
    page.on('pageerror', (e) => push(messages, { type: 'error', text: e.message }));
    page.on('console', (m) => push(messages, { type: m.type(), text: m.text() }));
    page.on('response', (r) =>
      push(network, { url: r.url(), method: r.request().method(), status: r.status() }),
    );
    return page;
  }
  async function step(action) {
    if (!validate({ name: 'step', steps: [action] }))
      throw Error('Invalid step: ' + JSON.stringify(validate.errors.slice(0, 2)));
    if (action.screenshot) throw Error('Use the screenshot tool in interactive mode');
    const p = await open();
    if (action.goto && new URL(action.goto, origin).origin !== origin) throw Error('Expected an app URL');
    await execute(p, action);
    if (recording) history.push(action);
  }
  async function snapshot() {
    return (await open()).locator('body').ariaSnapshot();
  }
  async function record() {
    history = [];
    recording = true;
    if (page && page.url().startsWith(origin + '/')) history.push({ goto: page.url().slice(origin.length) });
    return 'Recording';
  }
  function save(name, format = 'yaml') {
    if (!/^[A-Za-z0-9_-]+$/.test(name) || !['yaml', 'typescript'].includes(format))
      throw Error('Invalid filename or format');
    const spec = { name, steps: history };
    if (!recording || !validate(spec)) throw Error('Record at least one step first');
    fs.mkdirSync('tests/browser', { recursive: true });
    const file = 'tests/browser/' + name + (format === 'yaml' ? '.test.yaml' : '.spec.ts');
    fs.writeFileSync(file, format === 'yaml' ? YAML.stringify(spec) : convert(spec), { flag: 'wx' });
    recording = false;
    return file;
  }
  async function components() {
    const tree = await (
      await open()
    ).evaluate(() => {
      const stack = [[]],
        nodes = document.createTreeWalker(document, NodeFilter.SHOW_COMMENT);
      while (nodes.nextNode()) {
        const value = nodes.currentNode.data;
        if (value.startsWith('pt:') && value.includes(':components:')) {
          const entry = { id: value.slice(3), children: [] };
          stack.at(-1).push(entry);
          stack.push(entry.children);
        } else if (value === '/pt-component' && stack.length > 1) stack.pop();
      }
      return stack[0];
    });
    const describe = (list) =>
      list.map(({ id, children }) => ({ id, file: manifest[id]?.file, children: describe(children) }));
    return describe(tree);
  }
  async function source(target) {
    const p = await open();
    const attr = await require('./steps.cjs').locator(p, target).getAttribute('data-perk-probes');
    return (attr || '')
      .split(' ')
      .filter((id) => Object.hasOwn(manifest, id))
      .map((id) => manifest[id]);
  }
  return {
    step,
    snapshot,
    open,
    network,
    messages,
    record,
    save,
    components,
    trace,
    source,
    get recording() {
      return recording;
    },
    get javaScriptEnabled() {
      return settings.javaScriptEnabled ?? true;
    },
    get manifest() {
      return Object.values(manifest);
    },
    get steps() {
      return history;
    },
    async reset(javaScriptEnabled) {
      if (javaScriptEnabled !== undefined) settings.javaScriptEnabled = javaScriptEnabled;
      await page?.context().close();
      page = undefined;
      history = [];
      recording = false;
      trace.length = network.length = messages.length = 0;
      return open();
    },
    async close() {
      await browser?.close();
      page = browser = undefined;
    },
  };
}
module.exports = { create };
