// Chromium integration test against the compiled Rust server, with Node absent from its PATH.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { chromium } = require("playwright-core");

async function snapshot(page) {
  return page.evaluate(() => ({
    title: document.title,
    heading: document.querySelector("h1").textContent,
    lang: document.documentElement.lang,
    body: document.body.className,
    description: document.querySelector('meta[name="description"]')?.content,
    canonical: document.querySelector('link[rel="canonical"]')?.href,
    styles: [...document.styleSheets].map(sheet => sheet.href),
    color: getComputedStyle(document.querySelector("h1")).color,
    layouts: [...document.querySelectorAll("main, article, header")].map(node => node.id),
  }));
}

async function check(browser, origin) {
  const direct = await browser.newPage({ javaScriptEnabled: false });
  const expected = new Map();
  for (const path of ["/", "/book/42/", "/preview", "/book/7/?from=desk", "/catalogue"]) {
    const response = await direct.goto(origin + path);
    assert.equal(response.status(), 200, path);
    assert.equal(direct.url(), origin + path);
    expected.set(path, await snapshot(direct));
  }
  assert.equal(expected.get("/book/42/").title, "Book 42 · Library");
  assert.equal(expected.get("/preview").layouts.includes("brand"), false);
  await direct.close();

  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const errors = [], requests = [];
  page.on("pageerror", err => errors.push(err.message));
  page.on("request", req => requests.push(req));
  await page.context().addCookies([{ url: origin, name: "reader", value: "one" }]);
  // Track actual subscriptions across visits, including after leaving the desk.
  await page.addInitScript(() => {
    const add = window.addEventListener, remove = window.removeEventListener;
    const subscriptions = new Set();
    window.readers = subscriptions;
    window.addEventListener = function(type, fn, ...rest) {
      if (type === "reading") subscriptions.add(fn);
      return add.call(this, type, fn, ...rest);
    };
    window.removeEventListener = function(type, fn, ...rest) {
      if (type === "reading") subscriptions.delete(fn);
      return remove.call(this, type, fn, ...rest);
    };
  });
  await page.goto(origin);
  await page.waitForFunction(() => document.querySelector("#route")?.textContent === "/");
  await page.evaluate(() => { window.originalDocument = document; });
  const sameDocument = () => page.evaluate(() => window.originalDocument === document);
  async function arrived(path, focus = "h1") {
    await page.waitForURL(origin + path);
    await page.waitForFunction(title =>
      document.querySelector("[data-perk-announcer]")?.textContent === title, expected.get(path).title);
    assert.equal(await sameDocument(), true, path);
    assert.deepEqual(await snapshot(page), expected.get(path));
    assert.equal(await page.evaluate(() => window.readers.size), path === "/" ? 1 : 0);
    assert.equal(await page.evaluate(selector => document.activeElement.matches(selector), focus), true, focus);
  }
  const click = selector => page.locator(selector).evaluate(el => el.click());
  const reading = () => page.evaluate(() => window.dispatchEvent(new Event("reading")));
  await reading();
  await page.waitForFunction(() => document.querySelector("#events").textContent === "1");
  const old = await page.locator("#events").elementHandle();

  // Hover warms HTTP caches with the current session, without running a page script.
  const warm = page.waitForRequest(origin + "/book/8/");
  await page.hover("#intent");
  const request = await warm;
  assert.equal(request.method(), "GET");
  assert.match((await request.allHeaders()).cookie, /reader=one/);
  assert.equal(page.url(), origin + "/");

  await page.fill("#draft", "Unsaved");
  await click("#book");
  assert.equal(await page.inputValue("#draft"), "Unsaved");
  assert.equal(page.url(), origin + "/");
  assert.equal(requests.some(req => req.url() === origin + "/book/42/"), false);
  await page.fill("#draft", "");
  await page.evaluate(() => scrollTo(0, 400));
  await click("#book");
  await arrived("/book/42/");
  assert.equal(await page.evaluate(() => scrollY), 0);
  await reading();
  assert.equal(await old.evaluate(el => el.isConnected), false);
  await page.click("#read");
  assert.equal(await page.textContent("#read"), "Read 1");
  await page.goBack();
  await arrived("/", "#draft");
  await page.waitForFunction(() => scrollY === 400);
  await reading();
  assert.equal(await page.textContent("#events"), "1");
  await page.fill("#draft", "Guard forward");
  await page.evaluate(() => new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(Error("Forward guard did not restore the desk")), 4000);
    const restored = () => {
      if (location.pathname === "/") {
        window.removeEventListener("popstate", restored);
        clearTimeout(timeout);
        resolve();
      }
    };
    window.addEventListener("popstate", restored);
    history.forward();
  }));
  assert.equal(await page.inputValue("#draft"), "Guard forward");
  await page.fill("#draft", "");
  await page.goForward();
  await arrived("/book/42/");
  await click("#back");
  await arrived("/");

  // The intercepted GET reaches Rust but cannot commit after a newer navigation.
  let unblock;
  const blocked = new Promise(resolve => { unblock = resolve; });
  await page.route(origin + "/book/42/", async route => {
    const response = await route.fetch();
    await blocked;
    await route.fulfill({ response }).catch(() => {}); // The newer visit aborts this GET.
  }, { times: 1 });
  const length = await page.evaluate(() => history.length);
  await click("#book");
  await page.waitForFunction(() => document.querySelector("#pending")?.textContent === "/book/42/");
  await click("#preview");
  await arrived("/preview");
  unblock();
  await page.waitForLoadState("networkidle");
  assert.equal(page.url(), origin + "/preview");
  assert.equal(await page.evaluate(() => history.length), length + 1);
  await click("#back");
  await arrived("/");
  await click("#go");
  await arrived("/book/7/?from=desk");
  await click("#back");
  await arrived("/");
  await click("#fragment");
  await page.waitForURL(origin + "/#notes");
  assert.equal(await sameDocument(), true);
  assert.equal(await page.evaluate(() => scrollY > 0), true);
  await page.click("#catalogue");
  await page.waitForURL(origin + "/catalogue");
  assert.equal(await sameDocument(), false);
  assert.deepEqual(await snapshot(page), expected.get("/catalogue"));
  assert.equal(requests.every(req => req.method() === "GET"), true);
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Direct HTML, guards, preload, history, layout resets, races and full navigation passed");
}

