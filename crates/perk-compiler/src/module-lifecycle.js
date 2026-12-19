// This helper lives in <base>/_perk/assets/. Resolve public files from the
// application root so a shared layout can use the same URL on nested pages.
const base = new URL("../../", import.meta.url);

function local(href, from) {
  const url = new URL(href, from);
  if (url.origin !== location.origin || !/^https?:$/.test(url.protocol) || url.username || url.password) {
    throw new TypeError("Expected a same-origin HTTP URL");
  }
  return url;
}

export function browserModules(life, goto) {
  return (src, { when } = {}) => {
    const url = local(src, base);
    life.onMount(() => {
      let active, paused = false;
      const select = () => when == null ? document : document.querySelector(when);

      function stop() {
        const previous = active;
        active = null;
        if (!previous) return;
        previous.controller.abort();
        try { previous.cleanup?.(); } catch (error) { reportError(error); }
      }

      async function load(instance) {
        const { root, controller } = instance;
        const { signal } = controller;
        async function navigate(href, options) {
          if (signal.aborted) return false;
          const target = local(href, location.href);
          if (goto) return goto(target, options);
          if (options?.replaceState) location.replace(target);
          else location.assign(target);
          return true;
        }
        try {
          const module = await import(url.href);
          // import() cannot be cancelled. Never attach a late result to a
          // replaced root, even when the same selector matches the new page.
          if (signal.aborted || select() !== root) return;
          if (typeof module.mount !== "function") {
            throw new TypeError(url.pathname + " must export a mount function");
          }
          const result = module.mount({ root, signal, navigate });
          const cleanup = typeof result === "function" ? result : await result;
          if (typeof cleanup === "function") {
            if (signal.aborted) cleanup();
            else instance.cleanup = cleanup;
          }
        } catch (error) {
          if (signal.aborted && error?.name === "AbortError") return;
          controller.abort();
          reportError(error);
        }
      }

      function sync() {
        if (paused) return;
        const root = select();
        if (root === (active?.root ?? null)) return;
        stop();
        if (root) {
          active = { root, controller: new AbortController() };
          void load(active);
        }
      }

      const observer = when == null ? null : new MutationObserver(sync);
      function start() {
        paused = false;
        sync();
        observer?.observe(document.documentElement, { childList: true, subtree: true, attributes: true });
      }
      function hide() {
        paused = true;
        observer?.disconnect();
        stop();
      }
      function show(event) {
        if (event.persisted && paused) start();
      }
      start();
      addEventListener("pagehide", hide);
      addEventListener("pageshow", show);
      return () => {
        removeEventListener("pagehide", hide);
        removeEventListener("pageshow", show);
        hide();
      };
    });
  };
}
