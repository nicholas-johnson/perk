// Adopt SSR blocks, delegate events and update only blocks that read changed state.
// Client loading and navigation live in separate optional modules.

const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (v) => (v == null ? "" : String(v)).replace(/[&<>"']/g, (c) => ESC[c]);
// HTML boolean attributes. Any other attribute stringifies a boolean, so
// aria-pressed={on} is aria-pressed="true" rather than a bare name.
const BOOL = " allowfullscreen async autofocus autoplay checked controls default defer disabled formnovalidate hidden inert ismap itemscope loop multiple muted nomodule novalidate open playsinline readonly required reversed selected ";
const attr = (name, v) =>
  v == null ? "" : typeof v === "boolean" && !BOOL.includes(" " + name.toLowerCase() + " ") ? ` ${name}="${v}"` : v === false ? "" : v === true ? " " + name : ` ${name}="${esc(v)}"`;
// Exported for the parity tests, which render blocks outside a browser.
export { esc, attr };

let notify = () => {};

const boxes = new WeakMap();

// A nested object or array notifies the `$state` name that owns it.
function box(value, key) {
  if (!value || typeof value !== "object" || (typeof Node !== "undefined" && value instanceof Node)) return value;
  const hit = boxes.get(value);
  if (hit) return hit;
  const proxy = new Proxy(value, {
    get(target, prop, receiver) {
      // Keep the proxy as the receiver for iterators and array methods.
      // Array.from(rows) and rows.find(...) must yield reactive row objects.
      return box(Reflect.get(target, prop, receiver), key);
    },
    deleteProperty(target, prop) {
      const had = Object.hasOwn(target, prop);
      const ok = Reflect.deleteProperty(target, prop);
      if (ok && had) notify(key);
      return ok;
    },
    set(target, prop, next) {
      const prev = target[prop];
      target[prop] = next;
      if (!Object.is(prev, next)) notify(key);
      return true;
    },
  });
  boxes.set(value, proxy);
  boxes.set(proxy, proxy);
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
      globalThis.__perkTrack?.(key);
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
  const changed = new Set();
  let seq = 0;
  let owner = null;
  let queued = false;
  const events = new AbortController(), {signal} = events;
  const loader = page.loading?.(page, instances, refresh, signal, esc);
  // dev:start
  // Under `perk dev`, data a replaced copy of this page had loaded. It is
  // shown until a fresh copy arrives, since the resolver may have changed.
  // Lines between dev:start and dev:end are left out of production builds.
  const sources = loader?.sources ?? new Map();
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
      return def.source ? loader.render(def, inst, r) : def.render(inst.scope, r);
    } finally {
      owner = prev;
    }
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
    const walker = document.createTreeWalker(root, 128); // NodeFilter.SHOW_COMMENT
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
        inst = { id: "s" + seq++, key: m[2], scope: page.ssr[m[2]]?.(P, n) ?? {}, kids: new Set(), handlers: new Set() };
        instances.set(inst.id, inst);
        stack.at(-1)?.kids.add(inst.id);
      }
      inst.start = n;
      stack.push(inst);
    }
  }

  // Match keys only among these siblings. Never reuse comment markers:
  // bind() attached the next generation of scope and handler records to
  // the new markers, while dispose() released the previous generation.
  function closing(n) {
    if (n?.nodeType !== 8 || !n.data.startsWith("perk:")) return null;
    const end = "/" + n.data;
    while ((n = n.nextSibling)) if (n.nodeType === 8 && n.data === end) return n;
  }

  const remove = page.remove ?? (n => n.remove());

  function reconcile(parent, cursor, end, first, limit = null) {
    const rows = new Map();
    for (let n = cursor; n && n !== end; n = n.nextSibling) {
      // A nested list owns a separate key namespace.
      const stop = closing(n);
      if (stop) { n = stop; continue; }
      const key = n.dataset?.perkKey;
      if (key != null) rows.set(key, n);
    }
    while (first !== limit) {
      const next = first;
      first = next.nextSibling;
      const stop = closing(next);
      if (stop) {
        first = stop.nextSibling;
        // An earlier sibling may have disappeared, leaving the old
        // cursor just before the nested block.
        let marker = cursor;
        while (marker !== end && !closing(marker)) marker = marker.nextSibling;
        if (marker !== end) {
          while (cursor !== marker) {
            const stale = cursor;
            cursor = cursor.nextSibling;
            remove(stale);
          }
          const previous = closing(marker);
          reconcile(parent, marker.nextSibling, previous, next.nextSibling, stop);
          marker.replaceWith(next);
          cursor = previous.nextSibling;
          previous.replaceWith(stop);
        } else {
          for (let child = next; child !== first; ) {
            const sibling = child.nextSibling;
            parent.insertBefore(child, cursor);
            child = sibling;
          }
        }
        continue;
      }
      const key = next.dataset?.perkKey;
      let old = key == null ? cursor : rows.get(key);
      if (key != null) rows.delete(key);
      // Move a later compatible sibling ahead of an obsolete node.
      else while (old !== end && old.nodeType !== 8 && (old.nodeName !== next.nodeName || old.dataset?.perkKey != null)) old = old.nextSibling;
      if (old && old !== end && old.nodeName === next.nodeName &&
          old.dataset?.perkKey === key && old.dataset?.perkReset === next.dataset?.perkReset &&
          old.nodeType !== 8) {
        if (old !== cursor) {
          if (parent.moveBefore) parent.moveBefore(old, cursor);
          else parent.insertBefore(old, cursor);
        }
        if (next.nodeType === 3) {
          if (old.data !== next.data) old.data = next.data;
        } else {
          for (const name of page.life?.attributes(old, next) ?? old.getAttributeNames()) {
            if (!next.hasAttribute(name)) old.removeAttribute(name);
          }
          for (const a of next.attributes) {
            if (old.getAttribute(a.name) !== a.value) old.setAttribute(a.name, a.value);
          }
          // Attributes update the defaults of dirty controls. Only bindings
          // own the live value, so ordinary form edits survive source refresh.
          if (next.hasAttribute("data-perk-bound")) {
            if (next.type === "checkbox") old.checked = next.checked;
            else if (old.value !== next.value) old.value = next.value;
          }
          reconcile(old, old.firstChild, null, next.firstChild);
        }
        cursor = old.nextSibling;
      } else if (cursor !== end && cursor?.hasAttribute?.("data-perk-reset") && next.hasAttribute?.("data-perk-reset")) {
        parent.insertBefore(next, cursor);
        remove(cursor);
        cursor = next.nextSibling;
      } else {
        parent.insertBefore(next, cursor);
      }
    }
    while (cursor && cursor !== end) {
      const stale = cursor;
      cursor = cursor.nextSibling;
      remove(stale);
    }
  }

  function rerender(inst) {
    const patch = page.blocks[inst.key].patch;
    if (patch) return patch(inst.start.nextSibling);
    dispose(inst);
    // Parse in an inert template. createContextualFragment can execute
    // script tags when moved to the active document.
    const tpl = document.createElement("template");
    const svg = inst.start.parentNode instanceof SVGElement;
    const html = render(inst);
    tpl.innerHTML = svg ? "<svg>" + html + "</svg>" : html;
    const fragment = svg ? tpl.content.firstChild : tpl.content;
    bind(fragment);
    const focused = document.activeElement;
    const from = focused?.selectionStart, to = focused?.selectionEnd;
    reconcile(inst.end.parentNode, inst.start.nextSibling, inst.end, fragment.firstChild);
    // Fallback for browsers without atomic moveBefore.
    if (focused?.isConnected && document.activeElement !== focused) {
      focused.focus({ preventScroll: true });
      if (from != null) focused.setSelectionRange(from, to);
    }
  }

  function refresh(match, keys = new Set()) {
    const targets = [...instances.values()].filter((i) => i.start?.isConnected && match(i));
    targets.sort((a, b) => (a.start.compareDocumentPosition(b.start) & 4 ? -1 : 1)); // DOCUMENT_POSITION_FOLLOWING
    // An outer block re-renders its children, which drops them from `instances`.
    for (const t of targets) if (instances.has(t.id)) rerender(t);
    page.life?.update(keys);
  }

  notify = (key) => {
    changed.add(key);
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      if (signal.aborted) return;
      const keys = new Set(changed);
      changed.clear();
      refresh((i) => page.blocks[i.key].deps.some((d) => keys.has(d)), keys);
    });
  };

  function handler(id) {
    if (handlers.has(id)) return handlers.get(id);
    // One function for every row. The clicked element's data-perk-row carries
    // the loop values that row rendered, merged in before the factory runs.
    const factory = page.handlers[id];
    const fn = function (ev) {
      const c = page.ssr[id]?.(P) ?? {};
      const raw = this?.dataset?.perkRow;
      if (raw) Object.assign(c, JSON.parse(raw));
      const inner = factory?.(c, true);
      return typeof inner === "function" ? inner.call(this, ev) : inner;
    };
    handlers.set(id, fn);
    return fn;
  }

  for (const type of page.events) {
    document.addEventListener(
      type,
      (ev) => {
        for (const el of ev.composedPath()) {
          if (ev.cancelBubble) break;
          const spec = el.dataset?.perkOn;
          if (!spec) continue;
          for (const part of spec.split(" ")) {
            const [t, id] = part.split(":");
            if (t !== type) continue;
            const fn = handler(id);
            if (typeof fn === "function") fn.call(el, ev);
          }
        }
      },
      { capture: true, signal },
    );
  }

  globalThis.__perkStop = () => {
    if (signal.aborted) return;
    events.abort();
    page.life?.destroy();
  };

  bind(document.body);
  page.life?.mount(handler);
  page.enhance?.(signal);
  loader?.initial();
  // dev:start
  if (dev) {
    // Show carried data in place of the loading regions while it refetches.
    refresh((i) => [...sources.values()].some((st) => st.name === page.blocks[i.key].source && st.data !== undefined));
    // Hands the page to the dev client, which may restore earlier state.
    dev.attach({
      state: $s,
      sources,
      stop: globalThis.__perkStop,
    });
  }
  // dev:end
}
