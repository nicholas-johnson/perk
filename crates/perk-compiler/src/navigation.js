// One listener set per document. A fresh API scope is created by each entry
// module, including repeat visits to a page whose imports are already cached.
let active, current, pending, activating, restoring, extra;
let sequence = 0, index = 0;
const positions = new Map(), warming = new Set();
const route = Symbol("route"), progress = Symbol("progress"), selection = Symbol("selection");

function local(url) {
  return url.origin === location.origin && /^https?:$/.test(url.protocol) && !url.username && !url.password;
}

function link(event) {
  const a = event.target.closest?.("a[href]");
  if (!a || event.defaultPrevented || a.target && a.target !== "_self" ||
      a.hasAttribute("download") || a.relList.contains("external") ||
      event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button > 0) return;
  let url;
  try { url = new URL(a.getAttribute("href"), document.baseURI); }
  catch { return; }
  if (!local(url) || (url.pathname === location.pathname && url.search === location.search && url.href.includes("#"))) return;
  const reload = a.closest("[data-perk-reload],[data-sveltekit-reload]");
  const region = a.closest("[data-perk-route]");
  if (reload && (!region || region === reload || !reload.contains(region) || !active?.match?.(url))) return;
  return { a, url };
}

function request(url, signal) {
  return fetch(url, { signal, mode: "same-origin", credentials: "same-origin", headers: { accept: "text/html" } });
}

// Warm the browser's HTTP cache only. Never retain personalised HTML across
// requests or activate page code / actions during a speculative read.
async function preloadData(href) {
  const url = new URL(href, location.href);
  if (!local(url) || active?.match?.(url) || warming.has(url.href)) return false;
  warming.add(url.href);
  try {
    const res = await request(url);
    await res.arrayBuffer();
    return res.ok;
  } catch {
    return false;
  } finally {
    warming.delete(url.href);
  }
}

function intent(event) {
  const target = link(event);
  if (!target || navigator.connection?.saveData) return;
  const owner = target.a.closest("[data-perk-preload-data],[data-sveltekit-preload-data]");
  if (!owner || event.relatedTarget instanceof Node && target.a.contains(event.relatedTarget)) return;
  const mode = owner.dataset.perkPreloadData ?? owner.dataset.sveltekitPreloadData;
  if (mode === "hover" || mode === "" || (mode === "tap" && event.type === "pointerdown")) {
    void preloadData(target.url);
  }
}

function remember() {
  history.replaceState({ ...history.state, __perkIndex: index }, "");
}

function observe(key = route) {
  globalThis.__perkTrack?.(key);
}

function cancelPending() {
  if (!pending) return;
  ++sequence;
  pending.controller.abort();
  pending = null;
}

function changed(commit = false) {
  const keys = new Set(commit ? [route, progress] : [progress]);
  // Pending requests, query changes and history values must not restart
  // effects that depend only on the matched path and its parameters.
  if (commit && active?.match) {
    const view = active.match(current);
    if (active.view?.pathname !== view?.pathname) {
      active.view = view;
      keys.add(selection);
    }
  }
  active?.life?.update(keys);
}

function install() {
  current = new URL(location.href);
  index = history.state?.__perkIndex ?? 0;
  remember();
  history.scrollRestoration = "manual";
  addEventListener("scroll", () => {
    if (!activating && history.state?.__perkIndex === index) positions.set(index, [scrollX, scrollY]);
  });
  document.addEventListener("click", event => {
    const target = link(event);
    if (!target) return;
    event.preventDefault();
    void go(target.url, "link");
  });
  for (const type of ["pointerover", "pointerdown", "focusin"]) document.addEventListener(type, intent);
  addEventListener("popstate", event => {
    if (restoring) {
      restoring = false;
      return;
    }
    const url = new URL(location.href);
    const next = event.state?.__perkIndex;
    if (!extra?.same(index, next) && current.pathname === url.pathname && current.search === url.search && current.hash !== url.hash) {
      // A browser-owned fragment change should leave the document intact.
      cancelPending();
      positions.set(index, [scrollX, scrollY]);
      current = url;
      index = next ?? index + 1;
      if (next == null) remember();
      else if (positions.has(index)) scrollTo(...positions.get(index));
      changed(true);
      return;
    }
    void go(url, "popstate", {}, next);
  });
}

