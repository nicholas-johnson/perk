// Run from the workspace root with playwright-core. Node drives Chromium only.
const { chromium } = require("playwright-core");
const { spawn, execFileSync } = require("node:child_process");
const { once } = require("node:events");
const { mkdtempSync, readFileSync, writeFileSync, rmSync } = require("node:fs");
const { join } = require("node:path");
const { tmpdir } = require("node:os");
const assert = require("node:assert/strict");
const { apache } = require("../../streaming/tests/benchmark.cjs");
const bin = process.env.BIN || "target/debug";
const clean = { env: { PATH: "" } };

async function serve(name, test) {
  const dir = mkdtempSync(join(tmpdir(),"perk-deploy-"));
  const child = spawn(join(bin, name), ["serve", "127.0.0.1:0"], clean);
  let proxy;
  try {
    const origin = (await once(child.stdout,"data"))[0].toString().trim().split(" ").pop();
    proxy = await apache(dir, origin);
    await test(proxy.url);
  } finally {
    proxy?.child.kill(); child.kill(); rmSync(dir,{recursive:true,force:true});
  }
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  const dir = mkdtempSync(join(tmpdir(),"perk-static-"));
  try {
    execFileSync(join(bin, "hello"), ["build", dir], clean);
    const html = readFileSync(join(dir,"index.html"),"utf8");
    assert.doesNotMatch(html,/register\.|perk-sw/);
    const assets = [...html.matchAll(/(?:href|src)="(\/_perk\/assets\/[^"]+)"/g)];
    assert.ok(assets.length >= 2);
    for (const [,asset] of assets) assert.ok(readFileSync(join(dir,asset)).length);
    console.log("Static export and default registration policy passed");
    const docs = join(dir, "docs");
    execFileSync(join(bin, "architecture-demo"), ["build", docs], clean);
    const staticConfig = mkdtempSync(join(tmpdir(),"perk-httpd-"));
    const proxy = await apache(staticConfig, null, dir);
    try {
      const page = await (await browser.newContext()).newPage();
      await page.goto(proxy.url + "/docs/404.html");
      await page.waitForFunction(() => !!navigator.serviceWorker.controller, null, {timeout:10000});
      assert.equal(await page.evaluate(() => navigator.serviceWorker.controller.scriptURL), proxy.url + "/docs/perk-sw.js");
      const oldCache = await page.evaluate(async () => (await caches.keys())[0]);
      const worker = join(docs, "perk-sw.js");
      const old = readFileSync(worker,"utf8");
      await page.evaluate(() => window.addEventListener("perk:update", () => window.updated = true));
      writeFileSync(worker, old.replace(/const version = "[a-f0-9]+"/, 'const version = "next"'));
      await page.evaluate(async () => (await navigator.serviceWorker.ready).update());
      await page.waitForFunction(() => window.updated, null, {timeout:10000});
      assert.ok((await page.evaluate(() => caches.keys())).includes(oldCache));
      const ctx = page.context();
      const next = await ctx.newPage();
      await page.close();
      await next.goto(proxy.url + "/docs/404.html");
      await next.waitForFunction(async () => {
        const names = await caches.keys();
        return names.length === 1 && names[0].endsWith(":next");
      }, null, {timeout:10000});
      await ctx.close();
      console.log("Static subdirectory scope, waiting update and old cache cleanup passed");
    } finally { proxy.child.kill(); rmSync(staticConfig, {recursive:true,force:true}); }
    await serve("account-demo", async origin => {
      const page = await browser.newPage({javaScriptEnabled:false});
      const res = await page.goto(origin + "/login");
      assert.equal(res.status(),200);
      const post = page.waitForResponse(r => r.request().method()==="POST");
      await page.getByRole("button",{name:"Sign in"}).click();
      assert.equal((await post).status(),303);
      await page.waitForURL(origin+"/account");
      assert.match(await page.content(),/Alice Liddell/);
      assert.equal((await page.goto(origin+"/missing")).status(),404);
      await page.close();
      console.log("Compiled Rust behind Apache, plain form redirect and 404 passed");
    });
    await serve("architecture-demo", async origin => {
      const page = await browser.newPage();
      page.on("pageerror", console.error);

      await page.goto(origin+"/");
      await page.getByText("Page 1 of 25 (books, maps)").waitFor();
      await page.getByText("Next").click();
      await page.getByText("Page 2 of 25 (books, maps)").waitFor();
      await page.waitForFunction(() => !!navigator.serviceWorker.controller, null, {timeout:10000});
      await page.evaluate(() => window.sameDocument = true);
      await page.getByText("Server results").click();
      await page.getByText("Page 3 of 15 (one, two, three)").waitFor();
      assert.equal(await page.evaluate(() => window.sameDocument), true);
      assert.match((await fetch(origin + "/perk-sw.js")).headers.get("cache-control"),/no-cache/);
      const urls = await page.evaluate(async () => {
        for (const path of ["/server", "/api/status", "/__data.json?__only=results"]) {
          if (!(await fetch(path)).ok) throw Error(path);
        }
        await fetch("/api/status",{method:"POST"});
        const keys = await caches.keys();
        if (keys.length !== 1) throw Error(keys);
        return (await (await caches.open(keys[0])).keys()).map(r=>r.url);
      });
      assert.ok(urls.length >= 3);
      for (const url of urls) {
        assert.ok(url.startsWith(origin+"/_perk/assets/") && !url.includes("?"));
        assert.match((await fetch(url)).headers.get("cache-control"),/immutable/);
      }
      await page.context().setOffline(true);
      const offline = await page.evaluate(async paths => Promise.all(paths.map(u=>fetch(u).then(r=>r.ok,()=>false))),[urls[0], urls[0]+"?private=1", "/server", "/api/status", "/__data.json"]);
      assert.deepEqual(offline,[true,false,false,false,false]);
      await page.close();
      console.log("Structured browser arguments, immutable assets and worker allowlist passed",urls.length);
    });
  } finally { await browser.close(); rmSync(dir,{recursive:true,force:true}); }
})().catch(error=>{console.error(error); process.exitCode=1});
