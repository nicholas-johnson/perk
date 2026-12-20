// Only this driver uses Node. The compiled server has an empty PATH and a disposable session store.
const { chromium } = require("playwright-core");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { mkdtempSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const assert = require("node:assert/strict");

async function exercise(browser, origin, enabled) {
  const context = await browser.newContext({ javaScriptEnabled: enabled });
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  const errors = [], reads = [], posts = [];
  page.on("pageerror", error => errors.push(error.message));
  const profile = origin + "/account/profile";
  page.on("request", req => {
    const url = new URL(req.url());
    if (url.pathname.endsWith("/__data.json")) reads.push(url.searchParams.get("__only"));
    if (req.url() === profile && req.method() === "POST") posts.push(req);
  });
  async function login(user) {
    await page.goto(origin + "/login");
    await page.selectOption("select", user);
    await page.getByRole("button", { name: "Sign in" }).click();
    await page.waitForURL(origin + "/account");
    await page.goto(profile);
  }
  await login("alice");
  const input = page.locator('[name="name"]');
  const save = page.locator('button[name="after"]');
  const status = page.locator("[data-perk-status]");
  async function submit(value) {
    await input.fill(value);
    await save.click();
  }
  if (enabled) await page.getByText("Downloaded March invoice").waitFor();
  if (enabled) {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.getByRole("textbox", {name: "Display name"}).fill("   ");
    await page.keyboard.press("Tab");
    assert.equal(await save.evaluate(el => el === document.activeElement), true);
    await page.keyboard.press("Enter");
  } else await submit("   ");
  await page.locator("#name-error").filter({ hasText: "1 to 60" }).waitFor();
  assert.equal(await input.inputValue(), "   ");
  assert.equal(posts[0].headers()["perk-client"], enabled ? "enhanced" : undefined);
  assert.equal(new URLSearchParams(posts[0].postData()).get("after"), "profile");
  if (!enabled) {
    await submit("Plain save");
    await page.locator("#saved").filter({ hasText: "Plain save" }).waitFor();
    assert.equal(page.url(), profile);
    assert.deepEqual(reads, []);
    assert.match(await page.content(), /Loading activity…/);
    await context.close();
    return;
  }
  assert.equal(await input.evaluate(el => el === document.activeElement), true);
  assert.equal(await input.getAttribute("aria-invalid"), "true");
  assert.deepEqual(reads, ["activity"]);
  const accessibility = await page.context().newCDPSession(page);
  const tree = async () => (await accessibility.send("Accessibility.getFullAXTree")).nodes;
  const nodes = await tree();
  assert.ok(nodes.some(node => node.role.value === "textbox" && node.name.value === "Display name"
    && node.description?.value.includes("1 to 60")));
  assert.ok(nodes.some(node => node.role.value === "alert" &&
    node.properties.some(p => p.name === "live" && p.value.value === "assertive")));

  // Let the first GET reach Rust, but deliver its old snapshot after the second save.
  const data = profile + "/__data.json?__only=account";
  let release, captured;
  const gate = new Promise(done => { release = done; });
  const ready = new Promise((done, reject) => {
    const timeout = setTimeout(() => reject(Error("No account refresh after save")), 6000);
    captured = data => { clearTimeout(timeout); done(data); };
  });
  await page.route(data, async route => {
    const response = await route.fetch();
    captured(await response.json());
    await gate;
    await route.fulfill({ response });
  }, { times: 1 });
  await submit("First save");
  assert.equal((await ready).s.account.displayName, "First save");
  assert.equal(await input.getAttribute("aria-invalid"), null);
  assert.equal(await page.textContent("#name-error"), "");
  await submit("Second save");
  await page.locator("#saved").filter({ hasText: "Second save" }).waitFor();
  const finished = page.waitForEvent("requestfinished", req => req.url() === data);
  release();
  await finished;
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  assert.equal(await page.textContent("#saved"), "Second save");
  assert.deepEqual(reads, ["activity", "account", "account"]);

  // Commit the write, then drop the response. Recovery must issue only a GET.
  await page.route(profile, async route => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  await submit("Lost response");
  await status.getByText("Refresh to check").click();
  await page.locator("#saved").filter({ hasText: "Lost response" }).waitFor();
  assert.equal(posts.length, 4);
  const interrupted = page.waitForEvent("requestfailed", req => req.url() === profile);
  await page.route(profile, async route => {
    await interrupted;
    await route.abort().catch(() => {});
  }, { times: 1 });
  await submit("Cancelled");
  await page.locator("form[aria-busy=true] [data-perk-cancel]").click();
  await status.filter({ hasText: "Cancelled" }).waitFor();
  assert.equal(await page.locator("form[aria-busy=true]").count(), 0);
  assert.equal(posts.length, 5);

  assert.ok((await tree()).some(node => node.role.value === "status" &&
    node.properties.some(p => p.name === "live" && p.value.value === "polite")));
  const other = await context.newPage();
  other.setDefaultTimeout(6000);
  await other.goto(origin + "/notifications");
  await other.goto(origin + "/account");
  await other.getByText("Lost response").waitFor();
  const logout = page.waitForResponse(res => res.url() === origin + "/logout");
  await page.getByText("Sign out").click();
  assert.equal((await logout).status(), 200);
  assert.equal((await logout).headers()["content-type"], "application/json");
  await page.waitForURL(origin + "/");
  await other.waitForURL(origin + "/");
  assert.doesNotMatch(await other.content(), /Lost response|invoice/);
  // Check the three authored source states and built-in Retry without changing server fixtures.
  const activity = profile + "/__data.json?__only=activity";
  await page.route(activity, route => route.fulfill({ status: 503 }), { times: 1 });
  await login("bob");
  await page.getByText("Activity unavailable.").waitFor();
  await page.route(activity, route => route.fulfill({ json: { s: { activity: { items: [] } } } }), { times: 1 });
  await page.getByRole("button", { name: "Retry" }).click();
  await page.getByText("No activity yet.").waitFor();
  await page.goto(profile);
  await page.getByText("Added a payment method").waitFor();
  assert.equal(await page.textContent("#saved"), "Bob Marley");
  assert.doesNotMatch(await page.textContent("body"), /Lost response|invoice/);
  // Returning to a history entry after a different login must fetch fresh data.
  await other.goBack();
  await other.locator("#reader").filter({hasText: "Bob Marley"}).waitFor();
  assert.doesNotMatch(await other.content(), /Lost response/);
  await other.close();
  // The multipart body must retain both the selected file and submitter.
  await page.locator("form[action='/account/profile']").evaluate(form => {
    form.enctype = "multipart/form-data";
    const file = document.createElement("input");
    file.type = "file";
    file.name = "attachment";
    form.append(file);
    form.addEventListener("formdata", ({ formData }) => {
      window.upload = [formData.get("attachment").name, formData.get("after")];
    }, { once: true });
  });
  await page.locator("[name=attachment]").setInputFiles({
    name: "note.txt", mimeType: "text/plain", buffer: Buffer.from("profile attachment"),
  });
  await submit("Bob saved");
  await page.locator("#saved").filter({ hasText: "Bob saved" }).waitFor();
  assert.match(posts.at(-1).headers()["content-type"], /^multipart\/form-data; boundary=/);
  assert.deepEqual(await page.evaluate(() => window.upload), ["note.txt", "profile"]);
  // The account page submits a plain POST, unlike the enhanced profile.
  const account = await context.newPage();
  await account.goto(origin + "/account");
  await account.getByRole("button", {name: "Sign out"}).click();
  await page.waitForURL(origin + "/");
  await account.close();
  await login("bob");
  await page.context().clearCookies();
  await submit("Expired");
  assert.equal(await status.getByText("Sign in").getAttribute("href"), origin + "/login");
  assert.equal(await page.locator("form[aria-busy=true]").count(), 0);
  assert.deepEqual(errors, []);
  await context.close();
}

async function operations(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const requests = [], errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => {
    if (req.method() === "POST" && req.url().startsWith(origin + "/_perk/")) requests.push(req);
  });
  await page.goto(origin + "/login");
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.waitForURL(origin + "/account");
  await page.goto(origin + "/notifications");
  const interval = page.locator("#interval");
  const status = page.locator("[role=status]");
  const draft = page.locator("input");
  assert.equal(await interval.textContent(), "7");
  assert.equal(requests.length, 0);
  await page.click("#refresh");
  await status.filter({ hasText: "Up to date" }).waitFor();
  assert.equal(requests.length, 1);
  assert.deepEqual(requests[0].postDataJSON(), [["viewer", {}], ["digest", {}]]);
  const command = origin + "/_perk/command/save_digest";
  await draft.fill("3");
  await page.click("#save");
  await status.filter({ hasText: "Saved." }).waitFor();
  assert.equal(await interval.textContent(), "3");
  assert.equal(requests[1].url(), command);
  // Delay a rejected write long enough to inspect the optimistic value.
  let release;
  const pending = new Promise(done => { release = done; });
  await page.route(command, async route => { await pending; await route.continue(); }, { times: 1 });
  await draft.fill("9");
  await page.click("#save");
  assert.equal(await interval.textContent(), "9");
  assert.equal(await draft.isDisabled(), true);
  release();
  await status.filter({ hasText: "1 to 7" }).waitFor();
  assert.equal(await interval.textContent(), "3");
  assert.equal(await draft.inputValue(), "9");
  // The next command commits but its response never arrives. A read reconciles it.
  await page.route(command, async route => { await route.fetch(); await route.abort(); }, { times: 1 });
  await draft.fill("4");
  await page.click("#save");
  await status.filter({ hasText: "Save unconfirmed" }).waitFor();
  assert.equal(await interval.textContent(), "3");
  await page.click("#refresh");
  await status.filter({ hasText: "Up to date" }).waitFor();
  assert.equal(await interval.textContent(), "4");
  assert.equal(requests.filter(req => req.url() === command).length, 3);
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Batched queries, optimistic edit, rollback and uncertain save passed");
}

async function main() {
  const cwd = mkdtempSync(join(tmpdir(), "perk-profile-"));
  const server = spawn(resolve("target/debug/account-demo"), ["serve", "127.0.0.1:0"], { cwd, env: { PATH: "" } });
  let browser;
  try {
    const [output] = await once(server.stdout, "data");
    const origin = output.toString().trim().split(" ").pop();
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    await operations(browser, origin);
    for (const enabled of [false, true]) {
      await exercise(browser, origin, enabled);
      console.log("Profile passed", enabled ? "with enhancement" : "without JavaScript");
    }
  } finally {
    server.kill();
    await browser?.close();
    rmSync(cwd, { recursive: true, force: true });
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
