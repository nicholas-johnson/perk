// Compare the real runtime's default and direct patch paths on identical SSR.
// Run from the repository root after cargo build -p test-pages.
const { chromium } = require("playwright-core");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { gzipSync } = require("node:zlib");
const assert = require("node:assert/strict");

const body = '<body><!--perk:field--><input id="field" title="0" value="example"><!--/perk:field--><!--perk:label-->0<!--/perk:label-->';
const iterations = 2000;
async function measure(browser, origin, runtime, direct) {
  const page = await browser.newPage();
  const cdp = await page.context().newCDPSession(page);
  const js = `import {start,state} from "${runtime}";
const s=state({n:0});
start(s,{events:[],ssr:{},handlers:{},blocks:{
field:{deps:["n"],${direct ? 'patch:e=>e.setAttribute("title",s.n),' : ''}render:(c,r)=>'<input id="field"'+r.attr("title",s.n)+' value="example">'},
label:{deps:["n"],${direct ? 'patch:e=>e.data=s.n,' : ''}render:(c,r)=>r.esc(s.n)}
}});
window.run=async count=>{for(let i=0;i<count;i++){s.n++;await Promise.resolve()}};`;
  await page.route(origin + "/fixture", route => route.fulfill({ contentType: "text/html", body: body + '<script type="module">' + js + '</script>' }));
  await page.goto(origin + "/fixture");
  await page.evaluate(async () => {
    const el = window.initial = document.querySelector("input");
    el.focus(); el.value = "user edit"; el.setSelectionRange(2, 5);
    await window.run(100);
  });
  await cdp.send("Performance.enable");
  await cdp.send("HeapProfiler.collectGarbage");
  await cdp.send("HeapProfiler.startSampling", { samplingInterval: 4096, includeObjectsCollectedByMajorGC: true, includeObjectsCollectedByMinorGC: true });
  const cpu = async () => (await cdp.send("Performance.getMetrics")).metrics.find(m => m.name === "TaskDuration").value;
  const before = await cpu();
  await page.evaluate(n => window.run(n), iterations);
  const ms = Math.round((await cpu() - before) * 1000);
  const { profile } = await cdp.send("HeapProfiler.stopSampling");
  const allocated = profile.samples.reduce((n,s) => n+s.size, 0);
  const result = await page.evaluate(() => {
    const el = document.activeElement;
    return [el === window.initial, el.value, el.selectionStart, el.selectionEnd, el.title, el.nextSibling.nextSibling.nextSibling.data];
  });
  assert.deepEqual(result, [true, "user edit", 2, 5, String(iterations+100), String(iterations+100)]);
  await page.close();
  return { ms, allocated, gzip: gzipSync(js).length };
}

(async () => {
  const server = spawn("target/debug/test-pages", ["127.0.0.1:0"], {env:{PATH:""}});
  let browser;
  try {
    const origin = (await once(server.stdout, "data"))[0].toString().trim().split(" ").pop();
    const html = await (await fetch(origin + "/counter")).text();
    const entry = await (await fetch(origin + html.match(/type="module" src="([^"]+)"/)[1])).text();
    const runtime = "/_perk/assets/" + entry.match(/(runtime\.\w+\.js)/)[1];
    const shared = gzipSync(await (await fetch(origin + runtime)).text()).length;
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    const samples = [[], []];
    for (let n = 0; n < 5; n++) for (const mode of [n%2, 1-n%2]) {
      samples[mode].push(await measure(browser, origin, runtime, mode));
    }
    for (const [mode, runs] of samples.entries()) {
      const median = key => runs.map(s => s[key]).sort((a,b) => a-b)[2];
      console.log(mode ? "direct" : "reconcile", {iterations, taskMs: median("ms"), sampledBytes: median("allocated"), gzip: shared + median("gzip"), focus: true});
    }
  } finally { await browser?.close(); server.kill(); }
})().catch(e => { console.error(e); process.exitCode=1; });
