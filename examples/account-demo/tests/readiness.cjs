// Run from the workspace root. The Rust server gets only a disposable session directory.
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { once } = require("node:events");
const { mkdtempSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const http = require("node:http");
const { apache, listen } = require("../../streaming/tests/apache.cjs");

async function main() {
  const dir = mkdtempSync(join(tmpdir(), "perk-accounts-"));
  let mode = "ok", name = "Alice", writes = 0, cancelled = 0, app, proxy;
  const upstream = http.createServer(async (req, res) => {
    const reply = (status, data) => res.writeHead(status, {"content-type": "application/json"}).end(JSON.stringify(data));
    if (req.headers.cookie || req.headers.authorization) return reply(403, "unexpected credentials");
    if (req.url === "/accounts/alice/activity") return reply(200, [{accountId: "alice", description: "Signed in"}]);
    if (req.url !== "/accounts/alice") return reply(404, {});
    if (req.method === "PATCH") {
      writes++;
      let body = "";
      for await (const part of req) body += part;
      name = JSON.parse(body).displayName;
      return reply(200, {});
    }
    const record = {id: "alice", displayName: name, email: "private@example.invalid"};
    if (mode === "wrong") return reply(200, {...record, id: "bob"});
    if (mode === "large") return reply(200, {...record, email: "x".repeat(65536)});
    if (mode === "broken") return res.end("{");
    if (mode === "error") return reply(503, "private upstream detail");
    const timer = setTimeout(() => reply(200, record), mode === "timeout" ? 3000 : 20);
    res.on("close", () => {
      clearTimeout(timer);
      if (!res.writableFinished) cancelled++;
    });
  });
  try {
    const port = await listen(upstream);
    app = spawn(resolve(process.argv[2] || "target/release/account-demo"), ["serve", "127.0.0.1:0"], {
      cwd: dir, env: {PATH: "", DEMO_ACCOUNTS_ADDR: "127.0.0.1:" + port}, stdio: ["ignore", "pipe", "ignore"]
    });
    const [line] = await Promise.race([once(app.stdout, "data"), once(app, "exit").then(() => { throw Error("server exited"); })]);
    const origin = line.toString().trim().split(" ").pop();
    proxy = process.env.HTTPD === "off" ? {url: origin} : await apache(dir, origin);
    const headers = {"perk-client": "native"};
    const post = (path, body) => fetch(proxy.url + path, {headers, method: "POST", body: new URLSearchParams(body)});
    const login = await (await post("/login", {user: "alice"})).json();
    assert.ok(login.token);
    headers.authorization = "Bearer " + login.token;
    assert.equal((await post("/account/profile", {name: "Ada"})).status, 200);
    assert.equal(writes, 1);
    const activity = await fetch(proxy.url + "/account/__data.json?__only=activity", {headers});
    assert.match(await activity.text(), /Signed in/);
    async function read() {
      const start = performance.now();
      const response = await fetch(proxy.url + "/account/__data.json?__client=native", {headers});
      const body = await response.text();
      const elapsed = performance.now() - start;
      assert.equal(response.status, mode === "ok" ? 200 : 502, body);
      assert.doesNotMatch(body, /private|example.invalid|127\.0\.0\.1/);
      if (mode === "ok") {
        assert.equal(JSON.parse(body).s.account.displayName, "Ada");
        assert.match(response.headers.get("cache-control"), /no-store/);
      }
      return elapsed;
    }
    for (mode of ["wrong", "large", "broken", "ok"]) await read();
    const concurrency = 8;
    const rss = () => Number(execFileSync("ps", ["-o", "rss=", "-p", String(app.pid)], {encoding:"utf8"}));
    console.log("proxy=%s concurrency=%d", proxy.child ? "Apache" : "direct", concurrency);
    for (const [scenario, count] of [["ok", 240], ["error", 240], ["timeout", 16], ["ok", 80]]) {
      mode = scenario;
      const times = [];
      let peak = rss();
      const sampler = setInterval(() => { peak = Math.max(peak, rss()); }, 50);
      const start = performance.now();
      try {
        await Promise.all(Array.from({length: concurrency}, async () => {
          for (let i = 0; i < count / concurrency; i++) times.push(await read());
        }));
      } finally { clearInterval(sampler); }
      const seconds = (performance.now() - start) / 1000;
      times.sort((a,b) => a-b);
      const percentile = p => times[Math.ceil(p * count) - 1].toFixed(1);
      console.log({mode, count, rps: Math.round(count / seconds), p95ms: percentile(.95), p99ms: percentile(.99), peakKiB: Math.max(peak, rss())});
      if (mode === "timeout") {
        for (let i = 0; i < 50 && cancelled < count; i++) await new Promise(resolve => setTimeout(resolve, 20));
        assert.equal(cancelled, count);
        console.log("upstream cancellations", cancelled);
      }
    }
  } finally {
    proxy?.child?.kill();
    app?.kill();
    upstream.close();
    upstream.closeAllConnections();
    rmSync(dir, {recursive: true, force: true});
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