// Only adopt documents produced by an opted-in Perk page. Other scripts,
// document policies and base URLs require a real browser navigation.
function destination(doc, url) {
  if (!doc.head.querySelector('meta[name="perk-navigation"][content="1"]') ||
      doc.querySelector("base,meta[http-equiv]")) return;
  // Registration is document-scoped and must not run again on a managed visit.
  let scripts = doc.querySelectorAll('script:not(#perk-payload[type="application/json"],[data-perk-sw])');
  // dev:start
  scripts = [...scripts].filter(s => s.getAttribute("src") !== "/_perk/dev.js");
  // dev:end
  if (scripts.length !== 1 || scripts[0].type !== "module") return;
  const src = new URL(scripts[0].getAttribute("src"), url);
  if (!local(src) || !src.pathname.includes("/_perk/assets/")) return;
  return src;
}

function focusPage(id) {
  const node = (id && document.getElementById(id)) || document.querySelector("[autofocus]") || document.querySelector("h1") || document.querySelector("main") || document.body;
  const temporary = node.tabIndex < 0 && !node.hasAttribute("tabindex");
  if (temporary) node.setAttribute("tabindex", "-1");
  node.focus({ preventScroll: true });
  if (temporary) node.addEventListener("blur", () => node.removeAttribute("tabindex"), { once: true });
}

function announce() {
  const region = document.createElement("div");
  region.setAttribute("data-perk-announcer", "");
  region.setAttribute("aria-live", "polite");
  region.setAttribute("aria-atomic", "true");
  region.style.cssText = "position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%)";
  document.body.append(region);
  requestAnimationFrame(() => { region.textContent = document.title || location.pathname; });
}

