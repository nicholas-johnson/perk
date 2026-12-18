const samples = {
  counter: `<script>
  let count = $state(0);
</script>

<p>Pages read</p>
<h1>{count}</h1>
<button onclick={() => count++}>Read a page</button>
<button onclick={() => count = 0}>Start over</button>

<style>
  h1 { font-size: 5rem; margin: 0 0 1rem; }
  button { background: #ff7a2f; padding: 12px 18px;
    border: 0; border-radius: 8px; cursor: pointer; }
</style>`,
  greeting: `<script>
  let name = $state("reader");
</script>

<label>Your name <input bind:value={name}></label>
<h1>Hello, {name}!</h1>`,
  reader: `<script>
  let large = $state(false);
</script>

<button onclick={() => large = !large}>
  {large ? "Smaller text" : "Larger text"}
</button>
<p class:large={large}>The lighthouse blinked twice.
It had been empty for years.</p>

<style>
  p { font: 20px/1.6 Georgia, serif; }
  .large { font-size: 32px; }
</style>`,
  static: `<article>
  <small>CHAPTER ONE</small>
  <h1>The night train</h1>
  <p>At midnight, the train stopped by the sea.</p>
</article>

<style>
  article { font: 20px/1.6 Georgia, serif; }
  small { color: #a4420b; letter-spacing: .15em; }
</style>`
};
const $ = selector => document.querySelector(selector);
const editor = $('#source'), sample = $('#sample');
let frame = $('.lab iframe');
const status = $('#status'), output = $('#output');
const worker = new Worker('/playground-worker.js');
let view = 'preview', result, rendered, id = 0, timer;

function display() {
  const preview = view === 'preview' && !result?.error;
  frame.hidden = !preview;
  output.hidden = preview;
  if (preview && result && rendered !== result.id) {
    render(result);
    rendered = result.id;
  }
  output.textContent = result?.error || result?.[view] || (result ? 'No ' + (view === 'js' ? 'page JavaScript' : 'CSS') + ' generated.' : '');
  document.querySelectorAll('[data-view]').forEach(b => b.setAttribute('aria-pressed', b.dataset.view === view));
}

// Only fixed sample names come from the URL. Edited source runs in an opaque
// sandbox with its own module scope and no network or parent DOM access.
function render({runtime, module, css}) {
  const literal = s => JSON.stringify(s).replaceAll('<', '\\u003c');
  // Navigating a previously hidden iframe can leave Chromium with a zero-size
  // document. Mount each new preview in a fresh frame with the same sandbox.
  const next = frame.cloneNode(false);
  next.srcdoc = `<!doctype html><meta charset="utf-8">
    <meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
    <style>body{padding:6%;font:18px/1.5 system-ui;color:#211812}button,input{font:inherit}</style>
    <body><script type="module">
      const url = code => URL.createObjectURL(new Blob([code], {type:'text/javascript'}));
      const style = document.createElement('style');
      style.textContent = ${literal(css || '')};
      document.head.append(style);
      try {
        await import(url(${literal(module)}.replace('./__RUNTIME__', url(${literal(runtime)}))));
      } catch (e) { document.body.textContent = 'Preview failed: ' + e.message; }
    </script>`;
  frame.replaceWith(next);
  frame = next;
}
worker.onmessage = ({data}) => {
  if (data.id !== id) return;
  result = data;
  status.textContent = data.error ? 'Check source' : 'Compiled';
  display();
};
worker.onerror = () => { status.textContent = 'Compiler unavailable'; };
function compile(delay = 0) {
  clearTimeout(timer);
  id++;
  status.textContent = 'Compiling…';
  timer = setTimeout(() => worker.postMessage({id, source:editor.value}), delay);
}
function reset() {
  editor.value = samples[sample.value];
  compile();
}
editor.oninput = () => compile(300);
$('#reset').onclick = reset;
$('#save').onclick = () => {
  const a = document.createElement('a');
  a.download = 'index.perk';
  a.href = URL.createObjectURL(new Blob([editor.value], {type:'text/plain'}));
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
};
document.querySelectorAll('[data-view]').forEach(b => b.onclick = () => { view = b.dataset.view; display(); });
sample.onchange = () => { history.replaceState(null, '', '?sample=' + sample.value); reset(); };
const initial = new URLSearchParams(location.search).get('sample');
if (Object.hasOwn(samples, initial)) sample.value = initial;
reset();
