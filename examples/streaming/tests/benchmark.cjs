// Browser and proxy harness only. Run from the workspace root with playwright-core.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { mkdtempSync, writeFileSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const http = require("node:http");
const { chromium } = require("playwright-core");

async function listen(server) {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return server.address().port;
}

async function apache(dir, origin, root) {
  // Ask the OS for an unused loopback port. The child only serves this proxy.
  const probe = http.createServer();
  const port = await listen(probe);
  await new Promise(resolve => probe.close(resolve));
  const modules = process.env.HTTPD_MODULES || "/usr/libexec/apache2";
  const config = join(dir, "httpd.conf");
  writeFileSync(config, `ServerRoot "${dir}"
DefaultRuntimeDir "${dir}"
ServerName localhost
Listen 127.0.0.1:${port}
PidFile "${dir}/httpd.pid"
ErrorLog /dev/stderr
LoadModule mpm_event_module "${modules}/mod_mpm_event.so"
<IfModule !unixd_module>
LoadModule unixd_module "${modules}/mod_unixd.so"
</IfModule>
LoadModule authz_core_module "${modules}/mod_authz_core.so"
LoadModule proxy_module "${modules}/mod_proxy.so"
LoadModule proxy_http_module "${modules}/mod_proxy_http.so"
ProxyRequests Off
ProxyPreserveHost On
${root ? `DocumentRoot "${root}"
<Directory "${root}">
  Require all granted
</Directory>
<FilesMatch "[.]js$">
  ForceType text/javascript
</FilesMatch>
<FilesMatch "[.]html$">
  ForceType text/html
</FilesMatch>` : `ProxyPass "/" "${origin}/"`}
`);
  const child = spawn(process.env.HTTPD || "/usr/sbin/httpd", ["-X", "-f", config], { stdio: "inherit" });
  const url = "http://127.0.0.1:" + port;
  try {
    for (let i = 0; i < 100 && child.exitCode === null; i++) {
      try {
        const probe = await fetch(url + "/probe");
        await probe.text();
        return { url, child };
      } catch { await new Promise(resolve => setTimeout(resolve, 30)); }
    }
    throw Error("Could not start local Apache");
  } catch (error) { child.kill(); throw error; }
}

async function visit(browser, base, path, scripts) {
  const page = await browser.newPage({ javaScriptEnabled: scripts });
  page.setDefaultTimeout(5000);
  const responses = [];
  page.on("response", response => responses.push(response));
  const start = await page.goto(base + path, { waitUntil: "commit" });
  assert.equal(start.status(), 200);
  const complete = scripts || path !== "/client";
  const target = path === "/failure" ? "#fallback" : "#activity li:nth-child(3)";
  // Sample Chromium from the driver. No observer script is embedded in the page.
  const deadline = Date.now() + 5000;
  async function until(predicate) {
    while (Date.now() < deadline) {
      const time = await page.evaluate(predicate, target);
      if (time) return Math.round(time);
      await new Promise(resolve => setTimeout(resolve, 8));
    }
    throw Error("Paint timeout for " + path + " " + await page.content());
  }
  const quick = path === "/parallel" ? await until(() => document.querySelector("#quick")?.getBoundingClientRect().height && performance.now()) : null;
  const list = complete ? await until(selector => document.querySelector(selector)?.getBoundingClientRect().height && performance.now()) : null;
  await until(() => performance.getEntriesByName("first-contentful-paint").length);
  const heading = await page.evaluate(() => Math.round(performance.getEntriesByName("first-contentful-paint")[0].startTime));
  assert.equal(await page.textContent("#heading"), "Recent activity");
  assert.equal(await page.locator("#activity li").count(), complete && path !== "/failure" ? 3 : 0);
  if (path === "/failure") {
    assert.equal(await page.textContent("#fallback"), "Activity unavailable.");
    assert.doesNotMatch(await page.content(), /internal details/);
  }
  if (path === "/parallel") {
    await page.waitForLoadState("load");
    assert.equal(await page.textContent("#fallback"), "Activity unavailable.");
    assert.equal(await page.textContent("#quick"), "Ready");
    assert.equal(await page.locator("main #quick").count(), scripts ? 1 : 0);
    assert.equal(await page.locator("main #activity + #quick + #fallback").count(), scripts ? 1 : 0);
    assert.doesNotMatch(await page.content(), /internal details/);
  }
  const bytes = { document: 0, script: 0, fetch: 0 };
  for (const response of responses) {
    const kind = response.request().resourceType();
    bytes[kind] = (bytes[kind] || 0) + (await response.body()).length;
  }
  await page.close();
  return { heading, list, quick, requests: responses.length, ...bytes };
}

