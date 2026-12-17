const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

function lcov(items) {
  const files = new Map();
  for (const item of items) {
    if (!item.line || !['handlers', 'loops', 'branches', 'loading', 'errors'].includes(item.kind)) continue;
    if (!files.has(item.file)) files.set(item.file, new Map());
    const lines = files.get(item.file);
    if (!lines.has(item.line)) lines.set(item.line, []);
    lines.get(item.line).push(item);
  }
  let output = '';
  for (const [file, lines] of files) {
    output += 'TN:Perk\nSF:' + file + '\n';
    for (const [line, points] of lines) {
      output += 'DA:' + line + ',' + Number(points.some((p) => p.hit)) + '\n';
      points.forEach((p, i) => {
        if (['branches', 'loops'].includes(p.kind))
          output += 'BRDA:' + line + ',0,' + i + ',' + Number(p.hit) + '\n';
      });
    }
    output += 'end_of_record\n';
  }
  return output;
}

function changed(items, base) {
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8' });
  const ref = git('rev-parse', '--verify', '--end-of-options', base + '^{commit}').trim();
  const newFiles = new Set(git('ls-files', '-z', '--others', '--exclude-standard', '--', 'src').split('\0'));
  const diff = git('diff', '--relative', '--no-color', '--no-ext-diff', '-U0', ref, '--', 'src');
  let file;
  const ranges = new Map();
  for (const line of diff.split('\n')) {
    if (line.startsWith('+++ b/')) {
      file = line.slice(6);
      ranges.set(file, []);
    }
    const hunk = line.match(/^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@/);
    if (hunk && file) ranges.get(file).push([Number(hunk[1]), Number(hunk[2] ?? 1)]);
  }
  return items.filter(
    (p) =>
      newFiles.has(p.file) || ranges.get(p.file)?.some(([start, n]) => p.line >= start && p.line < start + n),
  );
}

function html(dir, report) {
  const escape = (s) => String(s).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  const rows = report.items
    .map((p) => {
      const tests = report.tests
        .filter((t) => t.hits.includes(p.id))
        .map((t) => escape(t.name))
        .join('<br>');
      return (
        '<tr class="' +
        (p.hit ? 'covered' : 'missed') +
        '"><td>' +
        (p.hit ? (p.assertionObserved === false ? 'Hit without assertion' : 'Covered') : 'Missed') +
        '</td><td>' +
        escape(p.route) +
        '</td><td>' +
        escape(p.kind) +
        '</td><td>' +
        escape(p.label) +
        '</td><td>' +
        escape(p.file) +
        ':' +
        p.line +
        '</td><td>' +
        tests +
        '</td></tr>'
      );
    })
    .join('');
  const summary = Object.entries(report.totals)
    .map(
      ([kind, t]) =>
        '<div>' +
        escape(kind) +
        '<strong>' +
        t.covered +
        ' / ' +
        t.total +
        '</strong><progress max="100" value="' +
        t.percent +
        '"></progress></div>',
    )
    .join('');
  const doc = `<!doctype html><meta charset="utf-8"><title>Perk coverage</title>
<style>
body{font:15px system-ui;margin:4vw;color:#19314b}td,th{padding:.8em;border-bottom:1px solid #dde4ec;text-align:left}
table{border-collapse:collapse;width:100%}section{display:flex;gap:2rem;flex-wrap:wrap;margin:2em 0}
strong{display:block;font-size:24px}progress{width:120px;accent-color:#147557}
input{padding:9px;border:1px solid #bbc9d9;border-radius:5px;margin-right:1em}
.covered td:first-child{color:#137052}.missed td:first-child{color:#ba3c1d}
</style><h1>Perk coverage</h1><section>${summary}</section>
<input id="query" placeholder="Filter by route, file or test"><label><input type="checkbox" id="only">Show missed only</label>
<table><thead><tr><th>Status<th>Route<th>Kind<th>Label<th>Location<th>Tests</tr></thead><tbody>${rows}</tbody></table>
<script>document.oninput=()=>{for(const row of document.querySelectorAll("tbody tr"))row.hidden=(only.checked&&row.className==="covered")||!row.textContent.toLowerCase().includes(query.value.toLowerCase())}</script>`;
  fs.writeFileSync(path.join(dir, 'index.html'), doc);
}
module.exports = { lcov, changed, html };
