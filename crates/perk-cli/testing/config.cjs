const path = require('node:path');
const opts = JSON.parse(process.env.PERK_OPTIONS);
const out = process.env.PERK_RESULTS;
const settings = opts.settings;
const common = { testMatch: /\.(spec|test)\.[cm]?[jt]s$/ };
module.exports = {
  workers: 1,
  outputDir: path.join(out, 'artifacts'),
  snapshotPathTemplate: '{testDir}/__screenshots__/{testFilePath}/{arg}-{platform}{ext}',
  reporter: [
    [opts.json ? 'json' : 'list'],
    ...(opts.coverage ? [[require.resolve('./assertions.cjs')]] : []),
  ],
  expect: { timeout: settings.timeout ?? 5000 },
  use: {
    baseURL: opts.url,
    browserName: settings.browser ?? 'chromium',
    headless: settings.headless ?? true,
    javaScriptEnabled: opts.mode !== 'no-js',
    actionTimeout: settings.timeout ?? 5000,
    screenshot: settings.screenshot ?? 'only-on-failure',
    trace: settings.trace ?? 'retain-on-failure',
  },
  projects: [
    { ...common, name: 'typescript', testDir: path.resolve('tests/browser') },
    {
      ...common,
      name: 'yaml',
      testDir: path.join(out, 'generated'),
      snapshotPathTemplate: path.resolve(
        'tests/browser/__screenshots__/{testFilePath}/{arg}-{platform}{ext}',
      ),
    },
  ],
};
