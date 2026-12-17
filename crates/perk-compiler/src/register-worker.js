// Relative to this hashed asset, including static sites mounted below /.
if ("serviceWorker" in navigator) {
  const url = new URL("../../perk-sw.js", document.currentScript.src);
  navigator.serviceWorker.register(url, { updateViaCache: "none" }).then(reg => {
    const notify = () => dispatchEvent(new Event("perk:update"));
    if (reg.waiting) notify();
    reg.addEventListener("updatefound", () => {
      const worker = reg.installing;
      worker?.addEventListener("statechange", () => {
        if (worker.state === "installed" && reg.active) notify();
      });
    });
    if (reg.active) return reg.update();
  }).catch(() => {}); // An offline visit still uses the active worker.
}
