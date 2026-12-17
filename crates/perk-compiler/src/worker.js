// The compiler prefixes this file with the version and public asset digests.
const prefix = "perk:" + self.registration.scope + ":";
const name = prefix + version;
const assets = new Map(files.map(([path, hash]) => [new URL(path, self.registration.scope).href, hash]));

self.addEventListener("install", event => event.waitUntil((async () => {
  const cache = await caches.open(name);
  await Promise.all([...assets].map(async ([url, hash]) => {
    const response = await fetch(url, { credentials: "omit", redirect: "error", cache: "no-store" });
    const policy = response.headers.get("cache-control") || "";
    if (response.status !== 200 || /private|no-store/i.test(policy)) throw Error("Asset unavailable");
    const digest = await crypto.subtle.digest("SHA-256", await response.clone().arrayBuffer());
    const hex = [...new Uint8Array(digest)].map(n => n.toString(16).padStart(2, "0")).join("");
    if (hex !== hash) throw Error("Unexpected asset content");
    await cache.put(url, response);
  }));
})()));

self.addEventListener("activate", event => event.waitUntil((async () => {
  for (const key of await caches.keys()) {
    if (key.startsWith(prefix) && key !== name) await caches.delete(key);
  }
  await self.clients.claim();
})()));

self.addEventListener("fetch", event => {
  const req = event.request;
  if (req.method !== "GET" || req.mode === "navigate" || !assets.has(req.url) ||
      req.headers.has("range") || req.headers.has("authorization")) return;
  event.respondWith(caches.open(name).then(async cache => (await cache.match(req.url)) || fetch(req)));
});
