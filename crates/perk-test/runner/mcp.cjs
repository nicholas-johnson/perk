const { McpServer } = require('@modelcontextprotocol/sdk/server/mcp.js');
const { StdioServerTransport } = require('@modelcontextprotocol/sdk/server/stdio.js');
const { z } = require('zod');
const { spawn } = require('node:child_process');
const { validate } = require('./steps.cjs');

async function serve(session, childArgs = []) {
  const server = new McpServer({ name: 'perk-test', version: require('./package.json').version });
  let pending = Promise.resolve();
  function tool(name, description, inputSchema, fn) {
    server.registerTool('perk_' + name, { description, inputSchema }, (args) => {
      const result = pending.then(async () => {
        const data = await fn(args);
        if (Buffer.isBuffer(data))
          return { content: [{ type: 'image', mimeType: 'image/png', data: data.toString('base64') }] };
        return { content: [{ type: 'text', text: typeof data === 'string' ? data : JSON.stringify(data) }] };
      });
      pending = result.catch(() => {});
      return result;
    });
  }
  const target = {
    role: z.string().optional(),
    name: z.string().optional(),
    label: z.string().optional(),
    text: z.string().optional(),
    selector: z.string().optional(),
    button: z.string().optional(),
    heading: z.string().optional(),
    level: z.number().optional(),
    testId: z.string().optional(),
    link: z.string().optional(),
    placeholder: z.string().optional(),
  };
  const action = (op, schema, make = (a) => a) =>
    tool(
      op,
      'Perform ' + op + ' on the running page and return its accessibility tree',
      schema,
      async (a) => {
        await session.step({ [op]: make(a) });
        return session.snapshot();
      },
    );
  tool('open', 'Open an app path', { path: z.string() }, async (a) => {
    await session.step({ goto: a.path });
    return session.snapshot();
  });
  action('click', target);
  action('hover', target);
  action('select', { ...target, value: z.string() });
  action('offline', { enabled: z.boolean() }, (a) => a.enabled);
  tool(
    'mock',
    'Mock or delay a request for this browser session',
    {
      path: z.string(),
      method: z.string().optional(),
      delay: z.number().optional(),
      status: z.number().optional(),
      body: z.string().optional(),
      abort: z.boolean().optional(),
    },
    async ({ path, method, ...reply }) => {
      const page = await session.open();
      await require('./fixtures.cjs').fixtures(page, page.url()).mockRequest(path, reply, method);
      return 'Mock installed';
    },
  );
  tool(
    'viewport',
    'Change viewport size',
    { width: z.number().int().positive(), height: z.number().int().positive() },
    async (size) => {
      await (await session.open()).setViewportSize(size);
      return session.snapshot();
    },
  );
  action('fill', { ...target, value: z.string() });
  action('press', { key: z.string() }, (a) => a.key);
  action('expect', {
    ...target,
    visible: z.boolean().optional(),
    disabled: z.boolean().optional(),
    enabled: z.boolean().optional(),
    checked: z.boolean().optional(),
    focused: z.boolean().optional(),
    accessibleName: z.string().optional(),
    count: z.number().optional(),
    value: z.string().optional(),
    url: z.string().optional(),
  });
  tool('snapshot', 'Read the accessibility tree', {}, () => session.snapshot());
  tool('network', 'Recent HTTP responses', {}, () => session.network);
  tool('console', 'Recent console output and errors', {}, () => session.messages);
  tool('screenshot', 'Capture the viewport', {}, async () => (await session.open()).screenshot());
  tool('test_failure', 'Failure details from the previous run', {}, () =>
    require('./diagnostics.cjs').failures(),
  );
  tool('accessibility', 'Run accessibility checks', {}, async () =>
    require('./diagnostics.cjs').accessibility(await session.open()),
  );
  tool('test_record', 'Start recording test steps', {}, () => session.record());
  tool(
    'test_save',
    'Save recorded steps to a new test',
    { name: z.string(), format: z.enum(['typescript', 'yaml']).optional() },
    (a) => session.save(a.name, a.format),
  );
  tool('test_validate', 'Validate a YAML test', { yaml: z.string() }, (a) => {
    const valid = validate(require('yaml').parse(a.yaml));
    return { valid, errors: validate.errors };
  });
  function runner(args) {
    return new Promise((resolve, reject) => {
      const child = spawn(
        process.execPath,
        [require.resolve('./cli.cjs'), 'test', '--json', ...childArgs, ...args],
        {
          stdio: ['ignore', 'pipe', 'inherit'],
        },
      );
      let data = '';
      child.stdout.on('data', (chunk) => (data += chunk));
      child.on('error', reject);
      child.on('close', (code) => {
        let report;
        try {
          report = JSON.parse(data);
        } catch {
          report = data;
        }
        resolve({ code, report });
      });
    });
  }
  const latest = () => require('./coverage.cjs').latest();
  tool('coverage', 'Last suite coverage totals', {}, () => latest().totals);
  tool('uncovered', 'Unexercised compiler probes', { route: z.string().optional() }, (a) =>
    latest().items.filter((i) => !i.hit && (!a.route || a.route === i.route)),
  );
  tool('test_coverage', 'Coverage by test', {}, () => latest().tests);
  async function discover(kind) {
    await session.open();
    return (session.manifest.length ? session.manifest : latest().items).filter((p) => p.kind === kind);
  }
  tool('routes', 'Routes in this test build', {}, () => discover('routes'));
  tool('components', 'Components in this test build', {}, () => discover('components'));
  tool('component_tree', 'Mounted component instances', {}, () => session.components());
  tool('render_trace', 'Recent handler, state and renderer events', {}, () => session.trace);
  tool('element_source', 'Find a server-rendered control’s handler in source', target, (a) =>
    session.source(a),
  );
  for (const kind of ['actions', 'sources']) {
    tool(kind.slice(0, -1) + '_calls', 'Server ' + kind + ' called in this session', {}, () =>
      require('./coverage.cjs')
        .events()
        .filter(([k]) => k === kind),
    );
    tool(kind, 'Discover registered ' + kind, {}, async () => {
      await session.open();
      if (kind === 'actions' && process.env.PERK_TEST_EVENTS)
        return require('./coverage.cjs')
          .events()
          .filter(([k]) => k === 'registered')
          .map(([, name]) => name);
      return discover(kind);
    });
  }
  tool('state', 'Inspect the current test build state', {}, async () =>
    (await session.open()).evaluate(() =>
      globalThis.__perkState ? JSON.parse(JSON.stringify(globalThis.__perkState)) : null,
    ),
  );
  tool('tests', 'List browser tests', {}, () => runner(['--list']));
  tool(
    'test_run',
    'Run the browser suite',
    { filter: z.string().optional(), coverage: z.boolean().optional() },
    (a) => runner([...(a.filter ? ['--filter', a.filter] : []), ...(a.coverage ? ['--coverage'] : [])]),
  );
  await server.connect(new StdioServerTransport());
  await new Promise((resolve) => {
    server.server.onclose = resolve;
  });
  await pending;
  await session.close();
}
module.exports = { serve };
