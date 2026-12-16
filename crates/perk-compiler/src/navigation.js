// `export const navigate = true` on a page. A same-origin link fetches the
// next document, swaps `[data-perk-outlet]` (or `<main>`, or the body) and
// updates history. The layout outside the outlet stays.
export function startNav() {
  if (globalThis.__perkNavActive) return;
  globalThis.__perkNavActive = true;
  function outlet() {
    return document.querySelector("[data-perk-outlet]") || document.querySelector("main") || document.body;
  }
  let visit = 0;
  async function go(url, push) {
    const id = ++visit;
    let res;
    try {
      res = await fetch(url, { headers: { accept: "text/html" }, credentials: "same-origin" });
    } catch {
      if (id === visit) location.href = url.href;
      return;
    }
    if (id !== visit) return;
    if (!res.ok) {
      location.href = url.href;
      return;
    }
    const html = await res.text();
    if (id !== visit) return;
    const doc = new DOMParser().parseFromString(html, "text/html");
    const next = doc.querySelector("[data-perk-outlet]") || doc.querySelector("main") || doc.body;
    const current = outlet();
    // Stop subscriptions even when the destination has no script. Resolve
    // assets before moving the body, which also moves its inert script tags.
    const entry = [...doc.querySelectorAll('script[type=module][src]')].at(-1);
    const payload = doc.getElementById("perk-payload");
    globalThis.__perkStop?.();
    document.getElementById("perk-payload")?.remove();
    if (current === document.body) {
      document.body.replaceChildren(...next.childNodes);
    } else {
      current.replaceWith(next);
    }
    document.title = doc.title;
    if (push) history.pushState({}, "", url.pathname + url.search + url.hash);
    if (payload && !document.contains(payload)) document.body.appendChild(payload);
    if (entry) {
      const tag = document.createElement("script");
      tag.type = "module";
      // A new fragment gives each visit its own module instance while
      // preserving the HTTP cache key and sharing all imported runtimes.
      const src = new URL(entry.getAttribute("src"), url);
      src.hash = "perk-" + id;
      tag.src = src.href;
      tag.onload = tag.onerror = () => tag.remove();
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
