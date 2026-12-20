// Renders every fixture case (tests/fixtures/svg/<type>.txt) with REC_OUT set, so the patched
// engines record each call. usage: REC_OUT=calls.jsonl node run.mjs [types...]
import { readFileSync, readdirSync } from 'node:fs';
import mermaid from '@mermaid-js/mermaid-max';
const inDir = process.env.FIXTURES;
mermaid.initialize({ deterministic: true });
process.env.TZ ??= 'UTC';
const wanted = process.argv.slice(2);
function unescape(s) {
  let out = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === '\\' && i + 1 < s.length) { const n = s[++i]; out += n === 'n' ? '\n' : n === 't' ? '\t' : n; } else out += c;
  }
  return out;
}
for (const file of readdirSync(inDir).filter((f) => f.endsWith('.txt')).sort()) {
  const type = file.slice(0, -4);
  if (wanted.length && !wanted.includes(type)) continue;
  const lines = readFileSync(`${inDir}/${file}`, 'utf8').split('\n').filter((l) => l !== '');
  let k = 0;
  for (let i = 0; i + 1 < lines.length; i += 2, k++) {
    globalThis.__recCase = `${process.env.CASE_PREFIX ?? ''}${type}:${k}`;
    try { await mermaid.render('d', unescape(lines[i].slice(4)), { now: Date.UTC(2026, 0, 1) }); } catch {}
  }
}
