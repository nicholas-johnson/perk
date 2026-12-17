// One cache per page. The runtime aborts the signal when the page is disposed.
export const LOADING = '<p class="perk-loading" aria-busy="true">Loading…</p>';

export function loading(page, instances, refresh, signal, esc) {
  const sources = new Map();

  // GET {page}/__data.json?{page query, $state args}&__only=name
  function load(name, args, force, reset) {
    const q = new URLSearchParams(location.search);
    for (const k of [...q.keys()]) if (k.startsWith("__")) q.delete(k);
    for (const [k, v] of Object.entries(args ?? {})) v == null ? q.delete(k) : q.set(k, typeof v === "object" ? JSON.stringify(v) : v);
    q.set("__only", name);
    const key = q + "";
    let st = sources.get(key);
    if (st && !force && st.status !== "stale") return st;
    st = { name, args, q: key, status: "loading", data: st?.data };
    sources.set(key, st);
    fetch(location.pathname.replace(/\/$/, "") + "/__data.json?" + key, {
      signal,
      credentials: "same-origin",
      headers: { accept: "application/json" },
    })
      .then((res) => (res.ok ? res.json() : Promise.reject(new Error("HTTP " + res.status))))
      .then((p) => {
        if (!Object.hasOwn(p.s, name)) throw new Error("Missing source");
        return p.s[name];
      })
      .then(
        (data) => {
          if (!current()) return;
          st.status = "ready";
          st.data = data;
          page.refreshDrafts?.(name, st.data, reset);
        },
        () => {
          if (current()) st.status = "error";
        },
      )
      .then(() => current() && refresh((i) => page.blocks[i.key].source === name));
    function current() {
      return !signal.aborted && sources.get(key) === st && st.status !== "stale";
    }
    return st;
  }

  // `reload("name")` in a handler fetches that client source again.
  // Rows already on the page stay if the request fails.
  function reload(key, { reset } = {}) {
    for (const name of page.dependencies?.get(key) ?? [key]) {
      // Drop other argument snapshots too. A late response for an old
      // snapshot must not be able to repopulate the cache after a mutation.
      for (const st of sources.values()) if (st.name === name) st.status = "stale";
      let args;
      for (const inst of instances.values()) {
        const def = page.blocks[inst.key];
        if (def.source !== name) continue;
        args = def.args?.(inst.scope);
        break;
      }
      load(name, args, true, reset);
    }
  }
  globalThis.__perkReload = reload;
  signal.addEventListener("abort", () => {
    sources.clear();
    if (globalThis.__perkReload === reload) delete globalThis.__perkReload;
  }, { once: true });

  document.addEventListener("click", (ev) => {
    const st = sources.get(ev.target.closest?.("[data-perk-retry]")?.getAttribute("data-perk-retry"));
    if (st) load(st.name, st.args, true) && refresh((i) => page.blocks[i.key].source === st.name);
  }, { signal });

  function initial() {
    // Server-rendered client sources show a loading region; fetch them now.
    for (const inst of instances.values()) {
      const def = page.blocks[inst.key];
      if (def.source) load(def.source, def.args?.(inst.scope), false);
    }
  }

  function render(def, inst, r) {
    const st = load(def.source, def.args?.(inst.scope), false);
    let h = "";
    if (st.data !== undefined) h += def.render({ ...inst.scope, [def.bind]: st.data }, r);
    else if (st.status === "loading") h += def.pending?.() ?? LOADING;
    if (st.status === "error") {
      h += `<div class="perk-error" role="alert">${def.failure?.() ?? "Couldn't load this."} <button type="button" data-perk-retry="${esc(st.q)}">Retry</button></div>`;
    }
    return h;
  }

  return { sources, initial, render };
}
