// Adopt SSR blocks, delegate events and update only blocks that read changed state.
// Client loading and navigation live in separate optional modules.

const ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ESC[c]);
// HTML boolean attributes. Any other attribute stringifies a boolean, so
// aria-pressed={on} is aria-pressed="true" rather than a bare name.
const BOOL = " allowfullscreen async autofocus autoplay checked controls default defer disabled formnovalidate hidden inert ismap itemscope loop multiple muted nomodule novalidate open playsinline readonly required reversed selected ";
function attr(name, v, el) {
  const boolean = typeof v === "boolean" && BOOL.includes(" " + name.toLowerCase() + " ");
  if (v == null || (boolean && !v)) {
    if (el) el.removeAttribute(name);
    return "";
  }
  if (!el) return boolean ? " " + name : ` ${name}="${esc(v)}"`;
  const value = boolean ? "" : String(v);
  if (el.getAttribute(name) !== value) el.setAttribute(name, value);
}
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
      if (ok && had) notify(key, proxy, prop);
      return ok;
    },
    set(target, prop, next) {
      const prev = target[prop];
      target[prop] = next;
      if (!Object.is(prev, next)) notify(key, proxy, prop);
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
  const doc = document, payload = doc.getElementById("perk-payload");
  const P = payload ? JSON.parse(payload.textContent) : { s: {} };
  const instances = new Map(), handlers = new Map();
  let changed = new Set(), seq = 0, owner, lookup;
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

  // keyed:start
  // Index after adoption or a structural change, when reconciliation has
  // chosen the live wrappers. Child blocks and closures belong to their row.
  const dependents = new Map(), pending = new Set();
  let writes = [];

  function indexRows() {
    for (const inst of pending) {
      const [list, field] = page.blocks[inst.key].keyed;
      const items = $s[list];
      if (!Array.isArray(items)) continue;
      const byKey = new Map(), byRow = new Map(), slots = [];
      let el = sibling(inst.start);
      for (const row of items) {
        const key = row?.[field];
        if (key == null || el === inst.end || !el || rowKey(el) !== String(key) || byKey.has(String(key))) break;
        const slot = { el, key, row, index: slots.length, kids: new Set(), handlers: new Set() };
        byKey.set(String(key), slot);
        byRow.set(row, slot);
        slots.push(slot);
        el = sibling(el);
      }
      // Duplicate keys, invalid markup and missing keys use reconciliation.
      if (slots.length !== items.length || el !== inst.end) continue;
      inst.rows = { items, slots, byKey, byRow, field };
      for (const id of inst.kids) {
        let node = instances.get(id).start.parentElement;
        while (node && node.parentNode !== inst.start.parentNode) node = node.parentElement;
        const slot = byKey.get(node && rowKey(node));
        if (slot && slot.el === node) {
          slot.kids.add(id);
          inst.kids.delete(id);
        }
      }
      if (inst.handlers.size) for (const slot of slots) {
        for (const node of slot.el.querySelectorAll("[data-perk-on]")) {
          for (const part of node.dataset.perkOn.split(" ")) {
            const id = part.split(":")[1];
            if (inst.handlers.delete(id)) slot.handlers.add(id);
          }
        }
      }
    }
    pending.clear();
  }

  lookup = (list, field, key) => {
    const items = $s[list];
    for (const inst of dependents.get(list) ?? []) {
      const ix = inst.rows;
      if (ix && ix.items === items && ix.field === field) {
        const slot = ix.byKey.get(String(key));
        if (slot && items[slot.index]?.[field] === key) return items[slot.index];
      }
    }
    return items.find(row => row[field] === key);
  };

  function patchRows(keys) {
    const changes = writes;
    writes = [];
    if (keys.size !== 1) return false;
    const list = keys.values().next().value, items = $s[list];
    const patches = new Map(), simple = [];
    // Validate the whole batch before changing the DOM. A splice, rekey,
    // aliased nested write or whole-array assignment needs a regular refresh.
    for (const inst of dependents.get(list) ?? []) {
      if (!inst.start?.isConnected) continue;
      const def = page.blocks[inst.key];
      if (def.patch) { simple.push(inst); continue; }
      const ix = inst.rows;
      if (!ix || ix.items !== items || ix.slots.length !== items.length) return false;
      for (const [target, prop] of changes) {
        const slot = target === items ? ix.slots[prop] : ix.byRow.get(target);
        if (!slot?.el?.isConnected) return false;
        if (patches.has(slot)) continue;
        const row = items[slot.index];
        if (row?.[ix.field] !== slot.key) return false;
        patches.set(slot, { inst, ix, row });
      }
    }
    if (!patches.size) return false;
    const old = [], fresh = [];
    for (const [slot, { inst, ix, row }] of patches) {
      const el = slot.el;
      if (page.life) old.push(...el.querySelectorAll('[data-perk-on*="@mount:"]'));
      if (row !== slot.row) {
        ix.byRow.delete(slot.row);
        slot.row = row;
        ix.byRow.set(row, slot);
      }
      dispose(slot);
      const tpl = doc.createElement("template");
      tpl.innerHTML = render(inst, slot);
      const wrapper = tpl.content.firstChild;
      bind(wrapper);
      reconcile(el, el.firstChild, null, wrapper.firstChild);
      if (page.life) fresh.push(...el.querySelectorAll('[data-perk-on*="@mount:"]'));
    }
    for (const inst of simple) if (instances.has(inst.id)) rerender(inst);
    indexRows();
    page.life?.update(keys, old, fresh);
    return true;
  }
  // keyed:end

  function instance(prefix, key, scope) {
    const inst = { id: prefix + seq++, key, scope, kids: new Set(), handlers: new Set() };
    instances.set(inst.id, inst);
    // keyed:start
    const def = page.blocks[key];
    if (def.keyed) pending.add(inst);
    for (const name of def.deps) {
      if (!dependents.has(name)) dependents.set(name, new Set());
      dependents.get(name).add(inst);
    }
    // keyed:end
    return inst;
  }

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
      const inst = instance("i", key, c);
      owner?.kids.add(inst.id);
      return `<!--perk:${inst.id}-->${render(inst)}<!--/perk:${inst.id}-->`;
    },
  };

  function render(inst, slot) {
    const def = page.blocks[inst.key], prev = owner;
    owner = slot ?? inst;
    try {
      // keyed:start
      if (slot) return def.render(inst.scope, r, [[slot.index, slot.row]]);
      // keyed:end
      return def.source ? loader.render(def, inst, r) : def.render(inst.scope, r);
    } finally {
      owner = prev;
    }
  }

  function dispose(inst) {
    // keyed:start
    if (inst.rows) {
      for (const slot of inst.rows.slots) dispose(slot);
      inst.rows = null;
    }
    // keyed:end
    for (const id of inst.kids) {
      const kid = instances.get(id);
      if (kid) {
        dispose(kid);
        // keyed:start
        pending.delete(kid);
        for (const name of page.blocks[kid.key].deps) dependents.get(name).delete(kid);
        // keyed:end
      }
      instances.delete(id);
    }
    inst.kids.clear();
    for (const h of inst.handlers) handlers.delete(h);
    inst.handlers.clear();
  }

  // Finds block markers under `root`. Runtime blocks already exist; server
  // rendered ones are adopted with the scope the compiler described.
  function bind(root) {
    const walker = doc.createTreeWalker(root, 128), stack = []; // SHOW_COMMENT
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
        inst = instance("s", m[2], page.ssr[m[2]]?.(P, n) ?? {});
        stack.at(-1)?.kids.add(inst.id);
      }
      inst.start = n;
      stack.push(inst);
    }
  }

  // Match keys only among these siblings. Never reuse comment markers:
  // bind() attached the next generation of scope and handler records to
  // the new markers, while dispose() released the previous generation.
  const sibling = n => n.nextSibling;
  const rowKey = n => n.dataset?.perkKey;
  const resetKey = n => n.dataset?.perkReset;

  function closing(n) {
    if (n?.nodeType !== 8 || !n.data.startsWith("perk:")) return null;
    const end = "/" + n.data;
    while ((n = sibling(n))) if (n.nodeType === 8 && n.data === end) return n;
  }

  const remove = page.remove ?? (n => n.remove());

  function reconcile(parent, cursor, end, first, limit = null) {
    const rows = new Map();
    for (let n = cursor; n && n !== end; n = sibling(n)) {
      // A nested list owns a separate key namespace.
      const stop = closing(n);
      if (stop) { n = stop; continue; }
      const key = rowKey(n);
      if (key != null) rows.set(key, n);
    }
    while (first !== limit) {
      const next = first;
      first = sibling(next);
      const stop = closing(next);
      if (stop) {
        first = sibling(stop);
        // An earlier sibling may have disappeared, leaving the old
        // cursor just before the nested block.
        let marker = cursor;
        while (marker !== end && !closing(marker)) marker = sibling(marker);
        if (marker !== end) {
          while (cursor !== marker) {
            const stale = cursor;
            cursor = sibling(cursor);
            remove(stale);
          }
          const previous = closing(marker);
          reconcile(parent, sibling(marker), previous, sibling(next), stop);
          marker.replaceWith(next);
          cursor = sibling(previous);
          previous.replaceWith(stop);
        } else {
          for (let child = next; child !== first; ) {
            const after = sibling(child);
            parent.insertBefore(child, cursor);
            child = after;
          }
        }
        continue;
      }
      const key = rowKey(next);
      let old = key == null ? cursor : rows.get(key);
      if (key != null) rows.delete(key);
      // Move a later compatible sibling ahead of an obsolete node.
      else while (old !== end && old.nodeType !== 8 && (old.nodeName !== next.nodeName || rowKey(old) != null)) old = sibling(old);
      if (old && old !== end && old.nodeName === next.nodeName &&
          rowKey(old) === key && resetKey(old) === resetKey(next) &&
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
          for (const a of next.attributes) attr(a.name, a.value, old);
          // Attributes update the defaults of dirty controls. Only bindings
          // own the live value, so ordinary form edits survive source refresh.
          if (next.hasAttribute("data-perk-bound")) {
            if (next.type === "checkbox") old.checked = next.checked;
            else if (old.value !== next.value) old.value = next.value;
          }
          reconcile(old, old.firstChild, null, next.firstChild);
        }
        cursor = sibling(old);
      } else {
        parent.insertBefore(next, cursor);
        if (cursor !== end && resetKey(cursor) != null && resetKey(next) != null) {
          remove(cursor);
          cursor = sibling(next);
        }
      }
    }
    while (cursor && cursor !== end) {
      const stale = cursor;
      cursor = sibling(cursor);
      remove(stale);
    }
  }

  // A direct text update needs the same expression as render, without
  // escaping for HTML. Empty SSR text starts with adjacent comment markers.
  const raw = { esc: v => v };
  function rerender(inst) {
    const def = page.blocks[inst.key], node = sibling(inst.start);
    if (def.patch === "text") {
      const value = String(def.render(inst.scope, raw) ?? "");
      if (node === inst.end) {
        if (value) node.before(value);
      } else if (node.data !== value) node.data = value;
      return;
    }
    if (def.patch) return def.patch(node, inst.scope, attr);
    dispose(inst);
    // keyed:start
    if (def.keyed) pending.add(inst);
    // keyed:end
    // Parse in an inert template. createContextualFragment can execute
    // script tags when moved to the active document.
    const tpl = doc.createElement("template"),
      svg = inst.start.parentNode instanceof SVGElement, html = render(inst);
    tpl.innerHTML = svg ? "<svg>" + html + "</svg>" : html;
    const fragment = svg ? tpl.content.firstChild : tpl.content;
    bind(fragment);
    const focused = doc.activeElement,
      from = focused?.selectionStart, to = focused?.selectionEnd;
    reconcile(inst.end.parentNode, node, inst.end, fragment.firstChild);
    // Even atomic moves can collapse a selection without blurring.
    if (focused?.isConnected) {
      if (doc.activeElement !== focused) focused.focus({ preventScroll: true });
      if (from != null && (from !== focused.selectionStart || to !== focused.selectionEnd))
        focused.setSelectionRange(from, to);
    }
  }

  function refresh(match, keys = new Set()) {
    const targets = [...instances.values()].filter((i) => i.start?.isConnected && match(i));
    targets.sort((a, b) => (a.start.compareDocumentPosition(b.start) & 4 ? -1 : 1)); // DOCUMENT_POSITION_FOLLOWING
    // An outer block re-renders its children, which drops them from `instances`.
    for (const t of targets) if (instances.has(t.id)) rerender(t);
    // keyed:start
    indexRows();
    // keyed:end
    page.life?.update(keys);
  }

  notify = (key, target, prop) => {
    // keyed:start
    writes.push([target, prop]);
    // keyed:end
    const queued = changed.size;
    changed.add(key);
    if (queued) return;
    queueMicrotask(() => {
      if (signal.aborted) return;
      const keys = changed;
      changed = new Set();
      // keyed:start
      if (patchRows(keys)) return;
      // keyed:end
      refresh((i) => page.blocks[i.key].deps.some((d) => keys.has(d)), keys);
    });
  };

  function handler(id) {
    if (handlers.has(id)) return handlers.get(id);
    // One function for every row. The clicked element's data-perk-row carries
    // the loop values that row rendered, merged in before the factory runs.
    const fn = function (ev) {
      const c = page.ssr[id]?.(P) ?? {}, raw = this?.dataset?.perkRow;
      if (raw) Object.assign(c, JSON.parse(raw));
      const inner = page.handlers[id]?.(c, lookup);
      return typeof inner === "function" ? inner.call(this, ev) : inner;
    };
    handlers.set(id, fn);
    return fn;
  }

  for (const type of page.events) {
    doc.addEventListener(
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
  // keyed:start
  indexRows();
  // keyed:end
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
