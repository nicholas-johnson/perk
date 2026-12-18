// Exercise exactly the files that will be deployed, without a network server.
const {chromium} = require('playwright-core');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

(async () => {
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const root = path.resolve(process.argv[2] || 'site/dist');
    await page.context().route('**/*', route => {
      const url = new URL(route.request().url());
      if (url.origin !== 'https://perk.test') return route.abort();
      const file = path.join(root, url.pathname, url.pathname.endsWith('/') ? 'index.html' : '');
      return fs.existsSync(file) ? route.fulfill({path:file}) : route.abort();
    });
    page.on('pageerror', e => console.error(e.message));
    await page.goto('https://perk.test/playground/');
    const preview = page.frameLocator('iframe[title="Perk preview"]');
    const sample = page.locator('#sample');
    await preview.getByText('Read a page').click();
    assert.equal(await preview.locator('h1').innerText(), '1');
    await page.locator('[data-view=rust]').click();
    assert.match(await page.locator('#output').innerText(), /fn render/);
    await page.locator('[data-view=preview]').click();
    assert.equal(await preview.locator('h1').innerText(), '1');
    await sample.selectOption('greeting');
    await preview.locator('input').fill('Perk');
    await preview.getByText('Hello, Perk!').waitFor();
    await sample.selectOption('reader');
    await preview.getByText('Larger text').click();
    await preview.getByText('Smaller text').waitFor();
    await sample.selectOption('static');
    await preview.getByText('The night train').waitFor();
    await page.locator('[data-view=js]').click();
    assert.match(await page.locator('#output').innerText(), /No page JavaScript/);
    await page.locator('#source').fill('<p>{missing}</p>');
    await page.getByText('Check source').waitFor();
    await page.locator('#source').fill('<h1>Edited</h1>');
    await page.locator('[data-view=preview]').click();
    await preview.getByText('Edited').waitFor();
    await page.setViewportSize({width:375,height:812});
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    console.log('Playground passed');
  } finally { await browser.close(); }
})();
