// Run from the workspace root after cargo build -p test-pages.
// Only this test driver uses Node and playwright-core. The Rust server gets an empty PATH.
const { chromium } = require("playwright-core");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const assert = require("node:assert/strict");

async function exercise(browser, origin, fallback) {
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  if (fallback) await page.addInitScript(() => { Element.prototype.moveBefore = undefined; });
  await page.goto(origin + "/editor");
  await page.waitForSelector('#selection[data-ready="yes"]');
  const row = page.locator('[data-record="2"]');
  const input = row.locator("input");
  const original = await input.elementHandle();
  const label = await row.locator("strong").elementHandle();
  const pick = await row.locator("[data-pick]").elementHandle();
  const removed = await row.elementHandle();
  const untouched = await page.locator('[data-record="1"] input').inputValue();
  await page.fill("#heading", "Private heading");
  await input.fill("Unsaved title");
  await input.evaluate(el => el.setSelectionRange(2, 7));
  const checkEdit = async () => {
    assert.deepEqual(await original.evaluate(el => [
      el.isConnected, el === document.activeElement, el.value, el.selectionStart, el.selectionEnd,
    ]), [true, true, "Unsaved title", 2, 7]);
    assert.deepEqual(await label.evaluate(el => [el.isConnected, el.textContent]), [true, "Unsaved title"]);
    assert.deepEqual(await pick.evaluate(el => [el.isConnected, el.dataset.pick]), [true, "Unsaved title"]);
  };
  await checkEdit();
  // Trigger without focusing the button. The user is still editing the input.
  await page.locator("#insert").evaluate(button => button.click());
  assert.equal(await page.inputValue('[data-record="4"] input'), "New");
  await checkEdit();
  await page.locator('[data-record="4"] .remove').evaluate(button => button.click());
  await checkEdit();
  await page.locator("#reverse").evaluate(button => button.click());
  assert.deepEqual(await page.locator("article").evaluateAll(els => els.map(el => el.dataset.record)), ["3","2","1"]);
  await checkEdit();
  await page.locator("#refresh").evaluate(button => button.click());
  await page.waitForFunction(value => document.querySelector('[data-record="1"] input').value !== value, untouched);
  await checkEdit();
  assert.equal(await page.inputValue("#heading"), "Private heading");
  assert.equal(await removed.getAttribute("data-disposals"), null);
  await row.locator("[data-pick]").click();
  assert.equal(await page.getAttribute("#selection", "data-selected"), "2");
  await page.evaluate(() => window.dispatchEvent(new Event("ping")));
  assert.equal(await removed.getAttribute("data-pings"), "1");
  await row.locator(".remove").click();
  assert.equal(await row.count(), 0);
  await page.evaluate(() => window.dispatchEvent(new Event("ping")));
  assert.equal(await removed.getAttribute("data-pings"), "1");
  assert.equal(await removed.getAttribute("data-disposals"), "1");
  await page.click("#refresh");
  await row.waitFor();
  assert.equal(await original.evaluate(el => el.isConnected), false);
  assert.match(await input.inputValue(), /^Bravo /);
  assert.equal(await removed.getAttribute("data-disposals"), "1");
  await input.fill("Discard this");
  await page.click("#discard");
  await page.waitForFunction(() => document.querySelector("#heading").value.startsWith("Revision "));
  assert.match(await input.inputValue(), /^Bravo /);
  const note = await page.$("#fresh");
  await note.fill("temporary");
  await page.click("#reset");
  assert.equal(await note.evaluate(el => el.isConnected), false);
  assert.equal(await page.inputValue("#fresh"), "");
  assert.equal(await page.evaluate(() => document.activeElement.id), "fresh");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Editable rows passed", fallback ? "(insertBefore)" : "(native move)");
}

async function reactivity(browser, origin, reducedMotion) {
  const page = await browser.newPage({ reducedMotion });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(origin + "/reactivity");
  await page.waitForSelector("#resolved");
  assert.equal(await page.textContent("#resolved"), "Result 0");
  assert.equal(await page.textContent("#logic"), "zero / 0");
  await page.click("#stop");
  assert.equal(await page.textContent("#clicks"), "0");
  await page.click("#bubble");
  assert.equal(await page.textContent("#clicks"), "1");
  assert.equal(await page.textContent("#logic"), "1 / clicked");
  const rows = ["0. Wrench <M8>", "1. Rope & pulley", "2. Crab 🦀 figurine"];
  assert.deepEqual(await page.locator("article strong").allTextContents(), rows);
  await page.locator(".select").nth(1).click();
  assert.deepEqual(await page.locator(".chosen").allTextContents(), ["Rope & pulley"]);
  await page.locator(".select").nth(0).click();
  assert.deepEqual(await page.locator(".chosen").allTextContents(), ["Wrench <M8>"]);
  const field = page.locator("article input").nth(1);
  await field.fill("unsaved");
  await field.evaluate(el => el.setSelectionRange(2, 5));
  const toggle = () => page.evaluate(() => document.querySelector("#toggle").click());
  await toggle();
  assert.equal(await page.locator("[data-perk-leaving][inert]").count(), reducedMotion === "reduce" ? 0 : 3);
  assert.equal(await page.locator("#props").isDisabled(), true);
  assert.equal(await page.getAttribute("#props", "title"), "hidden");
  await toggle();
  assert.deepEqual(await page.locator("article strong").allTextContents(), rows);
  assert.deepEqual(await field.evaluate(el => [el === document.activeElement, el.value, el.selectionStart, el.selectionEnd]),
    [true, "unsaved", 2, 5]);
  await page.click("#next");
  await page.waitForSelector("#pending");
  await page.click("#next");
  await page.waitForFunction(() => document.querySelector("#resolved")?.textContent === "Result 2");
  await page.waitForTimeout(350);
  assert.equal(await page.textContent("#resolved"), "Result 2");
  assert.equal(await page.locator("[data-perk-leaving]").count(), 0);
  await page.click("#next");
  assert.equal(await page.textContent("#error"), "No result");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Reactive regions passed", reducedMotion);
}

async function main() {
  const server = spawn("target/debug/test-pages", ["127.0.0.1:0"], { env: { PATH: "" } });
  let browser;
  try {
    const [output] = await once(server.stdout, "data");
    const origin = output.toString().trim().split(" ").pop();
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    await exercise(browser, origin, false);
    await exercise(browser, origin, true);
    await reactivity(browser, origin, "no-preference");
    await reactivity(browser, origin, "reduce");
    const page = await browser.newPage({ javaScriptEnabled: false });
    await page.goto(origin + "/reactivity");
    assert.equal(await page.locator("article strong").count(), 3);
    assert.equal(await page.getAttribute("#props", "title"), "visible");
    assert.equal(await page.textContent("#pending"), "Waiting for browser");
    await page.goto(origin + "/editor");
    assert.equal(await page.locator("article input").count(), 3);
    assert.match(await page.locator("article strong").nth(1).textContent(), /^Bravo /);
  } finally {
    server.kill();
    await browser?.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
