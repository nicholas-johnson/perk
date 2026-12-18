// Run after cargo build -p test-pages. Both modes receive the same Rust HTML
// and runtime. The control removes only the generated direct update callbacks.
const { chromium } = require("playwright-core");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { gzipSync } = require("node:zlib");
const assert = require("node:assert/strict");

const iterations = 2000;
const gzip = text => gzipSync(text, {level: 6}).length;
async function measure(browser, url, entry, js, direct) {
  const page = await browser.newPage();
  try {
    await page.route(entry, route => route.fulfill({contentType: "text/javascript", body: js}));
    await page.goto(url);
    await page.evaluate(async () => {
      const input = window.initial = document.querySelector("#field");
      input.focus();
      input.value = "user edit";
      input.setSelectionRange(2, 5);
      await window.run(100);
    });
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Performance.enable");
    await cdp.send("HeapProfiler.collectGarbage");
    await cdp.send("HeapProfiler.startSampling", {
      samplingInterval: 4096,
      includeObjectsCollectedByMajorGC: true,
      includeObjectsCollectedByMinorGC: true,
    });
    const cpu = async () => (await cdp.send("Performance.getMetrics")).metrics.find(m => m.name === "TaskDuration").value;
    const before = await cpu();
    await page.evaluate(n => window.run(n), iterations);
    const ms = Math.round((await cpu() - before) * 1000);
    const {profile} = await cdp.send("HeapProfiler.stopSampling");
    const allocated = profile.samples.reduce((n, s) => n + s.size, 0);
    const result = await page.evaluate(() => {
      const el = document.activeElement;
      return [el === window.initial, el.value, el.selectionStart, el.selectionEnd, el.title, document.querySelector("#label").textContent];
    });
    assert.deepEqual(result, [true, "user edit", 2, 5, String(iterations+100), String(iterations+100)]);
    // Prove that the optimized route actually bypasses HTML reconciliation.
    // Install the counter after sampling so it cannot bias the comparison.
    const templates = await page.evaluate(async () => {
      const create = document.createElement.bind(document);
      let count = 0;
      document.createElement = (name, ...args) => {
        if (name === "template") count++;
        return create(name, ...args);
      };
      await window.run(1);
      return count;
    });
    assert.equal(templates, direct ? 0 : 2);
    return {ms, allocated};
  } finally { await page.close(); }
}

async function read(url) {
  const response = await fetch(url);
  assert.ok(response.ok, String(url));
  return response.text();
}

(async () => {
  const server = spawn("target/debug/test-pages", ["127.0.0.1:0"], {env:{PATH:""}});
  let browser;
  try {
    const origin = (await once(server.stdout, "data"))[0].toString().trim().split(" ").pop();
    const url = origin + "/patch";
    const html = await read(url);
    const entry = origin + html.match(/type="module" src="([^"]+)"/)[1];
    const code = await read(entry);
    const imports = [...code.matchAll(/from "(\.\/[^"]+\.js)"/g)];
    assert.ok(imports.length);
    const modules = await Promise.all(imports.map(m => read(new URL(m[1], entry))));
    const shared = modules.reduce((sum, source) => sum + gzip(source), 0);
    const callbacks = /patch:[^\n]*?, render:/g;
    assert.equal(code.match(callbacks)?.length, 2, "expected a generated text and attribute patch");
    const control = code.replace(callbacks, "render:");
    const entries = [control, code];
    browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
    const samples = [[], []];
    for (let n = 0; n < 5; n++) for (const mode of [n%2, 1-n%2]) {
      samples[mode].push(await measure(browser, url, entry, entries[mode], mode));
    }
    for (const [mode, runs] of samples.entries()) {
      const median = key => runs.map(s => s[key]).sort((a,b) => a-b)[2];
      console.log(mode ? "direct" : "reconcile", {iterations, taskMs: median("ms"), sampledBytes: median("allocated"), gzip: shared + gzip(entries[mode]), focus: true});
    }
  } finally { await browser?.close(); server.kill(); }
})().catch(e => { console.error(e); process.exitCode=1; });
