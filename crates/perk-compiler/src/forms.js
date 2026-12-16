// A submitted POST can already have committed when the connection drops.
// Only an explicit new submit can initiate another write.
export function enhance(signal) {
  const pending = new WeakMap();

  // A different user may have signed in while this page was frozen. Hide
  // its snapshot and request a new document. reload() could replay a POST.
  window.addEventListener("pagehide", e => {
    if (e.persisted) document.documentElement.hidden = true;
  }, { signal });
  window.addEventListener("pageshow", e => {
    if (e.persisted) location.replace(location.href.split("#")[0]);
  }, { signal });

  document.addEventListener("click", event => {
    const button = event.target.closest?.("[data-perk-cancel]");
    const request = button && pending.get(button.form ?? button.closest("form"));
    if (request) {
      event.preventDefault();
      request.abort();
    }
  }, { signal });

  document.addEventListener("submit", async event => {
    const form = event.target;
    // Named controls can shadow even form.elements or form.getAttribute.
    const call = (method, ...args) => Element.prototype[method].call(form, ...args);
    if (event.defaultPrevented || !(form instanceof HTMLFormElement) || !call("matches", "form[data-perk-enhance]")) return;
    const button = event.submitter;
    const attr = name => button?.getAttribute("form" + name) ?? call("getAttribute", name);
    const target = attr("target");
    const action = new URL(attr("action") || location.href, document.baseURI);
    if (target && target !== "_self" || attr("method")?.toLowerCase() !== "post" || action.origin !== location.origin) return;
    event.preventDefault();

    // Supersede an earlier submission without letting its eventual reply
    // clear this request's pending state or display stale validation.
    pending.get(form)?.abort();
    const request = new AbortController();
    pending.set(form, request);
    const stop = () => request.abort();
    signal.addEventListener("abort", stop, { once: true });
    call("setAttribute", "aria-busy", "true");
    const status = call("querySelector", "[data-perk-status]") ?? call("appendChild", document.createElement("span"));
    status.setAttribute("data-perk-status", "");
    status.setAttribute("role", "status");
    status.textContent = "Saving…";
    let result;
    try {
      const fields = new FormData(form, button);
      const multipart = attr("enctype")?.toLowerCase() === "multipart/form-data";
      const body = multipart ? fields : new URLSearchParams(Array.from(fields, ([key, value]) =>
        [key, typeof value === "string" ? value.replace(/\r\n|\r|\n/g, "\r\n") : value.name]));
      const res = await fetch(action, {
        method: "POST", body, signal: request.signal, credentials: "same-origin", redirect: "error",
        headers: { "Perk-Client": "enhanced", Accept: "application/json" },
      });
      result = await res.json();
      if (request.signal.aborted || !["success","redirect","failure","expired","error"].includes(result.type)) throw Error();
    } catch {
      result = { type: "uncertain", cancelled: request.signal.aborted };
    } finally {
      signal.removeEventListener("abort", stop);
    }
    if (pending.get(form) !== request) return;
    pending.delete(form);
    call("removeAttribute", "aria-busy");
    if (signal.aborted || !document.contains(form)) return;

    const link = (label, url) => {
      const a = document.createElement("a");
      a.href = url;
      a.target = "_self";
      a.textContent = label;
      status.append(" ", a);
    };
    status.textContent = "";
    if (result.type === "success" || result.type === "failure") {
      for (const el of call("querySelectorAll", "[data-perk-feedback]")) el.textContent = "";
      for (const el of call("querySelectorAll", "[data-perk-invalid]")) {
        el.removeAttribute("aria-invalid");
        el.removeAttribute("data-perk-invalid");
      }
    }
    if (result.type === "failure") {
      const errors = new Map(Object.entries(result.errors));
      let first;
      for (const control of Reflect.get(HTMLFormElement.prototype, "elements", form)) {
        if (!errors.has(control.name) || control.type === "hidden") continue;
        control.setAttribute("aria-invalid", "true");
        control.setAttribute("data-perk-invalid", "");
        if (!control.disabled) first ??= control;
      }
      for (const el of call("querySelectorAll", "[data-perk-feedback]")) {
        const name = el.dataset.perkFeedback;
        el.textContent = errors.get(name) ?? "";
        errors.delete(name);
      }
      status.textContent = [...errors.values()].join(" ") || "Check the highlighted fields.";
      first?.focus();
    } else if (result.type === "success") {
      status.textContent = "Saved.";
      const key = call("getAttribute", "data-perk-enhance");
      if (key) globalThis.__perkReload(key);
    } else if (result.type === "uncertain") {
      status.textContent = (result.cancelled ? "Cancelled. " : "") + "The change may have been saved.";
      link("Refresh to check", location.href.split("#")[0]);
    } else if (result.type === "error") {
      status.textContent = result.message;
    } else {
      const url = new URL(result.location, location.href);
      if (url.origin !== location.origin || !["http:", "https:"].includes(url.protocol)) {
        status.textContent = "Cannot follow this redirect.";
      } else if (result.type === "expired") {
        status.textContent = "Session expired.";
        link("Sign in", url);
      } else {
        // A fragment-only jump would leave the old page and its cache alive.
        if (url.pathname === location.pathname && url.search === location.search) url.hash = "";
        location.assign(url);
      }
    }
    call("dispatchEvent", new CustomEvent("perk:result", { bubbles: true, detail: result }));
  }, { signal });
}
