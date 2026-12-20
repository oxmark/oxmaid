// Renders every case of tests/fixtures/svg/<type>.txt with Mermaid 13 and
// writes tests/fixtures/svg13/<type>.txt: the same sources, each followed by
// the FNV-1a 64 hash and length of Mermaid 13's SVG and a status. A type with
// no tests/fixtures/svg file (json, new in Mermaid 13) keeps the sources of
// its svg13 file.
//
// Mermaid runs in Node through @mermaid-js/mermaid-max (every first-party
// diagram, plus the hand-drawn, ELK, grid and tidy-tree plugins), with
// `deterministic: true` so text is measured with Mermaid's own font tables,
// the id `d`, and `now` fixed to NOW (the instant Gantt charts take as today).
// A case Mermaid rejects is stored with the hash `!<error code>`.
//
// usage: node oracle.mjs [types...]   (default: every fixture file)
import { readFileSync, writeFileSync, readdirSync, mkdirSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import mermaid from '@mermaid-js/mermaid-max';

export const NOW = Date.UTC(2026, 0, 1);
const root = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const inDir = join(root, 'tests/fixtures/svg');
const outDir = join(root, 'tests/fixtures/svg13');

function fnv1a64(bytes) {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) h = BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n);
  return h.toString(16).padStart(16, '0');
}

async function renderOnce(src) {
  try {
    const r = await mermaid.render('d', src, { now: NOW });
    const bytes = Buffer.from(r.svg, 'utf8');
    return { hash: fnv1a64(bytes), len: bytes.length };
  } catch (e) {
    return { hash: `!${e?.code ?? 'ERROR'}`, len: 0 };
  }
}

mermaid.initialize({ deterministic: true });
process.env.TZ ??= 'UTC';
const wanted = process.argv.slice(2);
mkdirSync(outDir, { recursive: true });
// A type Mermaid 12 lacks (json) has no tests/fixtures/svg file: its sources
// are the ones already in its svg13 file.
const files = new Set([...readdirSync(inDir), ...readdirSync(outDir)]);
for (const file of [...files].filter((f) => f.endsWith('.txt')).sort()) {
  const type = file.slice(0, -4);
  if (wanted.length && !wanted.includes(type)) continue;
  const source = existsSync(join(inDir, file)) ? join(inDir, file) : join(outDir, file);
  const lines = readFileSync(source, 'utf8').split('\n').filter((l) => l !== '');
  const old = new Map();
  const outPath = join(outDir, file);
  if (existsSync(outPath)) {
    const prev = readFileSync(outPath, 'utf8').split('\n').filter((l) => l !== '');
    for (let i = 0; i + 1 < prev.length; i += 2) old.set(prev[i] + '\n' + prev[i + 1].split('\t').slice(0, 2).join('\t'), prev[i + 1].split('\t')[2]);
  }
  const out = [];
  for (let i = 0; i + 1 < lines.length; i += 2) {
    const head = lines[i];
    const src = unescape(head.slice(4));
    const a = await renderOnce(src);
    const b = await renderOnce(src);
    let status = a.hash === b.hash && a.len === b.len ? 'gap' : 'random';
    const data = `${a.hash}\t${a.len}`;
    // Keep the status of a case whose expected output has not changed.
    const kept = old.get(head + '\n' + data);
    if (status === 'gap' && kept) status = kept;
    out.push(head, `${data}\t${status}`);
  }
  writeFileSync(outPath, out.join('\n') + '\n');
  console.log(`${type}: ${out.length / 2} cases`);
}

function unescape(s) {
  let out = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === '\\' && i + 1 < s.length) {
      const n = s[++i];
      out += n === 'n' ? '\n' : n === 't' ? '\t' : n;
    } else out += c;
  }
  return out;
}
