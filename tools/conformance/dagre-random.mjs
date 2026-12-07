import { layout } from './node_modules/dagre-d3-es/src/dagre/index.js';
import { Graph } from './node_modules/dagre-d3-es/src/graphlib/index.js';
import fs from 'fs';
import { uniqueId } from './node_modules/lodash-es/lodash.js';
let seed = +process.argv[4] || 12345;
const rnd = () => { seed = (seed * 48271) % 2147483647; return seed / 2147483647; };
const ri = (n) => Math.floor(rnd() * n);
const pick = (a) => a[ri(a.length)];
const out = [];
const N = +process.argv[2] || 600;
for (let t = 0; t < N; t++) {
  const g = new Graph({ multigraph: true, compound: true });
  const gl = { rankdir: pick(['TB', 'BT', 'LR', 'RL']), nodesep: pick([50, 30, 20.5]), ranksep: pick([50, 40, 75]), marginx: 8, marginy: 8 };
  if (rnd() < 0.3) gl.edgesep = pick([10, 20, 5]);
  if (rnd() < 0.15) gl.ranker = pick(['network-simplex', 'tight-tree', 'longest-path']);
  if (rnd() < 0.1) gl.acyclicer = 'greedy';
  if (rnd() < 0.1) gl.align = pick(['UL', 'UR', 'DL', 'DR']);
  g.setGraph(gl);
  const nn = 1 + ri(t < 100 ? 6 : 40);
  const ids = [];
  for (let i = 0; i < nn; i++) {
    const id = pick(['n', 'A', '', '_', 'x-']) + (rnd() < 0.5 ? i : ri(40));
    if (!ids.includes(id)) ids.push(id);
  }
  const clusters = [];
  const nc = t < 50 ? 0 : ri(8);
  for (let i = 0; i < nc; i++) clusters.push(pick(['sg', 'C', '']) + (100 + i));
  for (const c of clusters) g.setNode(c, {});
  for (const id of ids) g.setNode(id, { width: pick([0, 10, 40, 80.5, 120.25]), height: pick([0, 10, 21, 45, 60.75]) });
  // cluster parents (tree)
  for (let i = 0; i < clusters.length; i++) if (i > 0 && rnd() < 0.5) g.setParent(clusters[i], clusters[ri(i)]);
  for (const id of ids) if (clusters.length && rnd() < 0.5) g.setParent(id, pick(clusters));
  const leaves = ids;
  const ne = ri(nn * 2 + 1);
  for (let i = 0; i < ne; i++) {
    const v = pick(leaves), w = rnd() < 0.08 ? v : pick(leaves);
    const lab = {};
    if (rnd() < 0.5) { lab.width = pick([0, 20, 35.5]); lab.height = pick([0, 21]); }
    if (rnd() < 0.5) lab.labelpos = pick(['l', 'r', 'c']);
    if (rnd() < 0.2) lab.minlen = pick([1, 2, 3]);
    if (rnd() < 0.2) lab.weight = pick([1, 2, 5]);
    if (rnd() < 0.2) lab.labeloffset = pick([5, 10]);
    g.setEdge(v, w, lab, rnd() < 0.7 ? 'e' + i : undefined);
  }
  // remove empty clusters' sizes: clusters with no children keep {} label (0x0 node)
  const canon = (o) => { const r = {}; for (const k in (o || {})) r[k.toLowerCase()] = o[k]; return r; };
  const input = { graph: {}, nodes: [], edges: [], counter: +uniqueId('') };
  const gc = canon(g.graph());
  ['nodesep','edgesep','ranksep','marginx','marginy','acyclicer','ranker','rankdir','align'].forEach(k => { if (k in gc) input.graph[k] = gc[k]; });
  g.nodes().forEach(v => { const n = canon(g.node(v)); const o = { v, parent: g.parent(v) ?? null }; ['width','height'].forEach(k => { if (k in n) o[k] = n[k]; }); input.nodes.push(o); });
  g.edges().forEach(e => { const l = canon(g.edge(e)); const o = { v: e.v, w: e.w, name: e.name ?? null }; ['minlen','weight','width','height','labeloffset','labelpos'].forEach(k => { if (k in l) o[k] = l[k]; }); input.edges.push(o); });
  let output;
  try {
    layout(g);
    output = { graph: { width: g.graph().width, height: g.graph().height }, nodes: [], edges: [] };
    g.nodes().forEach(v => { const n = g.node(v); output.nodes.push({ v, x: n.x, y: n.y, width: n.width, height: n.height }); });
    g.edges().forEach(e => { const l = g.edge(e); output.edges.push({ v: e.v, w: e.w, name: e.name ?? null, points: l.points, x: l.x, y: l.y }); });
  } catch (err) { output = { error: String(err) }; }
  out.push({ input, output });
}
fs.writeFileSync(process.argv[3] || 'random.json', JSON.stringify(out));
console.log(out.length, out.filter(o => o.output.error).length, 'errors');
