import assert from "node:assert/strict";

const __perkLoading = loading;
globalThis.location = new URL("https://example.test/news");
globalThis.document = new EventTarget();
document.getElementById = () => ({ textContent: '{"s":{"profile":{"title":"old"}}}' });
const state = values => values;

async function start(values, page) {
  const requests = [];
  globalThis.fetch = url => new Promise(resolve => {
    const name = new URL(url, location).searchParams.get("__only");
    requests.push({ name, reply(data) {
      resolve({ ok: !!data, json: () => ({ s: { [name]: data } }) });
    } });
  });
  const settle = () => new Promise(resolve => setImmediate(resolve));
  const key = Object.keys(page.blocks).find(k => page.blocks[k].source === "news");
  const inst = { key, scope: {} };
  const instances = new Map([[0, inst], [1, inst]]);
  const controller = new AbortController();
  const loader = loading(page, instances, () => {}, controller.signal, String);
  const render = () => loader.render(page.blocks[key], inst, { esc: String });
  loader.initial();
  assert.match(render(), /<i>Finding…<\/i>/);
  assert.equal(requests.length, 1);
  requests.shift().reply({ items: [] });
  await settle();
  assert.equal(render(), "No posts");

  __perkReload("posts");
  assert.deepEqual(requests.map(x => x.name), ["news"]);
  requests.shift().reply(null);
  await settle();
  assert.match(render(), /Offline.*data-perk-retry/);

  __perkReload("owner");
  __perkReload("owner");
  assert.deepEqual(requests.map(x => x.name), ["news", "profile", "news", "profile"]);
  for (const [i, result] of [[2, "latest"], [0, "stale"]]) {
    requests[i].reply({ items: [{ title: result }] });
    requests[i + 1].reply({ title: result });
    await settle();
    assert.match(render(), /<b>latest<\/b>/);
    assert.equal(values.saved, "latest");
  }
  __perkReload("owner");
  controller.abort();
  requests.at(-1).reply({ title: "late" });
  await settle();
  assert.equal(values.saved, "latest");
  assert.equal(loader.sources.size, 0);
}