async function go(url, type, options = {}, next) {
  if (!local(url)) return false;
  const pop = type === "popstate";
  let cancelled = false;
  const visit = { from: new URL(current), to: new URL(url), type };
  for (const guard of active?.before ?? []) guard({ ...visit, cancel() { cancelled = true; } });
  if (cancelled) {
    if (pending) {
      cancelPending();
      changed();
    }
    if (pop) {
      if (next != null && next !== index) {
        restoring = true;
        history.go(index - next);
      } else history.replaceState(history.state, "", current);
    }
    return false;
  }
  // Entry modules may contain arbitrary top-level JS. Never let a previous
  // import execute against a newer DOM while that module is still loading.
  const full = () => {
    if (activating || pop || options.replaceState) location.replace(url.href);
    else location.assign(url.href);
    return false;
  };
  if (activating) return full();
  if (pop && extra?.same(index, next) && (current.pathname === url.pathname || active?.match?.(url))) {
    cancelPending();
    positions.set(index, [scrollX, scrollY]);
    extra.save(active, index);
    current = url;
    index = next;
    changed(true);
    const focus = extra.restore(active, index, true);
    await Promise.resolve();
    if (index !== next || current !== url) return true;
    if (focus || !active.match) focusPage(focus);
    if (positions.has(index)) scrollTo(...positions.get(index));
    if (active.match) arrived(visit);
    return true;
  }
  if (!pop && active?.match?.(url)) {
    if (restoring) return false;
    if (url.href === current.href && !options.replaceState) {
      if (pending) {
        cancelPending();
        changed();
      }
      return true;
    }
    cancelPending();
    active.write(url, {}, options.replaceState);
    arrived(visit);
    return true;
  }
  pending?.controller.abort();
  const controller = new AbortController();
  const id = ++sequence;
  pending = { ...visit, controller };
  changed();
  try {
    const res = await request(url, controller.signal);
    if (id !== sequence) return false;
    if (!res.ok || res.status === 204 || !res.headers.get("content-type")?.startsWith("text/html") ||
        res.headers.has("content-disposition") || res.headers.has("content-security-policy")) return full();
    const html = await res.text();
    if (id !== sequence) return false;
    const final = new URL(res.url);
    final.hash ||= url.hash;
    const doc = new DOMParser().parseFromString(html, "text/html");
    const src = destination(doc, final);
    if (!src) return full();
    const focus = options.keepFocus && document.activeElement?.id;
    const position = [scrollX, scrollY];
    positions.set(index, position);
    activating = { ...visit, to: final };
    extra?.save(active, index);
    globalThis.__perkStop?.();
    extra?.activate(doc);
    active = null;
    if (pop || options.replaceState) {
      index = next ?? index;
      history.replaceState({ ...history.state, __perkIndex: index }, "", final);
    } else {
      history.pushState({ __perkIndex: ++index }, "", final);
      positions.delete(index);
    }
    if (!pop) extra?.reset(index, options.replaceState);
    current = final;
    pending = null;
    const sheets = [...doc.head.querySelectorAll('link[rel="stylesheet"]')].map(sheet =>
      new Promise((resolve, reject) => {
        sheet.onload = resolve;
        sheet.onerror = reject;
      }));
    // DOMParser scripts are inert. Re-evaluate just the compiled page module
    // with a fresh fragment, retaining shared module and HTTP cache identity.
    document.documentElement.replaceWith(doc.documentElement);
    src.hash = "perk-" + id;
    await Promise.all([import(src.href), ...sheets]);
    if (!active) return full();
    const restored = pop && final.href === url.href && extra?.restore(active, index, false);
    await Promise.resolve();
    focusPage(restored || focus);
    const saved = pop ? positions.get(index) : options.noScroll && position;
    if (saved) scrollTo(...saved);
    else {
      const anchor = final.hash && document.getElementById(decodeURIComponent(final.hash.slice(1)));
      if (anchor) anchor.scrollIntoView();
      else scrollTo(0, 0);
    }
    announce();
    const details = activating;
    activating = null;
    arrived(details);
    return true;
  } catch {
    if (id !== sequence) return false;
    pending = null;
    changed();
    return full();
  }
}

function arrived(visit) {
  for (const callback of active.after) {
    try { callback(visit); } catch (error) { queueMicrotask(() => { throw error; }); }
  }
}

function shallow(url, replace, prepare) {
  if (pending || activating || restoring) return;
  prepare(index);
  positions.set(index, [scrollX, scrollY]);
  if (replace) history.replaceState(history.state, "", url);
  else history.pushState({ __perkIndex: ++index }, "", url);
  current = url;
  changed(true);
}

export function startNav(life, extension) {
  extra ??= extension;
  if (!current) install();
  const scope = active = { life, before: new Set(), after: new Set() };
  if (!activating) queueMicrotask(() => {
    if (scope === active) for (const callback of scope.after) callback({ type: "enter", from: null, to: new URL(current) });
  });
  return {
    ...extra?.api(scope, () => scope === active, shallow, () => { cancelPending(); changed(true); }),
    goto: (href, options) => scope === active ? go(new URL(href, location.href), "goto", options) : Promise.resolve(false),
    preloadData,
    beforeNavigate(fn) { scope.before.add(fn); return () => scope.before.delete(fn); },
    afterNavigate(fn) { scope.after.add(fn); return () => scope.after.delete(fn); },
    page: {
      routes(table) {
        if (scope === active) extra.routes(scope, table, current);
      },
      get route() { observe(selection); return scope.view; },
      get url() { observe(); return new URL(current); },
      get state() { observe(); return extra?.state(index) ?? {}; },
    },
    navigating: {
      get from() { observe(progress); return pending?.from ?? null; },
      get to() { observe(progress); return pending?.to ?? null; },
      get type() { observe(progress); return pending?.type ?? null; },
    },
  };
}