async function notes(browser, origin) {
  const page = await browser.newPage({ reducedMotion: "reduce" });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  await page.goto(origin + "/components?initial=Original");
  assert.equal(await page.inputValue("#note"), "Original");
  assert.equal(await page.textContent("#card"), "Original");
  await page.fill("#note", "Edited");
  assert.equal(await page.textContent("#card"), "Edited");
  await page.click("#toggle");
  assert.equal(await page.textContent("#line"), "Edited");
  assert.equal(await page.locator("[data-perk-in]").evaluate(el => getComputedStyle(el).animationName), "none");
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.click("#toggle");
  assert.equal(await page.locator("article").evaluate(el => getComputedStyle(el).animationName), "perk-in-fly");
  await page.click("#clear");
  assert.equal(await page.inputValue("#note"), "");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Shared notes, bindings, component switching and reduced motion passed");
}

async function routeState(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors = [], requests = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => requests.push(req.url()));
  await page.goto(origin + "/mail/1");
  const selected = async id => {
    await page.waitForFunction(value => document.querySelector("#selection")?.textContent === value, String(id));
    assert.equal(page.url(), origin + "/mail/" + id);
  };
  await selected(1);
  const count = requests.length;
  const draft = await page.locator("#draft").elementHandle();
  await draft.fill("keep me");
  await page.click('a[href="/mail/2"]');
  await selected(2);
  const length = await page.evaluate(() => history.length);
  await page.click('a[href="/mail/2"]');
  assert.equal(await page.evaluate(() => history.length), length);
  await page.click('a[href="/mail/4"]');
  await selected(2);
  await page.click("#third");
  await selected(3);
  await page.click("#replace");
  await selected(5);
  await page.goBack();
  await selected(2);
  await page.goForward();
  await selected(5);
  await page.click("#first");
  await selected(1);
  const updates = await page.evaluate(() => window.routeUpdates);
  await page.click("#filter-mail");
  await page.waitForFunction(() => document.querySelector("#filter").textContent === "?filter=recent");
  assert.equal(await page.evaluate(() => window.routeUpdates), updates, "a query change keeps the selected view");
  assert.equal(await draft.evaluate(node => node.isConnected && node.value), "keep me");
  assert.deepEqual(requests.slice(count), [], "a declared route requires no preloads or visits");
  await page.click('a[href="/preview"]');
  await page.waitForURL(origin + "/preview");
  assert.ok(requests.includes(origin + "/preview"));
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Reactive paths, guarded links, programmatic routing and history passed");
}

