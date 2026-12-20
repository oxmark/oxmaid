// Renders every case of one fixture file (tests/fixtures/svg13/<type>.txt) with Mermaid 13 into
// OUT/<n>.svg (n from 0, as OXMAID_CONFORMANCE_OUT numbers them), with warnings in OUT/<n>.warn.
// usage: TZ=UTC node render-cases.mjs <fixture.txt> <out-dir>
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import mermaid from '@mermaid-js/mermaid-max';
const [file, out] = process.argv.slice(2);
mermaid.initialize({ deterministic: true });
process.env.TZ ??= 'UTC';
mkdirSync(out, { recursive: true });
function unescape(s) {
  let r = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === '\\' && i + 1 < s.length) { const n = s[++i]; r += n === 'n' ? '\n' : n === 't' ? '\t' : n; } else r += c;
  }
  return r;
}
const lines = readFileSync(file, 'utf8').split('\n').filter((l) => l !== '');
for (let i = 0, k = 0; i + 1 < lines.length; i += 2, k++) {
  const src = unescape(lines[i].slice(4));
  writeFileSync(`${out}/${k}.mmd`, src);
  try {
    const r = await mermaid.render('d', src, { now: Date.UTC(2026, 0, 1) });
    writeFileSync(`${out}/${k}.svg`, r.svg);
    writeFileSync(`${out}/${k}.warn`, r.warnings.map((w) => `${w.code}: ${w.message}`).join('\n'));
  } catch (e) {
    writeFileSync(`${out}/${k}.svg`, `error ${e?.code}: ${e?.message}`);
  }
}
