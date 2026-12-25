// Opt-in workaround for Xcode leaving its Maestro test runner stopped at
// launch. Never resume an app, a pre-existing driver or a different device.
const { execFileSync } = require('node:child_process');

function drivers(listing, device) {
  const result = new Map();
  const base = '/CoreSimulator/Devices/' + device + '/data/Containers/Bundle/Application/';
  const runner = 'maestro-driver-iosUITests-Runner';
  for (const line of listing.split('\n')) {
    const match = line.match(/^\s*(\d+)\s+(\S+)\s+(.+)$/);
    if (!match) continue;
    const [, pid, state, file] = match;
    const parts = file.split(base)[1]?.split('/');
    if (parts?.length !== 3 || parts[1] !== runner + '.app' || parts[2] !== runner) continue;
    result.set(Number(pid), state.startsWith('T'));
  }
  return result;
}

async function withDriverRecovery(device, test) {
  const scan = () => drivers(execFileSync('/bin/ps', ['-axo', 'pid=,state=,comm='], {
    encoding: 'utf8', timeout: 5000,
  }), device);
  const existing = scan();
  const stopped = new Map();
  const timer = setInterval(() => {
    try {
      for (const [pid, suspended] of scan()) {
        if (existing.has(pid)) continue;
        // Only intervene at launch. A running test may later stop in a debugger.
        if (!suspended) return clearInterval(timer);
        if (!stopped.has(pid)) stopped.set(pid, Date.now());
        else if (Date.now() - stopped.get(pid) >= 12000) {
          clearInterval(timer);
          process.kill(pid, 'SIGCONT');
          console.log('Resumed suspended Maestro driver on', device);
          return;
        }
      }
    } catch (error) {
      console.warn('Could not check Maestro driver:', error.message);
    }
  }, 3000);
  try {
    await test();
  } finally {
    clearInterval(timer);
  }
}

module.exports = { drivers, withDriverRecovery };
