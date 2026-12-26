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
  // The first SSR edit leaves untouched server-side handlers in place.
  assert.equal(await page.locator('[data-record="1"] input').evaluate(el => el.hasAttribute("data-perk-row")), true);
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

async function directUpdates(browser, origin) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(origin + "/patch");
  const result = await page.evaluate(async () => {
    const field = document.querySelector("#field");
    const label = document.querySelector("#label");
    const text = [...label.childNodes].find(n => n.nodeType === Node.TEXT_NODE);
    field.focus();
    field.value = "unsaved";
    field.setSelectionRange(1, 4);
    let templates = 0;
    const create = document.createElement.bind(document);
    document.createElement = (tag, ...args) => {
      if (tag === "template") templates++;
      return create(tag, ...args);
    };
    await globalThis.run(10);
    return [templates, field === document.activeElement, field.value, field.selectionStart,
      field.selectionEnd, field.title, text.parentNode === label, text.data];
  });
  assert.deepEqual(result, [0, true, "unsaved", 1, 4, "10", true, "10"]);
  await page.goto(origin + "/counter");
  const dec = await page.locator("#dec").elementHandle();
  assert.equal(await dec.getAttribute("disabled"), "");
  await page.click("#inc");
  assert.equal(await dec.getAttribute("disabled"), null);
  await dec.click();
  assert.equal(await dec.getAttribute("disabled"), "");
  assert.deepEqual(errors, []);
  await page.close();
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
  const second = await page.locator(".select").nth(1).elementHandle();
  const outputs = page.locator(".select output");
  assert.deepEqual(await outputs.allTextContents(), ["", "", ""]);
  await second.click();
  assert.equal(await second.getAttribute("aria-pressed"), "true");
  assert.equal(await second.getAttribute("title"), "Rope & pulley");
  assert.deepEqual(await outputs.allTextContents(), ["", "Rope & pulley", ""]);
  assert.deepEqual(await page.locator(".chosen").allTextContents(), ["Rope & pulley"]);
  await page.locator(".select").nth(0).click();
  assert.deepEqual(await page.locator(".chosen").allTextContents(), ["Wrench <M8>"]);
  assert.equal(await second.getAttribute("aria-pressed"), "false");
  assert.equal(await second.getAttribute("title"), null);
  assert.deepEqual(await outputs.allTextContents(), ["Wrench <M8>", "", ""]);
  assert.equal(await outputs.locator("*").count(), 0);
  await second.click();
  assert.deepEqual(await outputs.allTextContents(), ["", "Rope & pulley", ""]);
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

async function syntax(browser, origin, reducedMotion, javaScriptEnabled = true) {
  const page = await browser.newPage({ reducedMotion, javaScriptEnabled });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(origin + "/syntax");
  async function initial() {
    assert.equal(await page.textContent("#toggle"), "Close");
    assert.equal(await page.getAttribute("#toggle", "title"), "Switch");
    assert.equal(await page.getAttribute("#fixed", "title"), "Always");
    assert.equal(await page.getAttribute("#dynamic", "title"), "Initial");
    assert.equal(await page.getAttribute("#dynamic", "role"), "button");
    assert.equal(await page.getAttribute("#dynamic", "tabindex"), null);
    assert.equal(await page.isDisabled("#dynamic"), true);
    assert.equal(await page.isDisabled("#conditional"), true);
    assert.equal(await page.getAttribute("#conditional", "title"), null);
    assert.equal(await page.textContent("#numbers"), "1.5|-2|-1|-1|-1");
  }
  await initial();
  assert.equal(await page.inputValue("#bound"), "Original");
  if (javaScriptEnabled) {
    await page.fill("#bound", "Changed");
    assert.equal(await page.textContent("#mirror"), "Changed");
    const motion = reducedMotion !== "reduce";
    assert.equal(await page.locator("#notice").evaluate(el => getComputedStyle(el).animationDuration), motion ? "0.3s" : "0s");
    // Observe the exit in the same task even on slow machines.
    const exit = await page.evaluate(async () => {
      document.querySelector("#toggle").click();
      await new Promise(requestAnimationFrame);
      const el = document.querySelector("[data-perk-leaving]");
      if (!el) return null;
      const animation = el.getAnimations().find(a => !a.animationName);
      const {duration, delay} = animation.effect.getTiming();
      return [el.inert, el.id, duration, delay, animation.effect.getKeyframes().at(-1).transform];
    });
    assert.deepEqual(exit, motion ? [true, "", 300, 20, "translate(-12px, 4px)"] : null);
    assert.equal(await page.inputValue("#bound"), "Changed");
    assert.equal(await page.getAttribute("#bound", "placeholder"), "Name");
    assert.equal(await page.textContent("#toggle"), "Open");
    assert.equal(await page.getAttribute("#fixed", "title"), "Always");
    assert.equal(await page.getAttribute("#dynamic", "title"), "Updated");
    assert.equal(await page.getAttribute("#dynamic", "tabindex"), "2");
    for (const name of ["role", "onclick", "data-perk-on"]) {
      assert.equal(await page.getAttribute("#dynamic", name), null);
    }
    assert.equal(await page.isDisabled("#dynamic"), false);
    assert.equal(await page.isDisabled("#conditional"), false);
    assert.equal(await page.getAttribute("#conditional", "title"), "Ready");
    assert.equal(await page.textContent("#numbers"), "2.75|2|3|3|2");
    await page.click("#toggle");
    await initial();
    assert.equal(await page.inputValue("#bound"), "Changed");
    assert.equal(await page.getAttribute("#bound", "placeholder"), null);
    await page.waitForSelector("[data-perk-leaving]", { state: "detached" });
    assert.equal(await page.locator("#notice").count(), 1);
  }
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Template syntax passed", javaScriptEnabled ? reducedMotion : "without JavaScript");
}

