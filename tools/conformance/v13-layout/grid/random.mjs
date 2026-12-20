// Records `grid` engine calls on seeded random graphs: nested groups with titles and title
// positions, inline and mapped placements (some invalid, some shared cells and alignments),
// labelled, parallel and self-loop edges, edges to groups, end labels, settings of every kind,
// diagrams past the 64 edges that switch the router to its turn zones, and small routing limits
// that spend the budget. usage (from record.sh's work dir): REC_OUT=calls.jsonl node random-grid.mjs
import './node_modules/@mermaid-js/layout-grid/dist/rec.mjs';
import { layoutGrid } from './node_modules/@mermaid-js/layout-grid/dist/grid.js';

function random(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const TITLES = ['top-left', 'top-center', 'top-right', 'bottom-left', 'bottom-center', 'bottom-right'];
const H = ['left', 'center', 'right', 'middle'];
const V = ['top', 'center', 'bottom', 'up'];
const CURVES = ['basis', 'linear', 'rounded', 'step', 'stepBefore', 'stepAfter', 'natural', 'wiggly', 7];

const rec = (grid, limits) => (graph) =>
  globalThis.__rec('grid', (g, c) => {
    const warns = [];
    const model = layoutGrid(g, { config: { grid: c.grid }, warn: (w) => warns.push(w) }, c.limits);
    return { model, warns };
  }, 1, (c) => c)(graph, { grid, limits });

function graphOf(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const pick = (xs) => xs[Math.floor(r() * xs.length)];
  const len = (a, b) => Math.round((a + r() * (b - a)) * 100) / 100;
  const big = r() < 0.12;
  const groups = [];
  for (let i = 0, n = int(0, big ? 10 : 4); i < n; i++) {
    const g = { id: `g${i}`, padding: { top: int(0, 24), right: int(0, 30), bottom: int(0, 24), left: int(0, 20) } };
    if (i > 0 && r() < 0.5) g.parent = `g${int(0, i - 1)}`;
    if (r() < 0.7) g.title = { width: len(0, 160), height: pick([0, 16.1, 19, 24]) };
    if (r() < 0.25) g.titlePosition = pick(TITLES);
    if (r() < 0.15) g.order = int(0, 6);
    groups.push(g);
  }
  const place = (into) => {
    if (r() < 0.55) return;
    const p = {};
    if (r() < 0.7) p.row = r() < 0.004 ? pick(['2', 1.5, null]) : int(-1, 4);
    if (r() < 0.7) p.column = int(-1, 5);
    if (r() < 0.2) p.horizontalAlign = pick(H);
    if (r() < 0.15) p.verticalAlign = pick(V);
    into.placement = p;
  };
  const nodes = [];
  const count = big ? int(20, 70) : int(1, 12);
  for (let i = 0; i < count; i++) {
    const n = { id: `n${i}`, width: len(0, 180), height: len(0, 90) };
    if (groups.length && r() < 0.5) n.parent = `g${int(0, groups.length - 1)}`;
    if (r() < 0.1) n.order = int(0, 8);
    place(n);
    nodes.push(n);
  }
  for (const g of groups) place(g);
  const ends = [...nodes.map((n) => n.id), ...groups.map((g) => g.id)];
  const edges = [];
  const ecount = big ? int(30, 110) : int(0, 16);
  for (let i = 0; i < ecount && nodes.length; i++) {
    const toGroup = groups.length && r() < 0.12;
    const s = toGroup && r() < 0.5 ? pick(ends) : pick(nodes).id;
    const t = r() < 0.12 ? s : toGroup ? pick(ends) : pick(nodes).id;
    const e = { id: `e${i}`, source: s, target: t, minLen: 1 };
    if (r() < 0.35) e.label = { width: len(0, 90), height: pick([0, 19, 24, 38]) };
    if (r() < 0.12) e.startLabel = { width: len(4, 30), height: 19 };
    if (r() < 0.12) e.endLabel = { width: len(4, 30), height: 19 };
    edges.push(e);
    if (r() < 0.12) edges.push({ ...e, id: `e${i}b` });
    if (r() < 0.08) edges.push({ ...e, id: `e${i}r`, source: t, target: s });
  }
  const graph = {
    direction: pick(['TB', 'LR']),
    nodes,
    edges,
    groups,
    spacing: { node: 50, rank: 50, edge: 20 },
  };
  if (r() < 0.6) graph.diagramPadding = pick([0, 8, 20]);
  if (r() < 0.4) graph.headRoom = pick([0, 7, 20]);
  const grid = {};
  if (r() < 0.25) grid.columns = pick([0, 1, 2, 3, 2.7, -1, '2']);
  if (r() < 0.25) grid.rowGap = pick([0, 10, 30, 50, 80, -5]);
  if (r() < 0.25) grid.columnGap = pick([0, 10, 30, 50, 80]);
  if (r() < 0.2) grid.cellGap = pick([0, 5, 20, 40]);
  if (r() < 0.2) grid.containerPadding = pick([0, 5, 20, 40]);
  if (r() < 0.2) grid.titleGap = pick([0, 8, 20]);
  if (r() < 0.2) grid.horizontalAlign = pick(H);
  if (r() < 0.2) grid.verticalAlign = pick(V);
  if (r() < 0.3) grid.curve = pick(CURVES);
  if (r() < 0.2) grid.edgeCornerRadius = pick([0, 3, 10, -1]);
  if (r() < 0.35) {
    const m = {};
    for (let k = 0, n = int(1, 5); k < n; k++) {
      const key = r() < 0.15 ? `ghost${k}` : r() < 0.1 ? `__x${k}` : pick(ends.length ? ends : ['none']);
      const one = () => ({ row: int(1, 4), column: int(1, 4), ...(r() < 0.2 ? { horizontalAlign: pick(H) } : {}) });
      m[key] = r() < 0.15 ? [one(), one()] : one();
    }
    grid.placements = m;
  }
  return { graph, grid };
}

const N = Number(process.env.RANDOM_CASES ?? 400);
const FIRST = Number(process.env.RANDOM_FIRST ?? 1);
for (let seed = FIRST; seed < FIRST + N; seed++) {
  const { graph, grid } = graphOf(seed);
  globalThis.__recCase = `random-grid:${seed}`;
  try { rec(grid)(graph); } catch {}
}
// Small routing budgets: searches cut short, direct routes and the budget warning.
const SMALL = [
  { vertices: 300000, search: 40, enough: 10, total: 200 },
  { vertices: 30, search: 100000, enough: 2000, total: 2000000 },
  { vertices: 300000, search: 100000, enough: 3, total: 50 },
];
for (let seed = FIRST; seed < FIRST + 60; seed++) {
  const { graph, grid } = graphOf(seed * 7919);
  globalThis.__recCase = `random-grid-budget:${seed}`;
  try { rec(grid, SMALL[seed % SMALL.length])(graph); } catch {}
}
