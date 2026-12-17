const fs = require('node:fs');
const path = require('node:path');
const dir = () => path.join(process.env.PERK_RESULTS, 'failures');

async function accessibility(page) {
  await page.evaluate(require('axe-core').source);
  return page.evaluate(async () => {
    const { violations } = await window.axe.run(document, { resultTypes: ['violations'] });
    return violations.map(({ id, impact, help, nodes }) => ({
      id,
      impact,
      help,
      elements: nodes.map((n) => n.target),
    }));
  });
}

async function failure(page, info, requests, errors, lastStep, stepIndex, lastAction) {
  const tree = await page
    .locator('body')
    .ariaSnapshot({ timeout: 1500 })
    .catch(() => null);
  const matcher = info.error?.matcherResult;
  const yaml = info.file.match(/generated\/(.*\.ya?ml)\.spec\.js$/);
  let line = info.error?.location?.line ?? info.line;
  if (yaml) {
    const YAML = require('yaml');
    const lineCounter = new YAML.LineCounter();
    const spec = YAML.parseDocument(fs.readFileSync(yaml[1], 'utf8'), { lineCounter });
    const at = spec.getIn(['steps', stepIndex], true)?.range?.[0];
    line = at === undefined ? undefined : lineCounter.linePos(at).line;
  }
  const data = {
    test: info.title,
    file: yaml ? yaml[1] : info.file,
    line,
    lastAction,
    message: info.error?.message,
    expected: matcher?.expected,
    actual: matcher?.actual,
    lastStep,
    url: page.url(),
    tree,
    errors,
    requests,
    artifacts: info.outputDir,
  };
  const body = JSON.stringify(data, null, 2);
  fs.mkdirSync(dir(), { recursive: true });
  fs.writeFileSync(path.join(dir(), info.testId + '.json'), body);
  await info.attach('diagnostics', { body, contentType: 'application/json' });
}
function failures() {
  return fs.existsSync(dir())
    ? fs.readdirSync(dir()).map((f) => JSON.parse(fs.readFileSync(path.join(dir(), f), 'utf8')))
    : [];
}
module.exports = { accessibility, failure, failures };
