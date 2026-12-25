const assert = require('node:assert/strict');
const { once } = require('node:events');
const http = require('node:http');
const { test } = require('node:test');
const { maestroFlow, phoneLink } = require('./paired.cjs');

test('Maestro receives a full command for every offline restart', () => {
  const launch = { launchApp: { stopApp: true } };
  const output = maestroFlow('demo', 'Restart', [launch, launch, launch]);
  assert.equal(output.match(/launchApp:/g).length, 3);
  assert.doesNotMatch(output, /[&*]a\d+/);
});

test('disconnect ends a live poll and only blocks the phone', { timeout: 5000 }, async t => {
  const app = http.createServer((req, res) => {
    if (req.url === '/poll') res.write('waiting');
    else res.end('online');
  });
  app.listen(0, '127.0.0.1');
  await once(app, 'listening');
  t.after(() => { app.close(); app.closeAllConnections(); });
  const port = app.address().port;
  const link = await phoneLink(0, port);
  t.after(() => link.close());
  const browser = 'http://127.0.0.1:' + port;
  const phone = 'http://127.0.0.1:' + link.port;
  const poll = await fetch(phone + '/poll');
  const interrupted = assert.rejects(poll.text());
  link.disconnect();
  await interrupted;
  await assert.rejects(fetch(phone));
  assert.equal(await (await fetch(browser)).text(), 'online');
  link.reconnect();
  assert.equal(await (await fetch(phone)).text(), 'online');
});

test('iOS driver recovery distinguishes the selected simulator and the test driver', () => {
  const { drivers } = require('./ios-driver.cjs');
  const line = (pid, state, device, app) =>
    ' ' + pid + ' ' + state + ' /Library/Developer/CoreSimulator/Devices/' + device +
    '/data/Containers/Bundle/Application/GUID/' + app + '.app/' + app;
  const driver = 'maestro-driver-iosUITests-Runner';
  const listing = [
    line(12, 'Ts', 'sim-1', driver),
    line(13, 'Rs', 'sim-1', driver),
    line(14, 'Ts', 'sim-2', driver),
    line(15, 'Ts', 'sim-1', 'Checklist'),
  ].join('\n');
  assert.deepEqual([...drivers(listing, 'sim-1')], [[12, true], [13, false]]);
});
