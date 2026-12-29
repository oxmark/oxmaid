// Draws the cases of tests/fixtures/svg13/<type>.txt as text with Mermaid 13 and writes
// tests/fixtures/text13/<type>.txt: one line per case, in the same order, then the cases of
// the text output's own, each with its source. A line holds the FNV-1a 64 hash of the text in
// each of the VARIANTS (`!<error code>` where Mermaid rejects the case) and a status.
//
// Run oracle.mjs first when the svg13 fixtures change.
//
// usage: node text-oracle.mjs [--add cases.json] [--dump dir] [types...]
//   --add   adds sources to one type's own cases: a JSON list of strings or { source }
//   --dump  writes each text to dir/<type>-<n>-<variant>.txt
import { readFileSync, writeFileSync, readdirSync, mkdirSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import mermaid from '@mermaid-js/mermaid-max';

const NOW = Date.UTC(2026, 0, 1);
const VARIANTS = [{}, { charset: 'ascii', padding: 'roomy' }, { maxWidth: 60 }];
const root = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const svgDir = join(root, 'tests/fixtures/svg13');
const outDir = join(root, 'tests/fixtures/text13');

function fnv1a64(bytes) {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) h = BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n);
  return h.toString(16).padStart(16, '0');
}

async function draw(src, ascii) {
  try {
    return (await mermaid.render('d', src, { now: NOW, format: 'ascii', ascii })).text;
  } catch (e) {
    return { error: `!${e?.code ?? 'ERROR'}` };
  }
}

const escape = (s) => s.replace(/\\/g, '\\\\').replace(/\n/g, '\\n').replace(/\t/g, '\\t');
const unescape = (s) => s.replace(/\\(.)/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c));
const linesOf = (path) =>
  existsSync(path) ? readFileSync(path, 'utf8').split('\n').filter((l) => l !== '') : [];

const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i < 0 ? undefined : args.splice(i, 2)[1];
};
const added = option('--add');
const dump = option('--dump');
if (dump) mkdirSync(dump, { recursive: true });
mermaid.initialize({ deterministic: true });
process.env.TZ ??= 'UTC';
mkdirSync(outDir, { recursive: true });
for (const file of readdirSync(svgDir).sort()) {
  const type = file.slice(0, -4);
  if (args.length && !args.includes(type)) continue;
  const shared = linesOf(join(svgDir, file)).filter((l) => l.startsWith('>>> '));
  const before = linesOf(join(outDir, file));
  const own = before.filter((l) => l.startsWith('>>> '));
  const known = new Set([...shared, ...own]);
  for (const c of added ? JSON.parse(readFileSync(added, 'utf8')) : []) {
    const head = `>>> ${escape((c.source ?? c).replace(/\r\n?/g, '\n'))}`;
    if (!known.has(head)) own.push(head);
    known.add(head);
  }
  // Keep the status of a case whose text has not changed.
  const status = new Map();
  let n = 0;
  before.forEach((l, i) => {
    if (l.startsWith('>>> ')) return;
    const head = before[i - 1]?.startsWith('>>> ') ? before[i - 1] : shared[n++];
    const [hashes, was] = l.split('\t');
    status.set(`${head}\n${hashes}`, was);
  });
  const out = [];
  for (const [i, head] of [...shared, ...own].entries()) {
    const src = unescape(head.slice(4));
    const hashes = [];
    for (const [v, ascii] of VARIANTS.entries()) {
      const text = await draw(src, ascii);
      if (dump && !text.error) writeFileSync(join(dump, `${type}-${i}-${v}.txt`), text);
      hashes.push(text.error ?? fnv1a64(Buffer.from(text, 'utf8')));
    }
    if (i >= shared.length) out.push(head);
    out.push(`${hashes.join(' ')}\t${status.get(`${head}\n${hashes.join(' ')}`) ?? 'gap'}`);
  }
  writeFileSync(join(outDir, file), out.join('\n') + '\n');
  console.log(`${type}: ${shared.length + own.length} cases`);
}
