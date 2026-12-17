const { expect } = require('playwright/test');
const { execute } = require('./steps.cjs');

function fixtures(page, baseURL) {
  const url = (path) => new URL(path, baseURL);
  async function mock(path, options, method) {
    const endpoint = url(path);
    await page.route(
      (u) => u.origin === endpoint.origin && u.pathname === endpoint.pathname,
      async (route) => {
        if (method && route.request().method() !== method) return route.fallback();
        const { delay, abort, ...response } = options;
        if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
        if (abort) return route.abort();
        if (!Object.keys(response).length) return route.continue();
        return route.fulfill(response);
      },
    );
  }
  async function withoutScripts() {
    const noJS = await page
      .context()
      .browser()
      .newPage({ javaScriptEnabled: false, storageState: await page.context().storageState() });
    try {
      await noJS.goto(page.url());
      return noJS;
    } catch (error) {
      await noJS.close();
      throw error;
    }
  }
  async function loginAs(user) {
    // Login via an application's fixture steps. No special server credentials.
    if (!/^[a-zA-Z0-9_-]+$/.test(user)) throw Error('Invalid user fixture');
    const file = 'tests/fixtures/' + user + '.yaml';
    const spec = require('./steps.cjs').parse(file);
    if (spec.fixtures || spec.mock) throw Error('Login fixtures can only contain steps');
    for (const step of spec.steps) await execute(page, step);
  }
  return {
    loginAs,
    mockAction: (path, options) => mock(path, options, 'POST'),
    mockRequest: mock,
    async setup({ fixtures = {}, mock = {} }) {
      if (fixtures.time) await page.clock.setFixedTime(new Date(fixtures.time));
      if (fixtures.viewport) await page.setViewportSize(fixtures.viewport);
      for (const [path, response] of Object.entries(mock.requests ?? {})) await mock(path, response);
      for (const [path, response] of Object.entries(mock.actions ?? {})) await mock(path, response, 'POST');
      if (fixtures.user) await loginAs(fixtures.user);
      if (fixtures.offline) await page.context().setOffline(true);
    },
    async expectServerRendered(selector = 'body', text) {
      const noJS = await withoutScripts();
      try {
        if (text === undefined) await expect(noJS.locator(selector)).toBeVisible();
        else await expect(noJS.locator(selector)).toHaveText(text);
      } finally {
        await noJS.close();
      }
    },
    async expectNoRenderMismatch(selector = 'body') {
      const noJS = await withoutScripts();
      try {
        const tree = (target) =>
          target.locator(selector).evaluate((root) => {
            function normalize(node) {
              if (node.nodeType === 3) return node.textContent;
              if (node.nodeType !== 1 || ['SCRIPT', 'STYLE', 'NOSCRIPT'].includes(node.tagName)) return null;
              const attrs = Array.from(node.attributes)
                .filter((a) => !a.name.startsWith('data-perk') && a.name !== 'nonce')
                .map((a) => [a.name, a.value])
                .sort();
              const children = Array.from(node.childNodes)
                .map(normalize)
                .filter((child) => child !== null);
              return [node.tagName, attrs, children];
            }
            return normalize(root);
          });
        expect(await tree(page)).toEqual(await tree(noJS));
      } finally {
        await noJS.close();
      }
    },
  };
}
module.exports = { fixtures };
