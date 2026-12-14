// Perk browser runtime. Shared by every interactive route.
//
// The server renders the whole page. This module adopts the blocks the
// compiler marked with <!--perk:key--> comments, delegates events to the
// handlers named in data-perk-on, and re-renders a block when state it reads
// changes or when the client-loaded source it shows arrives from the page's
// __data.json. Server-loaded data is inline in perk-payload.

const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (v) => (v == null ? "" : String(v)).replace(/[&<>"']/g, (c) => ESC[c]);
// HTML boolean attributes. Any other attribute stringifies a boolean, so
// aria-pressed={on} is aria-pressed="true" rather than a bare name.
const BOOL = " allowfullscreen async autofocus autoplay checked controls default defer disabled formnovalidate hidden inert ismap itemscope loop multiple muted nomodule novalidate open playsinline readonly required reversed selected ";
const attr = (name, v) =>
  v == null ? "" : typeof v === "boolean" && !BOOL.includes(" " + name.toLowerCase() + " ") ? ` ${name}="${v}"` : v === false ? "" : v === true ? " " + name : ` ${name}="${esc(v)}"`;
const LOADING = '<p class="perk-loading" aria-busy="true">Loading…</p>';

// Exported for the parity tests, which render blocks outside a browser.
export { esc, attr, LOADING };

let notify = () => {};

const boxes = new WeakMap();

// A nested object or array notifies the `$state` name that owns it.
function box(value, key) {
  if (!value || typeof value !== "object") return value;
  const hit = boxes.get(value);
  if (hit) return hit;
  const proxy = new Proxy(value, {
    get(target, prop, receiver) {
      const current = Reflect.get(target, prop, receiver);
      if (typeof current === "function") {
        return (...args) => {
          const out = current.apply(target, args);
          if (prop === "push" || prop === "pop" || prop === "shift" || prop === "unshift" || prop === "splice" || prop === "sort" || prop === "reverse") notify(key);
          return out;
        };
      }
      return box(current, key);
    },
    set(target, prop, next) {
      const prev = target[prop];
      target[prop] = next;
      if (!Object.is(prev, next)) notify(key);
      return true;
    },
  });
  boxes.set(value, proxy);
  return proxy;
}

/** Reactive page state. Assigning a property, or changing an array or object it holds, schedules an update. */
export function state(init) {
  return new Proxy(init, {
    set(target, key, value) {
      if (!Object.is(target[key], value)) {
        target[key] = value;
        notify(key);
      }
      return true;
    },
    get(target, key) {
      return box(target[key], key);
    },
  });
}

export function start($s, page) {
  globalThis.__perkStop?.();
  const payload = document.getElementById("perk-payload");
  const P = payload ? JSON.parse(payload.textContent) : { s: {} };
  const instances = new Map(); // id -> { id, key, scope, start, end, kids, handlers }
  const handlers = new Map(); // handler id -> function
  const sources = new Map(); // query -> { name, args, status, data }
  const changed = new Set();
  let seq = 0;
  let owner = null;
  let queued = false;
  let stopped = false;
  const listening = new AbortController();
  // dev:start
  // Under `perk dev`, data a replaced copy of this page had loaded. It is
  // shown until a fresh copy arrives, since the resolver may have changed.
  // Lines between dev:start and dev:end are left out of production builds.
  const dev = globalThis.__rkDev;
  for (const [q, data] of dev?.carried() ?? []) sources.set(q, { name: new URLSearchParams(q).get("__only"), q, status: "stale", data });
  // dev:end

  const r = {
    esc,
    attr,
    csrf: () => P.csrf ?? "",
    on(type, key, c) {
      const id = "#" + seq++;
      handlers.set(id, page.handlers[key](c));
      owner?.handlers.add(id);
      return `${type}:${id}`;
    },
    block(key, c) {
      const inst = { id: "i" + seq++, key, scope: c, kids: new Set(), handlers: new Set() };
      instances.set(inst.id, inst);
      owner?.kids.add(inst.id);
      return `<!--perk:${inst.id}-->${render(inst)}<!--/perk:${inst.id}-->`;
    },
  };

  function render(inst) {
    const def = page.blocks[inst.key];
    const prev = owner;
    owner = inst;
    try {
      if (!def.source) return def.render(inst.scope, r);
      const st = load(def.source, def.args?.(inst.scope), false);
      let h = "";
      if (st.data !== undefined) h += def.render({ ...inst.scope, [def.bind]: st.data }, r);
      else if (st.status === "loading") h += LOADING;
      if (st.status === "error") {
        h += `<p class="perk-error" role="alert">Couldn't load this. <button type="button" data-perk-retry="${esc(st.q)}">Retry</button></p>`;
      }
      return h;
    } finally {
      owner = prev;
    }
  }

  // GET {page}/__data.json?{page query, $state args}&__only=name
  function load(name, args, force) {
    const q = new URLSearchParams(location.search);
    for (const k of [...q.keys()]) if (k.startsWith("__")) q.delete(k);
    for (const [k, v] of Object.entries(args ?? {})) v == null ? q.delete(k) : q.set(k, v);
    q.set("__only", name);
    const key = q + "";
    let st = sources.get(key);
    if (st && !force && st.status !== "stale") return st;
    st = { name, args, q: key, status: "loading", data: st?.data };
    sources.set(key, st);
    fetch(location.pathname.replace(/\/$/, "") + "/__data.json?" + key, {
      credentials: "same-origin",
      headers: { accept: "application/json" },
    })
      .then((res) => (res.ok ? res.json() : Promise.reject(new Error("HTTP " + res.status))))
      .then(
        (p) => {
          st.status = "ready";
          st.data = p.s[name];
        },
        () => {
          st.status = "error";
        },
      )
      .then(() => stopped || refresh((i) => page.blocks[i.key].source === name));
    return st;
  }

  function dispose(inst) {
    for (const id of inst.kids) {
      const kid = instances.get(id);
      if (kid) dispose(kid);
      instances.delete(id);
    }
    inst.kids.clear();
    for (const h of inst.handlers) handlers.delete(h);
    inst.handlers.clear();
  }

  // Finds block markers under `root`. Runtime blocks already exist; server
  // rendered ones are adopted with the scope the compiler described.
  function bind(root) {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_COMMENT);
    const stack = [];
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const m = /^(\/?)perk:(\w+)$/.exec(n.data);
      if (!m) continue;
      if (m[1]) {
        const inst = stack.pop();
        if (inst) inst.end = n;
        continue;
      }
      let inst = instances.get(m[2]);
      if (!inst) {
        inst = { id: "s" + seq++, key: m[2], scope: page.ssr[m[2]]?.(P) ?? {}, kids: new Set(), handlers: new Set() };
        instances.set(inst.id, inst);
        stack.at(-1)?.kids.add(inst.id);
      }
      inst.start = n;
      stack.push(inst);
    }
  }

  function inside(inst, node) {
    for (let n = inst.start?.nextSibling; n && n !== inst.end; n = n.nextSibling) {
      if (n === node || n.contains?.(node)) return true;
    }
    return false;
  }

  function captureFocus(inst) {
    const el = document.activeElement;
    if (!el || el === document.body || !inside(inst, el)) return null;
    const keyed = el.closest?.("[data-perk-key]");
    return {
      key: keyed && inside(inst, keyed) ? keyed.getAttribute("data-perk-key") : null,
      tag: el.tagName,
      name: el.getAttribute?.("name"),
      start: el.selectionStart,
      end: el.selectionEnd,
    };
  }

  function restoreFocus(inst, saved) {
    if (!saved) return;
    let root = null;
    if (saved.key != null) {
      const want = saved.key;
      for (let n = inst.start.nextSibling; n && n !== inst.end; n = n.nextSibling) {
        if (n.nodeType === 1 && n.getAttribute("data-perk-key") === want) root = n;
        else root = n.querySelector?.(`[data-perk-key="${CSS.escape(want)}"]`) ?? null;
        if (root) break;
      }
    }
    const scope = root || inst.start.parentNode;
    const found = [...scope.querySelectorAll(saved.tag)].find((el) => inside(inst, el) && (saved.name == null || el.getAttribute("name") === saved.name));
    if (!found) return;
    found.focus();
    if (typeof saved.start === "number") {
      try {
        found.setSelectionRange(saved.start, saved.end);
      } catch {
        /* not a text control */
      }
    }
  }

  function rerender(inst) {
    const saved = captureFocus(inst);
    dispose(inst);
    const tpl = document.createElement("template");
    tpl.innerHTML = render(inst);
    bind(tpl.content);
    for (let n = inst.start.nextSibling; n && n !== inst.end; ) {
      const next = n.nextSibling;
      n.remove();
      n = next;
    }
    inst.end.parentNode.insertBefore(tpl.content, inst.end);
    restoreFocus(inst, saved);
  }

  // `reload("name")` in a handler fetches that client source again.
  // Rows already on the page stay if the request fails.
  function reload(name) {
    let matched = false;
    for (const inst of instances.values()) {
      const def = page.blocks[inst.key];
      if (def?.source !== name) continue;
      matched = true;
      load(name, def.args?.(inst.scope), true);
    }
    if (!matched) load(name, undefined, true);
  }
  globalThis.__perkReload = reload;

  function refresh(match) {
    const targets = [...instances.values()].filter((i) => i.start?.isConnected && match(i));
    targets.sort((a, b) => (a.start.compareDocumentPosition(b.start) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
    // An outer block re-renders its children, which drops them from `instances`.
    for (const t of targets) if (instances.has(t.id)) rerender(t);
  }

  notify = (key) => {
    changed.add(key);
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      if (stopped) return;
      const keys = new Set(changed);
      changed.clear();
      refresh((i) => page.blocks[i.key].deps.some((d) => keys.has(d)));
    });
  };

  function handler(id) {
    if (handlers.has(id)) return handlers.get(id);
    // One function for every row. The clicked element's data-perk-row carries
    // the loop values that row rendered, merged in before the factory runs.
    const factory = page.handlers[id];
    const fn = function (ev) {
      const c = { ...(page.ssr[id]?.(P) ?? {}) };
      const raw = this?.getAttribute?.("data-perk-row");
      if (raw) Object.assign(c, JSON.parse(raw));
      const inner = factory?.(c);
      return typeof inner === "function" ? inner.call(this, ev) : inner;
    };
    handlers.set(id, fn);
    return fn;
  }

  for (const type of page.events) {
    document.addEventListener(
      type,
      (ev) => {
        for (let el = ev.target; el && el !== document; el = el.parentNode) {
          const spec = el.getAttribute?.("data-perk-on");
          if (!spec) continue;
          for (const part of spec.split(" ")) {
            const [t, id] = part.split(":");
            if (t !== type) continue;
            const fn = handler(id);
            if (typeof fn === "function") fn.call(el, ev);
          }
        }
      },
      { capture: true, signal: listening.signal },
    );
  }

  document.addEventListener("click", (ev) => {
    const st = sources.get(ev.target.closest?.("[data-perk-retry]")?.getAttribute("data-perk-retry"));
    if (st) load(st.name, st.args, true) && refresh((i) => page.blocks[i.key].source === st.name);
  }, { signal: listening.signal });

  globalThis.__perkStop = () => {
    stopped = true;
    listening.abort();
  };

  bind(document.body);
  // Server-rendered client sources show a loading region; fetch them now.
  for (const inst of instances.values()) {
    const def = page.blocks[inst.key];
    if (def.source) load(def.source, def.args?.(inst.scope), false);
  }
  // dev:start
  if (dev) {
    // Show carried data in place of the loading regions while it refetches.
    refresh((i) => [...sources.values()].some((st) => st.name === page.blocks[i.key].source && st.data !== undefined));
    // Hands the page to the dev client, which may restore earlier state.
    dev.attach({
      state: $s,
      sources,
      stop() {
        stopped = true;
        listening.abort();
      },
    });
  }
  // dev:end
}

