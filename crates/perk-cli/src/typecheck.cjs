// Runs only on explicit developer opt-in. Read virtual documents on stdin.
// Never transpile or import application code, run plugins or write to disk.
const fs = require("node:fs");
const path = require("node:path");
const { views } = JSON.parse(fs.readFileSync(0, "utf8"));
let ts;
try { ts = require("typescript"); }
catch {
  console.error("Install TypeScript in the application with npm install --save-dev typescript to use --typescript.");
  process.exit(1);
}

const options = {
  strict: true, noEmit: true, skipLibCheck: true, types: [],
  target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  paths: { "$lib/*": [path.resolve("src/lib/*")] }
};
const files = new Map();
const globals = path.resolve("__perk.d.ts");
files.set(globals, `
declare function $state<T>(value: T): T;
declare function $derived<T>(value: T): T;
declare function $bindable<T>(value?: T): T;
declare function $props(): any;
declare function $effect(fn: () => unknown): void;
declare function onMount(fn: () => unknown): void;
declare function onDestroy(fn: () => unknown): void;
declare function tick(): Promise<void>;
declare function reload(source: string, options?: object): void;
declare function setContext<T>(key: string, value: T): T;
declare function getContext<T>(key: string): T;
declare const feedback: Record<string,string>, values: Record<string,string>;
declare function __event<T extends string,K extends string>(tag:T, name:K,
  fn:(event:(K extends keyof HTMLElementEventMap ? HTMLElementEventMap[K] : Event)
    & {currentTarget: T extends keyof HTMLElementTagNameMap ? HTMLElementTagNameMap[T] : HTMLElement})=>unknown): void;
declare module "$operations";
declare module "$app/*";
`);

for (const view of views) {
  const name = view.path + ".ts";
  const script = ts.createSourceFile(name, view.script, options.target, true);
  // Keep the prop annotation in the original module so imported types and
  // local aliases resolve exactly as they do in the component script.
  let props = "any";
  let original = view.script;
  for (const statement of script.statements) {
    if (ts.isImportDeclaration(statement) && statement.moduleSpecifier.text === "$sources") {
      // Each page sees its own projection. Preserve the script's UTF-16 offsets.
      const start = statement.getStart(script);
      original = original.slice(0,start) + " ".repeat(statement.end-start) + original.slice(statement.end);
    }
    if (!ts.isVariableStatement(statement)) continue;
    for (const decl of statement.declarationList.declarations) {
      if (decl.type && decl.initializer && ts.isCallExpression(decl.initializer)
          && decl.initializer.expression.getText(script) === "$props")
        props = decl.type.getText(script);
    }
  }
  let code = original + "\n;\n" +
    "export default function __component(props:" + props + "): void {}\n" +
    Object.entries(view.sources).map(([name,type]) => `declare const ${name}: ${type};`).join("\n") + "\n" +
    view.params.map(p => "declare const " + p + ": string;").join("\n") + "\n";
  view.map = [{start:0, end:view.script.length, at:view.start, exact:true}];
  for (const {code:chunk, at, exact} of view.template) {
    if (at !== null) view.map.push({start:code.length,end:code.length+chunk.length,at,exact});
    code += chunk;
  }
  files.set(name, code);
}

const host = ts.createCompilerHost(options);
const read = host.readFile.bind(host);
const exists = host.fileExists.bind(host);
host.readFile = file => files.get(file) ?? read(file);
host.fileExists = file => files.has(file) || exists(file);
const program = ts.createProgram([...files.keys()], options, host);
const issues = [];
const typed = new Set(views.filter(v=>v.typed).map(v=>v.path+".ts"));
const checker = program.getTypeChecker();
for (const view of views) {
  if (!view.typed && !view.script.includes(".perk")) continue;
  const doc = program.getSourceFile(view.path + ".ts");
  // JS callers only get diagnostics in calls to typed components. Resolve
  // signatures rather than guessing the target from an import's local name.
  const calls = [];
  if (!view.typed) {
    function visit(node) {
      if (ts.isCallExpression(node) && node.getStart(doc) >= view.script.length) {
        const decl = checker.getResolvedSignature(node)?.declaration;
        if (decl?.name?.text === "__component" && typed.has(decl.getSourceFile().fileName))
          calls.push([node.getStart(doc),node.end]);
      }
      ts.forEachChild(node, visit);
    }
    visit(doc);
    if (!calls.length) continue;
  }
  const utf8 = Buffer.from(view.text);
  for (const d of [...program.getSyntacticDiagnostics(doc), ...program.getSemanticDiagnostics(doc)]) {
    if (!view.typed && !calls.some(([a,b])=>a<=d.start && d.start<b)) continue;
    const segment = view.map.find(m => m.start <= d.start && d.start < m.end);
    if (!segment || segment.at > utf8.length) continue;
    const code = segment.start === 0 ? view.script : doc.text.slice(segment.start,segment.end);
    // Some expressions are normalized while lowering directives. Use their
    // original anchor unless the spelling and source span match precisely.
    const exact = segment.exact && (segment.start === 0 || utf8.subarray(segment.at,segment.at+Buffer.byteLength(code)).toString() === code);
    // Bindings synthesize handlers with local runtime names and a synthetic
    // receiver. They have no source text to type-check or underline.
    if (segment.exact && !exact && segment.start >= view.script.length && !/^[\w$]+(?:\.[\w$]+)*$/.test(code)) continue;
    const start = segment.at + (exact ? Buffer.byteLength(code.slice(0,d.start-segment.start)) : 0);
    const prefix = utf8.subarray(0,start).toString();
    const length = exact ? Buffer.byteLength(doc.text.slice(d.start,Math.min(d.start+d.length,segment.end))) :
      Buffer.byteLength(utf8.subarray(start).toString().match(/^[\w$:-]+/u)?.[0] ?? "");
    issues.push({file:view.path,start,end:start+length,
      line:prefix.split("\n").length,column:Array.from(prefix.slice(prefix.lastIndexOf("\n")+1)).length+1,
      message:`TS${d.code}: ${ts.flattenDiagnosticMessageText(d.messageText,"\n")}`});
  }
}
process.stdout.write(JSON.stringify(issues));
