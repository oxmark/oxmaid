// Turns recorded `grid` calls (JSON lines written by ../rec.mjs) into
// tests/fixtures/v13-layout/grid.txt: one distinct call per line,
//   <case> TAB {"graph": <LayoutGraph>, "grid": <ctx.config.grid>, "limits"?: <Limits>} TAB <FNV-1a 64 of the output>
// where the output is the canonical model (../fixtures.mjs `canonModel`) followed by one
// `W <code> <message>` line per warning, or `ERR <message>`. With --full DIR, the canonical
// outputs too (DIR/grid.txt).
//
// usage: node fixtures.mjs calls.jsonl OUT_DIR [--full DIR]
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';

const [src, outDir, flag, fullDir] = process.argv.slice(2);
const dec = (v) => {
  if (v === 'NaN') return NaN;
  if (v === 'Infinity') return Infinity;
  if (v === '-Infinity') return -Infinity;
  if (v === '-0') return -0;
  return v;
};
const n = (v) => String(dec(v));
const entries = (m) => (m && m.__map ? m.__map : Object.entries(m ?? {}));
const pt = (p) => (p ? `${n(p.x)} ${n(p.y)}` : '-');

// As ../fixtures.mjs spells a LayoutModel (that file runs when imported).
function canonModel(m) {
  const out = [`${n(m.width)} ${n(m.height)} ${m.direction ?? '-'}`];
  for (const [id, v] of entries(m.nodes)) out.push(`N ${id} ${n(v.x)} ${n(v.y)} ${n(v.width)} ${n(v.height)}`);
  for (const [id, e] of entries(m.edges)) {
    const pts = e.points.map((p) => `${n(p.x)},${n(p.y)},${p.axis ?? '-'}`).join(';');
    out.push(`E ${id} ${e.ports?.source ?? '-'} ${e.ports?.target ?? '-'} ${pts} L ${pt(e.label)} S ${pt(e.startLabel)} T ${pt(e.endLabel)} C ${e.curve ?? '-'} R ${e.radius === undefined ? '-' : n(e.radius)}`);
  }
  for (const [id, g] of entries(m.groups)) out.push(`G ${id} ${n(g.x)} ${n(g.y)} ${n(g.width)} ${n(g.height)} ${pt(g.title)}`);
  return out.join('\n');
}

function fnv(s) {
  let h = 0xcbf29ce484222325n;
  for (const b of Buffer.from(s, 'utf8')) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn;
  return h.toString(16).padStart(16, '0');
}

const lines = [];
const full = [];
const seen = new Set();
for (const l of readFileSync(src, 'utf8').split('\n')) {
  if (!l) continue;
  const r = JSON.parse(l);
  if (r.e !== 'grid') continue;
  const c =
    r.err !== undefined
      ? `ERR ${r.err}`
      : [canonModel(r.m.model), ...r.m.warns.map((w) => `W ${w.code} ${w.message}`)].join('\n');
  const inp = JSON.stringify({ graph: r.g[0], grid: r.c?.grid, limits: r.c?.limits });
  const key = `${inp}\t${fnv(c)}`;
  if (seen.has(key)) continue;
  seen.add(key);
  lines.push(`${r.case}\t${inp}\t${fnv(c)}`);
  full.push(`${r.case}\t${c.replaceAll('\n', '|')}`);
}
mkdirSync(outDir, { recursive: true });
writeFileSync(`${outDir}/grid.txt`, lines.join('\n') + '\n');
if (flag === '--full') {
  mkdirSync(fullDir, { recursive: true });
  writeFileSync(`${fullDir}/grid.txt`, full.join('\n') + '\n');
}
