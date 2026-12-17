const fs = require('node:fs');
const YAML = require('yaml');
const validate = new (require('ajv'))({ strictRequired: false }).compile(require('./schema.json'));

function parse(file) {
  const spec = YAML.parse(fs.readFileSync(file, 'utf8'), { maxAliasCount: 10 });
  if (!validate(spec)) {
    const errors = validate.errors;
    const detail = errors.find((e) => e.keyword === 'additionalProperties') || errors[0];
    throw new Error(
      file + ' ' + detail.instancePath + ' ' + detail.message + ' ' + JSON.stringify(detail.params),
    );
  }
  return spec;
}

function locator(page, t) {
  const exact = { exact: true };
  if (t.selector) return page.locator(t.selector);
  if (t.testId) return page.getByTestId(t.testId);
  if (t.label) return page.getByLabel(t.label, exact);
  if (t.placeholder) return page.getByPlaceholder(t.placeholder, exact);
  for (const role of ['button', 'link', 'heading']) {
    if (t[role]) return page.getByRole(role, { name: t[role], ...exact });
  }
  if (t.role) return page.getByRole(t.role, { name: t.name, level: t.level, ...exact });
  return page.getByText(t.text, exact);
}

async function execute(page, step) {
  const { expect } = require('playwright/test');
  const [[op, t]] = Object.entries(step);
  if (op === 'accessibility')
    return expect(await require('./diagnostics.cjs').accessibility(page)).toEqual([]);
  if (op === 'offline') return page.context().setOffline(t);
  if (op === 'goto') return void (await page.goto(t));
  if (op === 'screenshot') return expect(page).toHaveScreenshot(t);
  if (op === 'press' && typeof t === 'string') return page.keyboard.press(t);
  if (t.url) return expect(page).toHaveURL(t.url);
  const el = locator(page, t);
  if (op === 'select') return el.selectOption(t.value);
  if (op === 'fill') return el.fill(t.value);
  if (op === 'press') return el.press(t.key);
  if (op !== 'expect') return el[op]();
  const flags = {
    visible: 'toBeVisible',
    enabled: 'toBeEnabled',
    disabled: 'toBeDisabled',
    focused: 'toBeFocused',
    checked: 'toBeChecked',
  };
  const assertions = Object.keys(flags).filter((k) => k in t);
  for (const k of assertions) {
    const match = expect(el);
    await (t[k] ? match : match.not)[flags[k]]();
  }
  if ('value' in t) await expect(el).toHaveValue(t.value);
  if ('accessibleName' in t) await expect(el).toHaveAccessibleName(t.accessibleName);
  if ('count' in t) await expect(el).toHaveCount(t.count);
  if (
    t.text &&
    Object.keys(t).some((k) =>
      ['selector', 'testId', 'role', 'label', 'button', 'heading', 'link', 'placeholder'].includes(k),
    )
  ) {
    await expect(el).toHaveText(t.text);
  } else if (!assertions.length && !('value' in t || 'count' in t || 'accessibleName' in t))
    await expect(el).toBeVisible();
}

function convert(spec) {
  return [
    'import { test, expect } from "perk-test";',
    '',
    'test(' + JSON.stringify(spec.name) + ', async ({ page, perk }) => {',
    ...(spec.fixtures || spec.mock
      ? ['  await perk.setup(' + JSON.stringify({ fixtures: spec.fixtures, mock: spec.mock }) + ');']
      : []),
    ...spec.steps.map((step) => '  await perk.step(' + JSON.stringify(step) + ');'),
    '});',
    '',
  ].join('\n');
}
module.exports = { parse, execute, locator, convert, validate };
