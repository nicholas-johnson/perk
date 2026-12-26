// Imported only on routes with hooks, refs or element actions. A fresh
// instance belongs to each page, even when the module itself is cached.
export function lifecycle() {
  const attributes = new WeakMap();
  const mounts = [], cleanup = [], effects = new Set(), attached = new Map();
  let handler, owner = cleanup, mounted = false, stopped = false;

  function owned(disposers, fn) {
    const previous = owner;
    owner = disposers;
    try { return fn(); } finally { owner = previous; }
  }

  function dispose(disposers) {
    for (const fn of disposers.splice(0).reverse()) {
      try { fn(); } catch (error) { queueMicrotask(() => { throw error; }); }
    }
  }

  function run(effect) {
    dispose(effect.cleanup);
    effect.keys.clear();
    const previous = globalThis.__perkTrack;
    globalThis.__perkTrack = key => effect.keys.add(key);
    try {
      const result = owned(effect.cleanup, effect.fn);
      if (typeof result === "function") effect.cleanup.push(result);
    } finally {
      globalThis.__perkTrack = previous;
    }
  }

  function $effect(fn) {
    if (stopped) return;
    const effect = { fn, keys: new Set(), cleanup: [] };
    effects.add(effect);
    owner.push(() => {
      effects.delete(effect);
      dispose(effect.cleanup);
    });
    if (mounted) run(effect);
  }

  function onMount(fn) {
    if (stopped) return;
    if (!mounted) mounts.push([owner, fn]);
    else {
      const result = fn();
      if (typeof result === "function") owner.push(result);
    }
  }

  // The DOM reconciler may replace handler IDs while moving the *same*
  // element. Track ownership by node, resolving fresh parameters by ID.
  function sync(old = attached.keys(), fresh) {
    for (const el of old) {
      if (!el.isConnected || !el.getAttribute("data-perk-on")?.includes("@mount:")) {
        const record = attached.get(el);
        attached.delete(el);
        for (const action of record?.values() ?? []) dispose(action.cleanup);
      }
    }
    for (const el of fresh ?? document.querySelectorAll('[data-perk-on*="@mount:"]')) {
      const ids = el.getAttribute("data-perk-on").split(" ")
        .filter(part => part.startsWith("@mount:")).map(part => part.slice(7));
      // Record the template's attributes before an action adds its own.
      if (!attached.has(el)) attributes.set(el, el.getAttributeNames?.());
      const record = attached.get(el) ?? new Map();
      attached.set(el, record);
      const next = new Map(ids.map(id => {
        const [fn, value, ref] = handler(id).call(el, el);
        return [ref ?? fn, { fn, value }];
      }));
      // A conditional can reuse an element while changing its actions.
      for (const [key, action] of record) {
        if (!next.has(key)) {
          record.delete(key);
          dispose(action.cleanup);
        }
      }
      for (const [key, { fn, value }] of next) {
        const action = record.get(key);
        if (action) {
          if (!Object.is(value, action.value)) {
            action.value = value;
            owned(action.cleanup, () => action.result?.update?.(value));
          }
          continue;
        }
        const cleanup = [];
        const result = owned(cleanup, () => fn(el, value));
        record.set(key, { result, value, cleanup });
        if (typeof result === "function") cleanup.push(result);
        else if (result?.destroy) cleanup.push(() => result.destroy());
      }
    }
  }

  function destroy() {
    if (stopped) return;
    stopped = true;
    for (const record of attached.values()) for (const action of record.values()) dispose(action.cleanup);
    attached.clear();
    dispose(cleanup);
    window.removeEventListener("pagehide", hide);
  }

  function hide(event) { if (!event.persisted) destroy(); }

  return {
    $effect, onMount,
    attributes(old, next) {
      const names = attributes.get(old);
      if (names) attributes.set(old, next.getAttributeNames());
      return names;
    },
    onDestroy(fn) { if (!stopped) owner.push(fn); },
    async tick() { await Promise.resolve(); },
    mount(resolve) {
      handler = resolve;
      sync();
      mounted = true;
      window.addEventListener("pagehide", hide);
      const initial = [...effects];
      for (const [scope, fn] of mounts.splice(0)) owned(scope, () => onMount(fn));
      for (const effect of initial) if (effects.has(effect)) run(effect);
    },
    update(keys, old, fresh) {
      if (stopped || !mounted) return;
      const pending = [...effects];
      sync(old, fresh);
      if (keys?.size) {
        for (const effect of pending) {
          if (effects.has(effect) && [...effect.keys].some(key => keys.has(key))) run(effect);
        }
      }
    },
    destroy,
  };
}