async function historyChecks(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const errors = [], requests = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => requests.push(req.url()));
  const click = selector => page.locator(selector).evaluate(el => el.click());
  const wait = selector => page.waitForSelector(selector);
  await page.goto(origin + "/?pane=summary");
  await page.waitForFunction(() => document.querySelector("#route")?.textContent === "/");
  assert.equal(await page.textContent("#pane"), "Desk", "direct visit starts with server state");
  const header = await page.locator("#brand").elementHandle();
  await page.fill("#search", "layout text");
  await page.fill("#bookmark", "first");
  await click("#save");
  await page.evaluate(() => scrollTo(0, 280));
  const count = requests.length;
  const length = await page.evaluate(() => history.length);
  await click("#details");
  await page.waitForURL(origin + "/?pane=details");
  await click("#summary");
  await page.waitForFunction(() => document.querySelector("#pane").textContent === "Summary");
  assert.equal(await page.evaluate(() => history.length), length + 1);
  await page.fill("#bookmark", "second");
  await page.goBack();
  await page.waitForFunction(() => document.querySelector("#pane").textContent === "Desk");
  assert.equal(await page.inputValue("#bookmark"), "first");
  assert.equal(await page.evaluate(() => document.activeElement.id), "bookmark");
  assert.equal(await page.evaluate(() => scrollY), 280);
  await page.goForward();
  await page.waitForFunction(() => document.querySelector("#pane").textContent === "Summary");
  assert.equal(await page.inputValue("#bookmark"), "second");
  assert.equal(requests.length, count, "shallow traversals must not issue a GET");
  assert.equal(await page.evaluate(() => JSON.stringify(history.state).includes("second")), false);
  await click("#book");
  await wait("#read");
  assert.equal(await header.evaluate(node => node === document.querySelector("#brand")), true);
  assert.equal(await page.inputValue("#search"), "layout text");
  await page.goBack();
  await wait("#bookmark");
  await page.waitForFunction(() => document.querySelector("#bookmark")?.value === "second");
  assert.equal(await page.evaluate(() => document.activeElement.id), "bookmark");
  await click("#load");
  assert.equal(await page.inputValue("#bookmark"), "first", "shared layout cache");
  let release;
  const held = new Promise(resolve => { release = resolve; });
  let fetched;
  const onWire = new Promise(resolve => { fetched = resolve; });
  await page.route(origin + "/book/42/", async route => {
    const response = await route.fetch();
    fetched();
    await held;
    await route.fulfill({ response }).catch(() => {});
  }, { times: 1 });
  await click("#book");
  await page.waitForFunction(() => document.querySelector("#pending")?.textContent === "/book/42/");
  await onWire;
  const cancelled = page.waitForEvent("requestfailed", req => req.url() === origin + "/book/42/");
  await click("#forget");
  release();
  await cancelled;
  await page.waitForLoadState("networkidle");
  assert.equal(await page.locator("#bookmark").count(), 1, "a pending visit cannot commit after sign-out");
  await click("#book");
  await wait("#read");
  assert.equal(await header.evaluate(node => node.isConnected), false);
  assert.equal(await page.inputValue("#search"), "");
  await page.goBack();
  await wait("#bookmark");
  await click("#load");
  assert.equal(await page.inputValue("#bookmark"), "", "sign-out clears snapshots and layout data");

  // Model a different session identity returned by the destination server.
  await page.fill("#bookmark", "private");
  await click("#save");
  await page.fill("#search", "private search");
  await page.route(origin + "/book/42/", async route => {
    const response = await route.fetch();
    const body = (await response.text()).replace("</head>", '<meta name="perk-identity" content="other"></head>');
    await route.fulfill({ response, body });
  });
  await click("#book");
  await wait("#read");
  assert.equal(await page.inputValue("#search"), "");
  await page.goBack();
  await wait("#bookmark");
  await click("#load");
  assert.equal(await page.inputValue("#bookmark"), "");
  const fresh = await page.locator("#brand").elementHandle();
  await click("#preview");
  await wait("#back");
  assert.equal(await fresh.evaluate(node => node.isConnected), false);
  await click("#back");
  await wait("#bookmark");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Shallow state, snapshots, shared layout identity and sign-out passed");
}

