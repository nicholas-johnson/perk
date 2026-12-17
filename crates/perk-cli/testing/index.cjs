const { test: base, expect } = require('playwright/test');
const { execute } = require('./steps.cjs');

const test = base.extend({
  perk: [
    async ({ page, baseURL }, use, info) => {
      const finish =
        JSON.parse(process.env.PERK_OPTIONS).coverage &&
        (await require('./coverage.cjs').collect(page.context()));
      const requests = [],
        errors = [];
      const { events } = require('./coverage.cjs');
      let offset = events().length;
      let document,
        lastStep,
        lastAction,
        stepIndex = -1;
      page.on('request', (r) => requests.push({ method: r.method(), url: r.url() }));
      page.on('pageerror', (e) => errors.push(e.message));
      await use({
        ...require('./fixtures.cjs').fixtures(page, baseURL),
        async expectSourceCalls(name, count) {
          if (!process.env.PERK_TEST_EVENTS)
            throw Error('Use a managed instrumented server for source counts');
          await expect
            .poll(
              () =>
                events()
                  .slice(offset)
                  .filter(([kind, n]) => kind === 'sources' && n === name).length,
            )
            .toBe(count);
        },
        async expectAction(path) {
          if (process.env.PERK_TEST_EVENTS) {
            await expect
              .poll(() =>
                events()
                  .slice(offset)
                  .some(([kind, n]) => kind === 'actions' && n === path),
              )
              .toBeTruthy();
            return;
          }
          const expected = new URL(path, baseURL);
          await expect
            .poll(() =>
              requests.some(
                (r) =>
                  r.method === 'POST' &&
                  new URL(r.url).pathname === expected.pathname &&
                  new URL(r.url).origin === expected.origin,
              ),
            )
            .toBeTruthy();
        },
        step: (step) => {
          lastStep = step;
          stepIndex++;
          if (!step.expect) lastAction = step;
          return base.step(JSON.stringify(step), () => execute(page, step));
        },
        async expectAccessible() {
          expect(await require('./diagnostics.cjs').accessibility(page)).toEqual([]);
        },
        async startTracking() {
          offset = events().length;
          requests.length = errors.length = 0;
          document = await page.evaluateHandle(() => window.document);
        },
        async expectNoRequests() {
          expect(requests).toEqual([]);
        },
        async expectNoErrors() {
          expect(errors).toEqual([]);
        },
        async expectNoPageReload() {
          if (!document) throw Error('Call perk.startTracking() first');
          expect(await document.evaluate((d) => d === window.document)).toBe(true);
        },
        async expectNoJavaScript() {
          await expect(
            page.locator('script:not([type="application/json"]):not([type="application/ld+json"])'),
          ).toHaveCount(0);
        },
      });
      if (finish) await finish(info);
      if (info.status !== info.expectedStatus) {
        await require('./diagnostics.cjs').failure(
          page,
          info,
          requests,
          errors,
          lastStep,
          stepIndex,
          lastAction,
        );
      }
    },
    { auto: true },
  ],
});
module.exports = { test, expect };
