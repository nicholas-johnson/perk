// Record completed Playwright expectations. Temporal association with a
// handler is evidence for review, never proof that the assertion is sufficient.
const fs = require('node:fs');
const path = require('node:path');
module.exports = class Assertions {
  onTestEnd(test, result) {
    const file = path.join(process.env.PERK_RESULTS, 'coverage', 'tests', test.id + '.json');
    if (!fs.existsSync(file)) return;
    const record = JSON.parse(fs.readFileSync(file, 'utf8'));
    record.assertions = [];
    function visit(steps) {
      for (const step of steps) {
        if (step.category === 'expect' && !step.error)
          record.assertions.push({ name: step.title, time: step.startTime.getTime() });
        visit(step.steps);
      }
    }
    visit(result.steps);
    fs.writeFileSync(file, JSON.stringify(record));
  }
};