// `export const navigate = true` on a page. A same-origin link fetches the
// next document, swaps `[data-perk-outlet]` (or `<main>`, or the body) and
// updates history. The layout outside the outlet stays.
export function startNav() {
  function outlet() {
    return document.querySelector("[data-perk-outlet]") || document.querySelector("main") || document.body;
  }
  async function go(url, push) {
    let res;
    try {
      res = await fetch(url, { headers: { accept: "text/html" }, credentials: "same-origin" });
    } catch {
      location.href = url.href;
      return;
    }
    if (!res.ok) {
      location.href = url.href;
      return;
    }
    const html = await res.text();
    const doc = new DOMParser().parseFromString(html, "text/html");
    const next = doc.querySelector("[data-perk-outlet]") || doc.querySelector("main") || doc.body;
    const current = outlet();
    if (current === document.body) {
      document.body.replaceChildren(...next.childNodes);
    } else {
      current.replaceWith(next);
    }
    document.title = doc.title;
    if (push) history.pushState({}, "", url.pathname + url.search + url.hash);
    const script = [...doc.querySelectorAll("script[type=module][src]")].at(-1);
    if (script) {
      const tag = document.createElement("script");
      tag.type = "module";
      tag.src = script.getAttribute("src");
      document.body.appendChild(tag);
    }
  }
  document.addEventListener("click", (ev) => {
    const a = ev.target.closest?.("a[href]");
    if (!a || a.target || a.hasAttribute("download") || ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0) return;
    let url;
    try {
      url = new URL(a.href, location.href);
    } catch {
      return;
    }
    if (url.origin !== location.origin) return;
    ev.preventDefault();
    go(url, true);
  });
  addEventListener("popstate", () => go(new URL(location.href), false));
}
