// Run from the workspace root after cargo build -p native-controls.
const { chromium } = require("playwright-core");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const assert = require("node:assert/strict");

async function run() {
  const server = spawn("target/debug/native-controls", ["serve", "127.0.0.1:0"], { env: { PATH: "" } });
  let browser;
  try {
    const [output] = await once(server.stdout, "data");
    const origin = output.toString().trim().split(" ").pop();
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    for (const javaScriptEnabled of [false, true]) {
      const page = await browser.newPage({ javaScriptEnabled });
      page.setDefaultTimeout(5000);
      await page.goto(origin + "/catalogue");
      assert.equal(await page.textContent("main h1"), "Order settings");
      assert.equal(await page.textContent("main output"), "Pickup");
      if (javaScriptEnabled) {
        await page.click("main button");
        assert.equal(await page.textContent("main output"), "Post");
      }
      await page.close();
    }
    console.log("Web imports shared with native names passed");
  } finally {
    server.kill();
    await browser?.close();
  }
}
run().catch(error => { console.error(error); process.exitCode = 1; });
