// Linked only by pages using persistent regions, shallow state or snapshots.
// History stores the integer index only. Values and snapshots stay in this tab.
const entries = new Map(), layouts = new Map();
const marker = "[data-perk-persist]", outlet = "[data-perk-outlet]";
const identity = doc => doc.head.querySelector('meta[name="perk-identity"]')?.content ?? "";
let owner = identity(document), cleared = false;

function dispose(layout) {
  layout.dispose?.();
  layout.cache.clear();
}

function clear() {
  entries.clear();
  for (const layout of layouts.values()) dispose(layout);
  layouts.clear();
  cleared = true;
}

// Compare the original server markup, ignoring only the designated outlet.
// Never transplant stale attributes, tokens, data or handler IDs over a
// changed server response. Duplicate and nested keys are not reusable.
function regions(doc) {
  const result = new Map();
  for (const node of doc.body.querySelectorAll(marker)) {
    const key = node.dataset.perkPersist;
    if (!key || node.parentElement.closest(marker)) continue;
    if (result.has(key)) {
      result.set(key, null);
      continue;
    }
    const template = node.cloneNode(true);
    const slots = template.querySelectorAll(outlet);
    if (slots.length > 1) continue;
    slots[0]?.replaceChildren();
    result.set(key, { node, template, cache: new Map() });
  }
  return result;
}

function activate(doc) {
  const next = identity(doc);
  if (next !== owner) clear();
  owner = next;
  cleared = false;
  const incoming = regions(doc);
  for (const [key, old] of layouts) {
    const region = incoming.get(key);
    const slot = region?.node.querySelector(outlet);
    const previous = old.node.querySelector(outlet);
    if (region && old.node.isConnected && (!slot || previous) && old.template.isEqualNode(region.template)) {
      if (slot) previous.replaceWith(slot);
      region.node.replaceWith(old.node);
      incoming.set(key, old);
    } else dispose(old);
  }
  layouts.clear();
  for (const [key, region] of incoming) if (region) layouts.set(key, region);
}
activate(document);

function entry(i) {
  if (!entries.has(i)) entries.set(i, { group: {}, state: {} });
  return entries.get(i);
}

function save(scope, i) {
  if (cleared || !scope) return;
  const item = entry(i);
  item.focus = document.activeElement?.id;
  if (scope.snapshot) item.data = structuredClone(scope.snapshot.capture());
}

// Static segments stay literal, even if an encoded value looks like a
// placeholder. Decode each parameter separately so it cannot consume a slash.
const matchers = {
  uuid: /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i,
  int: /^\d+$/,
  alpha: /^[a-z]+$/i,
};

function routes(scope, table, current) {
  const patterns = Object.entries(table).map(([name, path]) => {
    if (!path.startsWith("/") || /[?#]/.test(path)) throw new TypeError("Expected an absolute route path");
    const keys = new Set();
    return [name, path.split("/").map(part => {
      if (!part.startsWith("[")) return decodeURIComponent(part);
      const param = /^\[(\w+)(?:=(uuid|int|alpha))?\]$/.exec(part);
      if (!param || keys.has(param[1])) throw new TypeError("Invalid route parameter " + part);
      keys.add(param[1]);
      return { key: param[1], test: matchers[param[2]] ?? /^[^/]+$/ };
    })];
  });
  function match(url) {
    if (cleared) return;
    let parts;
    try { parts = url.pathname.split("/").map(decodeURIComponent); } catch { return; }
    for (const [name, pattern] of patterns) {
      if (parts.length !== pattern.length) continue;
      const params = Object.create(null);
      if (pattern.every((part, i) => {
        if (typeof part === "string") return part === parts[i];
        if (!part.test.test(parts[i])) return false;
        params[part.key] = parts[i];
        return true;
      })) return Object.freeze({ name, pathname: url.pathname, params: Object.freeze(params) });
    }
  }
  const view = match(current);
  if (!view) throw new TypeError("The current path must match a declared route");
  Object.assign(scope, { match, view });
}

export const extensions = {
  routes,
  save,
  activate,
  same(i, next) {
    return entries.has(i) && entries.get(i).group === entries.get(next)?.group;
  },
  reset(i, replace) {
    for (const key of entries.keys()) if (replace ? key === i : key >= i) entries.delete(key);
  },
  state(i) { return entries.get(i)?.state ?? {}; },
  restore(scope, i, shallow) {
    const item = entries.get(i);
    if (!item) return;
    if (scope.snapshot && "data" in item) scope.snapshot.restore(structuredClone(item.data));
    if (shallow || scope.snapshot) return item.focus;
  },
  api(scope, alive, change, changed) {
    function layout(key) {
      const region = alive() && layouts.get(key);
      if (!region) throw new Error("Missing persistent layout: " + key);
      return region;
    }
    function write(href, value, replace) {
      if (!alive() || cleared) return;
      const url = new URL(href || location.href, location.href);
      if (url.origin !== location.origin || (url.pathname !== location.pathname && !scope.match?.(url)) || url.username || url.password) {
        throw new TypeError("Expected a same-origin URL on the current path or a declared route");
      }
      const state = structuredClone(value);
      change(url, replace, i => {
        const item = entry(i);
        if (replace) item.state = state;
        else {
          save(scope, i);
          extensions.reset(i + 1, false);
          entries.set(i + 1, { group: item.group, state });
        }
      });
    }
    scope.write = write;
    return {
      pushState: (href, value) => write(href, value, false),
      replaceState: (href, value) => write(href, value, true),
      snapshot(callbacks) { scope.snapshot = callbacks; },
      layout,
      layoutCache: key => layout(key).cache,
      clearNavigation() {
        if (alive()) {
          clear();
          changed();
        }
      },
    };
  },
};
