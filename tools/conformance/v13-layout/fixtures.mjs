// Turns recorded engine calls (JSON lines written by rec.mjs) into the replay
// fixtures of src/v13/core/layout: one line per call,
//   <case> TAB <input JSON> TAB <FNV-1a 64 of the canonical output, hex>
// and, with --full DIR, the canonical outputs themselves (DIR/<engine>.txt,
// one `<case> TAB <canonical with \n as |>` per line) for debugging.
//
// usage: node fixtures.mjs calls.jsonl OUT_DIR [--full DIR]
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';

const [src, outDir, flag, fullDir] = process.argv.slice(2);
const PX = { portPitch: 16, minPitch: 8, portSep: 20, trackMargin: 18, trackPitch: 10, trackSpread: 14,
  levelMargin: 28, levelPitch: 12, levelLead: 12, levelClear: 8, levelTouch: 4, snap: 12, bendSnap: 24,
  leanClear: 40, fan: 24, loop: 26, loopGap: 6, loopLabel: 28, corner: 12, turnBreakpoint: 640,
  endLabelAlong: 4, endLabelAcross: 6 };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// Decodes rec.mjs's encodings of numbers that JSON cannot spell.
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

/** The canonical text of a LayoutModel: what the Rust replay prints too. */
export function canonModel(m) {
  const out = [`${n(m.width)} ${n(m.height)} ${m.direction ?? '-'}`];
  for (const [id, v] of entries(m.nodes)) out.push(`N ${id} ${n(v.x)} ${n(v.y)} ${n(v.width)} ${n(v.height)}`);
  for (const [id, e] of entries(m.edges)) {
    const pts = e.points.map((p) => `${n(p.x)},${n(p.y)},${p.axis ?? '-'}`).join(';');
    out.push(`E ${id} ${e.ports?.source ?? '-'} ${e.ports?.target ?? '-'} ${pts} L ${pt(e.label)} S ${pt(e.startLabel)} T ${pt(e.endLabel)} C ${e.curve ?? '-'} R ${e.radius === undefined ? '-' : n(e.radius)}`);
  }
  for (const [id, g] of entries(m.groups)) out.push(`G ${id} ${n(g.x)} ${n(g.y)} ${n(g.width)} ${n(g.height)} ${pt(g.title)}`);
  return out.join('\n');
}

const canon = {
  layered: (r) => canonModel(r.m),
  tree: (r) => canonModel(r.m),
  compass: (r) => canonModel(r.m),
  sides: (r) => canonModel(r.m),
  titles: (r) => canonModel(r.m),
  swimlane: (r) => canonModel(r.m),
  hops: (r) => r.m.map((d) => d ?? '-').join('\n'),
  elk: (r) => canonModel(r.m),
  tidy: (r) => canonModel(r.m),
};
const input = {
  layered: (r) => {
    const g = { ...r.g[0] };
    if (same(g.metrics, PX)) delete g.metrics;
    return g;
  },
  hops: (r) => ({ paths: r.g[0], style: r.g[1] }),
  tree: (r) => r.g[0],
  compass: (r) => r.g[0],
  // The model in is layered's layout of the graph: the replay lays it out again.
  sides: (r) => input.layered({ g: [r.g[0]] }),
  // `layoutTitles` around `layered`.
  titles: (r) => input.layered(r),
  // The graph and `config.swimlane` (the engine's tuning), as `swimlane(graph, ctx)` passes them.
  swimlane: (r) => ({ graph: r.g[0], tuning: r.g[1] ?? null }),
  // The plugin engines: the graph, and what they read from `ctx`.
  elk: (r) => ({ graph: input.layered(r), algorithm: r.c.algorithm, elk: r.c.elk }),
  tidy: (r) => ({ graph: input.layered(r), ...(r.c?.orientation !== undefined ? { orientation: r.c.orientation } : {}) }),
};

export function fnv(s) {
  let h = 0xcbf29ce484222325n;
  for (const b of Buffer.from(s, 'utf8')) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn;
  return h.toString(16).padStart(16, '0');
}

const lines = {};
const full = {};
const seen = new Set(); // identical calls (same engine, input and output) are kept once
for (const l of readFileSync(src, 'utf8').split('\n')) {
  if (!l) continue;
  const r = JSON.parse(l);
  if (!canon[r.e]) continue;
  // The layered calls inside a sides or titles case replay as part of it.
  if (r.e === 'layered' && /^random-(sides|titles):/.test(r.case)) continue;
  const c = r.err !== undefined ? `ERR ${r.err}` : canon[r.e](r);
  const inp = JSON.stringify(input[r.e](r));
  const key = `${r.e}\t${inp}\t${fnv(c)}`;
  if (seen.has(key)) continue;
  seen.add(key);
  (lines[r.e] ??= []).push(`${r.case}\t${inp}\t${fnv(c)}`);
  (full[r.e] ??= []).push(`${r.case}\t${c.replaceAll('\n', '|')}`);
}
mkdirSync(outDir, { recursive: true });
for (const [e, ls] of Object.entries(lines)) writeFileSync(`${outDir}/${e}.txt`, ls.join('\n') + '\n');
if (flag === '--full') {
  mkdirSync(fullDir, { recursive: true });
  for (const [e, ls] of Object.entries(full)) writeFileSync(`${fullDir}/${e}.txt`, ls.join('\n') + '\n');
}