async function outletCheck(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  // Exercise a layout where the changing content sits inside the region.
  await page.route(url => url.pathname === "/" || url.pathname === "/book/42/", async route => {
    const response = await route.fetch();
    const body = (await response.text())
      .replace('data-perk-persist="brand"', '')
      .replace('<header id="brand"', '<div data-perk-persist="brand"><header id="brand"')
      .replace('</header>', '</header><div data-perk-outlet>')
      .replace('</body>', '</div></div></body>');
    await route.fulfill({ response, body });
  });
  await page.goto(origin);
  await page.waitForFunction(() => document.querySelector("#route")?.textContent === "/");
  const region = await page.locator("[data-perk-persist]").elementHandle();
  const child = await page.locator("[data-perk-outlet]").elementHandle();
  await page.fill("#search", "retained");
  await page.click("#book");
  await page.waitForSelector("#read");
  assert.equal(await region.evaluate(node => node.isConnected), true);
  assert.equal(await child.evaluate(node => node.isConnected), false);
  assert.equal(await page.inputValue("#search"), "retained");
  await page.close();
  console.log("Persistent shell and replaced outlet passed");
}

async function narration(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  // Keep speech in progress without depending on the host's installed voices.
  await page.addInitScript(() => {
    const events = window.readerEvents = [];
    const add = window.addEventListener, remove = window.removeEventListener;
    window.addEventListener = function(type, fn, options) {
      if (type === "keydown") {
        if (options?.signal) {
          events.push("mount");
          options.signal.addEventListener("abort", () => events.push("abort"));
        } else events.push("page");
      }
      return add.call(this, type, fn, options);
    };
    window.removeEventListener = function(type, fn, options) {
      if (type === "keydown") events.push("leave");
      return remove.call(this, type, fn, options);
    };
    Object.defineProperty(window, "speechSynthesis", { value: {
      speak(voice) { events.push("play"); window.speaking = voice.text; },
      cancel() { events.push("cancel"); window.speaking = null; },
    } });
  });
  let identity = "first", shell = "Narration";
  await page.route(url => url.pathname.startsWith("/listen/"), async route => {
    const response = await route.fetch();
    const body = (await response.text())
      .replace("</head>", '<meta name="perk-identity" content="' + identity + '"></head>')
      .replace('aria-label="Narration"', 'aria-label="' + shell + '"');
    await route.fulfill({ response, body });
  });
  const events = () => page.evaluate(() => window.readerEvents.splice(0));
  async function arrived(path) {
    await page.waitForURL(origin + path);
    const title = path === "/preview" ? "Print preview" : "Chapter " + path.split("/").pop();
    await page.waitForFunction(expected => document.querySelector("[data-perk-announcer]")?.textContent === expected, title);
  }
  await page.goto(origin + "/listen/1");
  await page.click("#narrate");
  const player = await page.locator("#narrate").elementHandle();
  assert.deepEqual(await events(), ["mount", "page", "play"]);
  await page.evaluate(() => {
    dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
    dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  });
  await page.keyboard.press("ArrowRight");
  await arrived("/listen/2");
  assert.equal(await player.evaluate(node => node === document.querySelector("#narrate")), true);
  assert.match(await page.evaluate(() => window.speaking), /harbour bell/);
  assert.deepEqual(await events(), ["leave", "page"]);
  await page.goBack();
  await arrived("/listen/1");
  assert.deepEqual(await events(), ["leave", "page"]);
  identity = "second";
  await page.click('a[href="/listen/2"]');
  await arrived("/listen/2");
  assert.equal(await player.evaluate(node => node.isConnected), false);
  assert.equal(await page.evaluate(() => window.speaking), null);
  assert.equal(await page.textContent("#narrate"), "Read aloud");
  assert.deepEqual(await events(), ["leave", "abort", "cancel", "mount", "page"]);
  await page.click("#narrate");
  assert.match(await page.evaluate(() => window.speaking), /pier/);
  shell = "New controls";
  await page.click('a[href="/listen/1"]');
  await arrived("/listen/1");
  assert.deepEqual(await events(), ["play", "leave", "abort", "cancel", "mount", "page"]);
  await page.click("#narrate");
  await page.click('a[href="/preview"]');
  await arrived("/preview");
  assert.deepEqual(await events(), ["play", "leave", "abort", "cancel"]);
  await page.goBack();
  await arrived("/listen/1");
  await page.click("#narrate");
  await page.click("#clear-reader");
  await arrived("/preview");
  assert.deepEqual(await events(), ["mount", "page", "play", "abort", "cancel", "leave"]);
  await page.goBack();
  await arrived("/listen/1");
  await page.click("#narrate");
  await page.evaluate(() => {
    dispatchEvent(new PageTransitionEvent("pagehide"));
    dispatchEvent(new PageTransitionEvent("pagehide"));
  });
  assert.deepEqual(await events(), ["mount", "page", "play", "abort", "cancel", "leave"]);
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Narration, layout subscriptions, identity changes and cleanup passed");
}

