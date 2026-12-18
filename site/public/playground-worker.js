const compiler = fetch('/playground.wasm').then(async response => {
  if (!response.ok) throw Error('Compiler unavailable. Reload to retry.');
  return WebAssembly.compile(await response.arrayBuffer());
});

onmessage = async ({data: {source, id}}) => {
  try {
    const wasm = await compiler;
    // Image dependencies export unused bindgen helpers. Single-file compilation
    // needs no host functions and must fail if any helper is actually called.
    const imports = {};
    for (const {module, name} of WebAssembly.Module.imports(wasm)) {
      (imports[module] ??= {})[name] = () => { throw Error('Unsupported compiler import: ' + name); };
    }
    const api = new WebAssembly.Instance(wasm, imports).exports;
    const bytes = new TextEncoder().encode(source);
    const ptr = api.input(bytes.length);
    new Uint8Array(api.memory.buffer, ptr, bytes.length).set(bytes);
    const size = api.run();
    const output = new Uint8Array(api.memory.buffer, api.output(), size);
    postMessage({id, ...JSON.parse(new TextDecoder().decode(output))});
  } catch (e) {
    postMessage({id, error: 'Compiler error: ' + e.message});
  }
};