// Count reads at the array boundary as well as executions of the template.
// DOM identity alone cannot distinguish a row patch from a full diff.
async function keyedUpdates(browser, origin) {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.goto(origin + "/keyed");
  for (const size of [10, 1000, 10000]) {
    const result = await page.evaluate(async size => {
      let reads = 0;
      const renders = [];
      const items = Array.from({ length: size }, (_, id) => ({
        id, n: 0,
        get value() { renders.push(id); return this.n; },
        set value(v) { this.n = v; },
      }));
      list.set(new Proxy(items, { get(target, prop, receiver) {
        if (typeof prop === "string" && /^\d+$/.test(prop)) reads++;
        return Reflect.get(target, prop, receiver);
      }}));
      await Promise.resolve();
      const rows = list.get(), last = size - 1;
      const button = document.querySelector("section span:last-child button");
      reads = renders.length = 0;
      // A walk over wrappers can also be linear without touching state.
      const section = button.closest("section");
      const sibling = Object.getOwnPropertyDescriptor(Node.prototype, "nextSibling");
      let siblingReads = 0;
      Object.defineProperty(Node.prototype, "nextSibling", { ...sibling, get() {
        if (this.parentNode === section) siblingReads++;
        return sibling.get.call(this);
      }});
      const start = performance.now();
      for (let i = 1; i <= 100; i++) {
        rows[last].n = -i;
        rows[last].n = i;
        await Promise.resolve();
      }
      const elapsed = performance.now() - start;
      Object.defineProperty(Node.prototype, "nextSibling", sibling);
      const counts = [reads, renders.length, renders.every(id => id === last), siblingReads];
      const text = button.textContent;
      rows[last] = { id: last, value: 41 };
      await Promise.resolve();
      button.click();
      await Promise.resolve();
      const replacement = button.textContent;
      rows.reverse();
      await Promise.resolve();
      rows[0].value = 55;
      await Promise.resolve();
      return { counts, elapsed, text, replacement, moved: button.textContent };
    }, size);
    assert.deepEqual(result.counts, [300, 100, true, 0]);
    assert.equal(result.text, (size - 1) + "=100");
    assert.equal(result.replacement, (size - 1) + "=42");
    assert.equal(result.moved, "0=55");
    console.log(size, "keyed rows, 100 edits,", result.counts[0], "index reads,",
      result.counts[1], "row renders,", result.elapsed.toFixed(1), "ms");
  }
  await page.evaluate(async () => {
    list.set([{ id: "a", value: 1 }, { id: "b", value: 2 }]);
    list.toggle();
    await Promise.resolve();
    const rows = list.get();
    rows[0].value = 3;
    rows[1].value = 4;
    await Promise.resolve();
    rows[0].id = "c";
    await Promise.resolve();
    rows[0].value = 5;
  });
  assert.deepEqual(await page.locator("section b").allTextContents(), ["5", "4"]);
  assert.equal(await page.textContent('[data-perk-key="c"] button'), "0=5");
  await page.evaluate(() => list.toggle());
  assert.equal(await page.locator("section b").count(), 0);
  assert.deepEqual(errors, []);
  await page.close();
}

async function main() {
  const server = spawn("target/debug/test-pages", ["127.0.0.1:0"], { env: { PATH: "" } });
  let browser;
  try {
    const [output] = await once(server.stdout, "data");
    const origin = output.toString().trim().split(" ").pop();
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    await syntax(browser, origin, "no-preference", false);
    await syntax(browser, origin, "no-preference");
    await syntax(browser, origin, "reduce");
    await directUpdates(browser, origin);
    await keyedUpdates(browser, origin);
    await exercise(browser, origin, false);
    await exercise(browser, origin, true);
    await reactivity(browser, origin, "no-preference");
    await reactivity(browser, origin, "reduce");
    const page = await browser.newPage({ javaScriptEnabled: false });
    await page.goto(origin + "/patch");
    assert.equal(await page.getAttribute("#field", "title"), "0");
    assert.equal(await page.textContent("#label"), "0");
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