async function browserModules(browser, origin) {
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  let requests = 0, release;
  const held = new Promise(resolve => { release = resolve; });
  await page.route(origin + "/reader-comments.js", async route => {
    requests++;
    const response = await route.fetch();
    // Instrument the example's real mount to distinguish evaluation, setup,
    // signal cancellation and cleanup, including an asynchronous return.
    const body = (await response.text()).replace("export function mount", "function comments") + `
      window.moduleEvents = ["import"];
      export async function mount(options) {
        const { signal, navigate, root } = options;
        moduleEvents.push("mount");
        window.moduleNavigate = navigate;
        signal.addEventListener("abort", () => moduleEvents.push("abort"));
        window.addEventListener("ping", () => moduleEvents.push("ping"), { signal });
        const dispose = comments(options);
        if (window.holdMount) await window.holdMount;
        return () => { dispose(); moduleEvents.push("cleanup"); };
      }
    `;
    await held;
    await route.fulfill({ response, body });
  });
  const events = () => page.evaluate(() => moduleEvents.splice(0));
  async function chapter(number) {
    await page.click('a[href="/discussion/' + number + '"]');
    await page.waitForFunction(n =>
      document.querySelector("[data-perk-announcer]")?.textContent === "Discussion " + n, number);
  }
  await page.goto(origin + "/discussion/2", { waitUntil: "networkidle" });
  assert.equal(requests, 0, "no import without comments");
  const requested = page.waitForRequest(origin + "/reader-comments.js");
  await chapter(1);
  await requested;
  await chapter(2);
  release();
  await page.waitForFunction(() => window.moduleEvents);
  assert.deepEqual(await events(), ["import"], "an abandoned page must never mount");

  await chapter(1);
  const toggle = page.locator("[data-comments] button");
  await toggle.click();
  assert.equal(await toggle.textContent(), "Show replies");
  assert.deepEqual(await events(), ["mount"]);
  await page.evaluate(() => {
    dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
    dispatchEvent(new Event("ping"));
    dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
    dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  });
  await toggle.click();
  assert.equal(await toggle.textContent(), "Hide replies");
  await page.evaluate(() => dispatchEvent(new Event("ping")));
  assert.deepEqual(await events(), ["abort", "cleanup", "mount", "ping"]);

  await page.evaluate(() => {
    window.oldNavigate = moduleNavigate;
    window.commentsRoot = document.querySelector("[data-comments]");
    commentsRoot.removeAttribute("data-comments");
  });
  await page.waitForFunction(() => commentsRoot.querySelector("button").hidden);
  assert.equal(await page.evaluate(() => oldNavigate("/preview")), false);
  assert.deepEqual(await events(), ["abort", "cleanup"]);
  await page.evaluate(() => {
    window.holdMount = new Promise(resolve => { window.finishMount = resolve; });
    commentsRoot.setAttribute("data-comments", "");
  });
  await toggle.waitFor();
  assert.equal(await page.evaluate(() => moduleNavigate("/discussion/2")), true);
  assert.deepEqual(await events(), ["mount", "abort"]);
  await page.evaluate(() => finishMount());
  await page.waitForFunction(() => moduleEvents.includes("cleanup"));
  assert.deepEqual(await events(), ["cleanup"]);
  await chapter(1);
  await toggle.waitFor();
  await page.evaluate(() => {
    dispatchEvent(new PageTransitionEvent("pagehide"));
    dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
    dispatchEvent(new Event("ping"));
  });
  assert.deepEqual(await events(), ["mount", "abort", "cleanup"]);
  assert.equal(requests, 1, "reuse the browser module cache");
  assert.deepEqual(errors, []);
  await page.close();
  console.log("Conditional modules, late imports, cleanup and restoration passed");
}

async function main() {
  const server = spawn("target/debug/navigation-demo", ["serve", "127.0.0.1:0"], { env: { PATH: "" } });
  let browser;
  try {
    const [output] = await once(server.stdout, "data");
    const origin = output.toString().trim().split(" ").pop();
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    await check(browser, origin);
    await notes(browser, origin);
    await routeState(browser, origin);
    await historyChecks(browser, origin);
    await outletCheck(browser, origin);
    await narration(browser, origin);
    await browserModules(browser, origin);
  } finally {
    server.kill();
    await browser?.close();
  }
}
main().catch(err => { console.error(err); process.exitCode = 1; });