// Hold only the mover script until all fragments are visible. This exercises
// late custom-element upgrades without relying on network timing.
async function delivery(browser, base, mode) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  let release;
  const ready = new Promise(resolve => { release = resolve; });
  await page.route("**/_perk/assets/parallel.*.js", async route => {
    await ready;
    if (mode === "blocked") await route.abort();
    else await route.continue();
  });
  page.setDefaultTimeout(8000);
  try {
    await page.goto(base + "/parallel", {waitUntil: "domcontentloaded"});

    assert.equal(await page.locator("template[data-perk-slot]").count(), 3);
    assert.equal(await page.locator("body > [data-perk-chunk]").count(), 3);
    const quick = page.locator("#quick");
    assert.ok(await quick.isVisible());
    assert.equal(await page.locator("body > [data-perk-chunk]").first().textContent().then(t => t.trim()), "Ready");
    if (mode === "focus") await quick.focus();
    release();
    await page.waitForLoadState("load");
    if (mode === "blocked") {
      assert.equal(await page.locator("body > [data-perk-chunk]").count(), 3);
    } else {
      assert.equal(await page.locator("template[data-perk-slot], perk-arrived").count(), 0);
      assert.equal(await page.locator("main #activity, main #fallback").count(), 2);
      if (mode === "focus") assert.equal(await page.evaluate(() => document.activeElement.id), "quick");
      else assert.equal(await page.locator("main #activity + #quick + #fallback").count(), 1);
    }
    for (const id of ["quick", "activity", "fallback"]) {
      assert.equal(await page.locator("#" + id).count(), 1);
      assert.ok(await page.locator("#" + id).isVisible());
    }
    assert.deepEqual(errors, []);
    console.log("Parallel delivery passed", mode);
  } finally { release(); await page.close(); }
}

async function main() {
  const dir = mkdtempSync(join(tmpdir(), "perk-stream-"));
  const server = spawn("target/debug/streaming-demo", ["serve", "127.0.0.1:0"], { env: { PATH: "" } });
  let proxy, buffer, browser;
  try {
    const [message] = await once(server.stdout, "data");
    const origin = message.toString().trim().split(" ").pop();
    proxy = process.env.HTTPD === "off" ? { url: origin } : await apache(dir, origin);
    // Deliberately hold the complete Apache response before forwarding a byte.
    buffer = http.createServer(async (req, res) => {
      const reply = await fetch(proxy.url + req.url);
      const body = Buffer.from(await reply.arrayBuffer());
      res.writeHead(reply.status, { "content-type": reply.headers.get("content-type") });
      res.end(body);
    });
    const delayed = "http://127.0.0.1:" + await listen(buffer);
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    for (const mode of ["late", "blocked", "focus"]) await delivery(browser, proxy.url, mode);
    const bufferedParallel = await visit(browser, delayed, "/parallel", true);
    assert.equal(bufferedParallel.requests, 2);
    assert.ok(bufferedParallel.quick >= 450, "buffer must hold fast content until the slow resolver finishes");
    console.log("Buffered parallel", JSON.stringify(bufferedParallel));
    const runs = Number(process.env.RUNS || 3);
    for (const scripts of [true, false]) {
      for (const path of ["/buffered", "/client", "/streaming", "/failure", "/parallel", "/held"]) {
        const results = [];
        for (let i = 0; i < runs; i++) {
          results.push(await visit(browser, path === "/held" ? delayed : proxy.url, path === "/held" ? "/streaming" : path, scripts));
        }
        const median = key => results.map(r => r[key]).sort((a,b) => a-b)[Math.floor(runs / 2)];
        const summary = Object.fromEntries(Object.keys(results[0]).map(key => [key, median(key)]));
        console.log(scripts ? "JS" : "no JS", path, JSON.stringify(summary));
        if (path === "/parallel") {
          assert.ok(summary.quick < summary.list - 150);
          assert.equal(summary.requests, scripts ? 2 : 1);
          assert.equal(summary.script > 0, scripts);
        } else if (path !== "/client") {
          assert.equal(summary.requests, 1);
          assert.equal(summary.script, 0);
        }
        if (path === "/streaming") assert.ok(summary.heading < summary.list - 150, "proxy withheld initial HTML");
      }
    }
  } finally {
    await browser?.close();
    buffer?.close();
    proxy?.child?.kill();
    server.kill();
    rmSync(dir, { recursive: true, force: true });
  }
}
module.exports = { apache };
if (require.main === module) main().catch(error => { console.error(error); process.exitCode = 1; });
