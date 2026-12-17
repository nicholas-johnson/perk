// Test-only dependency. The application process has no JS runtime on PATH.
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const { chromium } = require("playwright-core");

async function test(browser, origin) {
  const plain = await browser.newPage({javaScriptEnabled:false});
  await plain.goto(origin);
  await plain.getByText("Between two tides").click();
  await plain.getByText("Beyond the headland", {exact:false}).click();
  assert.equal(await plain.locator("article p").count(),1);
  assert.ok(!(await plain.content()).includes("compass"));
  await plain.close();

  const page = await browser.newPage({viewport:{width:390,height:760}});
  page.setDefaultTimeout(5000);
  page.on("pageerror", console.error);
  await page.goto(origin + "/chapter/coast#p14");
  await page.waitForFunction(() => document.querySelector('[data-id="p14"]').getBoundingClientRect().top < 100);
  await page.getByText("Large type").click();
  await page.evaluate(() => document.querySelector('[data-id="p20"]').scrollIntoView());
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("guest:coast"))?.id === "p20");
  await page.goto(origin + "/work");
  await page.goto(origin + "/chapter/coast");
  await page.waitForFunction(() => document.querySelector("article.large") && document.querySelector('[data-id="p20"]').getBoundingClientRect().top < 100);
  await page.goto(origin + "/login");
  await page.getByText("Continue as Ada").click();
  await page.goto(origin + "/chapter/coast");
  const write = page.waitForResponse(r => r.url().endsWith("/save"));
  await page.evaluate(() => document.querySelector('[data-id="p22"]').scrollIntoView());
  assert.deepEqual(await (await write).json(), {type:"success"});
  const other = await browser.newPage({viewport:{width:390,height:760}});
  await other.goto(origin + "/login");
  await other.getByText("Continue as Ada").click();
  await other.goto(origin + "/chapter/coast");
  await other.waitForFunction(() => Math.abs(document.querySelector('[data-id="p22"]').getBoundingClientRect().top) < 100);
  await other.close();
  await page.close();
}

async function fixtures(browser) {
  const page = await browser.newPage({viewport:{width:390,height:760}});
  await page.addInitScript(() => {
    window.messages = [];
    window.perk = {postMessage: s => window.messages.push(JSON.parse(s))};
    window.deliver = (type,value) => window.dispatchEvent(new MessageEvent("message",{data:JSON.stringify({version:1,instance:"test",type,value})}));
  });
  const open = async name => {
    await page.goto(pathToFileURL(resolve(__dirname,"../web",name + ".html")).href);
    await page.evaluate(() => window.deliver("ready",true));
    assert.equal(await page.evaluate(() => window.messages[0].type),"ready");
  };
  await open("reader");
  await page.evaluate(() => {
    deliver("chapter", JSON.stringify({id:"one",title:"Head",paragraphs:Array.from({length:90},(_,index)=>({id:"p"+index,text:"<script>alert(1)</script> " + "abc ".repeat(30)}))}));
    deliver("restore", JSON.stringify({id:"removed",index:20}));
  });
  await page.waitForFunction(() => Math.abs(document.querySelector('[data-id="p20"]').getBoundingClientRect().top) < 2);
  assert.equal(await page.locator("article script").count(),0);
  await page.evaluate(() => deliver("size","large"));
  await page.waitForFunction(() => Math.abs(document.querySelector('[data-id="p20"]').getBoundingClientRect().top) < 2);
  await page.evaluate(() => deliver("mode","pages"));
  await page.waitForFunction(() => {const r = document.querySelector('[data-id="p20"]').getBoundingClientRect();return !restoring && r.left < innerWidth && r.right > 0;});
  await page.evaluate(() => {
    const article = document.querySelector("article");
    article.scrollLeft = article.clientWidth * 1.8;
  });
  await page.waitForFunction(() => {
    const article = document.querySelector("article");
    return Math.abs(article.scrollLeft - 2 * article.clientWidth) < 2;
  });
  await open("editor");
  await page.evaluate(() => deliver("open","Draft"));
  await page.locator("textarea").focus();
  await page.keyboard.press("End");
  await page.keyboard.type("!");
  const caret = await page.locator("textarea").evaluate(e=>e.selectionStart);
  await page.evaluate(() => {deliver("theme","night");deliver("back","id");});
  assert.equal(await page.locator("textarea").evaluate(e=>e.selectionStart),caret);
  assert.equal(await page.evaluate(() => window.messages.at(-1).type),"edit");
  const edit = await page.evaluate(() => window.messages.at(-1).value);
  await page.evaluate(() => { deliver("sync","saved"); deliver("ack","stale"); });
  assert.equal(await page.evaluate(() => window.messages.at(-1).type),"edit");
  await page.evaluate(value => deliver("ack", value), edit);
  assert.equal(await page.evaluate(() => window.messages.at(-1).type),"dismiss");
  await page.close();
}

(async () => {
  const server = spawn(resolve(process.argv[2] || "target/debug/reader"),["serve","127.0.0.1:0"],{env:{PATH:""}});
  let browser;
  try {
    const origin = (await once(server.stdout,"data"))[0].toString().trim().split(" ").at(-1);
    browser = await chromium.launch({channel:process.env.CHROME_CHANNEL || "chrome"});
    await test(browser,origin);
    await fixtures(browser);
    console.log("Reader, sync and document checks passed");
  } finally {
    await browser?.close();
    server.kill();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
