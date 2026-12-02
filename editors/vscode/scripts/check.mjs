// Tokenizes every .perk file in the repository with the same TextMate engine
// VS Code uses, and fails if the grammar loses its place.
//
//   npm run check                 check every .perk file
//   npm run check -- --dump FILE  print each token's scopes for one file
//
// The embedded JavaScript and CSS grammars come from a local VS Code (or
// Cursor) install. Set VSCODE_EXTENSIONS to its `extensions` folder if it
// isn't found automatically.

import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import vsctm from "vscode-textmate";
import oniguruma from "vscode-oniguruma";

const here = dirname(fileURLToPath(import.meta.url));
const extRoot = join(here, "..");
const repoRoot = join(extRoot, "..", "..");
const require = createRequire(import.meta.url);

const builtins = [
  process.env.VSCODE_EXTENSIONS,
  "/Applications/Visual Studio Code.app/Contents/Resources/app/extensions",
  "/Applications/Cursor.app/Contents/Resources/app/extensions",
  "/usr/share/code/resources/app/extensions",
].find((p) => p && existsSync(join(p, "javascript")));
if (!builtins) {
  console.error("Could not find VS Code's built-in grammars; set VSCODE_EXTENSIONS.");
  process.exit(2);
}

const grammarFiles = {
  "source.perk": join(extRoot, "syntaxes", "perk.tmLanguage.json"),
  "source.js": join(builtins, "javascript", "syntaxes", "JavaScript.tmLanguage.json"),
  "source.css": join(builtins, "css", "syntaxes", "css.tmLanguage.json"),
};

const wasm = readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm")).buffer;
await oniguruma.loadWASM(wasm);
const registry = new vsctm.Registry({
  onigLib: Promise.resolve({
    createOnigScanner: (p) => new oniguruma.OnigScanner(p),
    createOnigString: (s) => new oniguruma.OnigString(s),
  }),
  loadGrammar: async (scope) => {
    const file = grammarFiles[scope];
    return file ? vsctm.parseRawGrammar(readFileSync(file, "utf8"), file) : null;
  },
});
const grammar = await registry.loadGrammar("source.perk");

function tokenize(text) {
  let stack = vsctm.INITIAL;
  const lines = text.split(/\r?\n/);
  const out = [];
  lines.forEach((line, i) => {
    const r = grammar.tokenizeLine(line, stack);
    for (const t of r.tokens) {
      out.push({ line: i + 1, col: t.startIndex + 1, text: line.slice(t.startIndex, t.endIndex), scopes: t.scopes });
    }
    stack = r.ruleStack;
  });
  return { tokens: out, depth: stack.depth };
}

function* perkFiles(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (["node_modules", "target", ".git", "dist"].includes(e.name)) continue;
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* perkFiles(p);
    else if (e.name.endsWith(".perk")) yield p;
  }
}

const dump = process.argv.indexOf("--dump");
if (dump !== -1) {
  const { tokens } = tokenize(readFileSync(process.argv[dump + 1], "utf8"));
  for (const t of tokens) {
    if (!t.text.trim()) continue;
    console.log(`${t.line}:${t.col}\t${JSON.stringify(t.text)}\t${t.scopes.slice(1).join(" ")}`);
  }
  process.exit(0);
}

const has = (t, s) => t.scopes.some((x) => x === s || x.startsWith(s + "."));
const problems = [];
let count = 0;
for (const file of perkFiles(repoRoot)) {
  count++;
  const name = relative(repoRoot, file);
  const { tokens, depth } = tokenize(readFileSync(file, "utf8"));
  const fail = (t, msg) => problems.push(`${name}:${t.line}:${t.col} ${msg} (${JSON.stringify(t.text)}: ${t.scopes.join(" ")})`);
  if (depth !== 1) problems.push(`${name}: a rule is still open at the end of the file (depth ${depth})`);
  for (const t of tokens) {
    if (has(t, "invalid")) fail(t, "invalid token");
    // Embedded JS and CSS must stay inside their <script> and <style> blocks.
    if (has(t, "source.js") && !has(t, "meta.script.perk")) fail(t, "JavaScript scope leaked outside <script>");
    if (has(t, "source.css") && !has(t, "meta.style.perk")) fail(t, "CSS scope leaked outside <style>");
    // Block tags are keywords wherever they appear in the markup.
    if (/^(#if|#each|:else|\/if|\/each)$/.test(t.text.trim()) || /^(if|each|else)$/.test(t.text)) {
      if (!has(t, "meta.script.perk") && !has(t, "keyword.control")) fail(t, "block tag not highlighted");
    }
  }
  const src = readFileSync(file, "utf8").split(/\r?\n/);
  for (const t of tokens) {
    // `let:x` directives bind a name.
    if (t.text === "let" && src[t.line - 1].slice(t.col - 1).startsWith("let:") && !has(t, "keyword.control.directive.perk") && !has(t, "meta.script.perk")) {
      fail(t, "let: directive not highlighted");
    }
    // An unquoted value is a value, not another attribute name.
    if (has(t, "entity.other.attribute-name") && src[t.line - 1][t.col - 2] === "=") fail(t, "attribute value scoped as a name");
    // Elements outside <script>/<style> are tags, not text.
    if (/^[A-Za-z]/.test(t.text) && src[t.line - 1][t.col - 2] === "<" && !has(t, "meta.script.perk") && !has(t, "meta.style.perk")) {
      if (!has(t, "entity.name.tag") && !has(t, "support.class.component.perk")) fail(t, "tag name not highlighted");
    }
  }
}

if (problems.length) {
  console.error(problems.join("\n"));
  console.error(`\n${problems.length} problem(s) in ${count} files`);
  process.exit(1);
}
console.log(`ok: ${count} .perk files tokenized cleanly`);
