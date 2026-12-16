import assert from "node:assert/strict";

const life = lifecycle();
const events = [];
const element = { isConnected: true, getAttribute: () => "@mount:h0" };
globalThis.window = new EventTarget();
globalThis.document = { querySelectorAll: () => element.isConnected ? [element] : [] };

let value = "one";
function track(el, v) {
  assert.equal(el, element);
  events.push("mounted:" + v);
  life.$effect(() => {
    globalThis.__perkTrack("count");
    events.push("run");
    return () => events.push("clean");
  });
  return {
    update(next) { events.push("updated:" + next); },
    destroy() { events.push("removed"); },
  };
}
life.onMount(() => {
  events.push("page");
  return () => events.push("unmount");
});
life.onDestroy(() => events.push("destroy"));
life.mount(() => () => [track, value]);
assert.deepEqual(events.splice(0), ["mounted:one", "page", "run"]);
element.getAttribute = () => "@mount:#2";
life.update(new Set(["other"]));
assert.deepEqual(events.splice(0), []);
value = "two";
life.update(new Set(["count"]));
assert.deepEqual(events.splice(0), ["updated:two", "clean", "run"]);
element.isConnected = false;
life.update(new Set(["count"]));
life.update(new Set(["count"]));
assert.deepEqual(events.splice(0), ["removed", "clean"]);
element.isConnected = true;
life.update(new Set());
assert.deepEqual(events.splice(0), ["mounted:two", "run"]);
let after = false;
queueMicrotask(() => { after = true; });
await life.tick();
assert.equal(after, true);
life.destroy();
life.destroy();
assert.deepEqual(events.splice(0), ["removed", "clean", "unmount", "destroy"]);
