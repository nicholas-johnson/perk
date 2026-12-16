import assert from "node:assert/strict";
import { esc, attr } from "./runtime.mjs";
import "./page.mjs";

const { $s, page } = globalThis.__perk;
const r = {
  esc, attr,
  on: (_, key) => key,
  block: (key, scope) => page.blocks[key].render(scope, r),
};
function control(id) {
  for (const block of Object.values(page.blocks)) {
    if (block.render({}, r).includes(`id="${id}"`)) return block;
  }
  throw new Error("Missing control " + id);
}
function change(id, target) {
  const block = control(id);
  const key = block.render({}, r).match(/data-perk-on="(h\d+)"/)[1];
  page.handlers[key]({}).call(target);
  return block;
}

const total = () => control("total").render({}, r);
assert.match(total(), /Widgets: £12/);
const number = change("quantity", { value: "12", valueAsNumber: 12 });
assert.equal($s.quantity, 12);
assert.match(total(), /total large.*£144/);
change("discount", { checked: true });
assert.equal($s.checked, true);
assert.match(total(), /£120/);
const editing = { get value() { return "12" }, set value(v) { assert.fail("editing interrupted") } };
number.patch(editing);
change("quantity", { value: "", valueAsNumber: NaN });
assert.equal($s.quantity, undefined);
assert.match(total(), /£0/);
change("product", { value: "<new>" });
assert.match(control("notes").render({}, r), /&lt;new&gt;/);
const list = Object.values(page.blocks).find(b => b.deps.includes("rows") && b.render({}, r).includes("No orders"));
assert.match(list.render({}, r), /No orders/);
$s.rows = [{ amount: 6 }];
assert.match(list.render({}, r), /Double: £12/);
$s.rows = [];
assert.match(list.render({}, r), /No orders/);
