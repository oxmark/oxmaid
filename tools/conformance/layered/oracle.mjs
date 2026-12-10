// Oracle for oxmaid's port of Mermaid 12.4.1's `layout: layered` engine
// (src/layered). See README.md next to this file.
//
//   node oracle.mjs BUNDLE corpus CALLS.json OUT.json
//     CALLS.json: [{graph, model}] recorded from Mermaid renders; writes
//     [{graph, hash}] with the hash of each recorded model.
//   node oracle.mjs BUNDLE random N SEED OUT.txt [FULL.json]
//     Lays out N random graphs (the generator below, mirrored in
//     src/layered/tests.rs) and writes `seed SEED`, then one hash per line; FULL.json, when
//     given, gets every graph and model in full, for debugging.
//   node oracle.mjs BUNDLE one N SEED INDEX
//     Prints random graph INDEX and its model.
import fs from 'fs';

const [bundle, mode, ...args] = process.argv.slice(2);
const { layered } = await import(new URL(bundle, `file://${process.cwd()}/`).href);

const DIRS = ['TB', 'BT', 'LR', 'RL'];
const SIDES = ['top', 'right', 'bottom', 'left'];

// The model as a flat list of numbers, or the error message.
function stream(model) {
  const s = [model.width, model.height, DIRS.indexOf(model.direction), model.nodes.size];
  for (const [, n] of model.nodes) s.push(n.x, n.y, n.width, n.height);
  s.push(model.edges.size);
  for (const [, e] of model.edges) {
    s.push(e.points.length);
    for (const p of e.points) s.push(p.x, p.y, p.axis === 'h' ? 1 : 0);
    if (e.label) s.push(1, e.label.x, e.label.y);
    else s.push(0);
    s.push(SIDES.indexOf(e.ports.source), SIDES.indexOf(e.ports.target));
  }
  s.push(model.groups.size);
  for (const [, g] of model.groups) s.push(g.x, g.y, g.width, g.height, g.title.x, g.title.y);
  return s;
}

// FNV-1a 64 over the little-endian bytes of each number (NaN made canonical),
// or over 'E' and the UTF-8 error message.
function hash(result) {
  let bytes;
  if (typeof result === 'string') bytes = Buffer.from('E' + result, 'utf8');
  else {
    const f = new Float64Array(result.map((v) => (Number.isNaN(v) ? NaN : v)));
    bytes = new Uint8Array(f.buffer);
  }
  let lo = 0x84222325;
  let hi = 0xcbf29ce4;
  for (const b of bytes) {
    lo = (lo ^ b) >>> 0;
    // multiply (hi:lo) by 0x100000001b3
    const l = lo * 0x1b3;
    const h = hi * 0x1b3 + lo * 0x100 + Math.floor(l / 0x100000000);
    lo = l >>> 0;
    hi = h >>> 0;
  }
  return hi.toString(16).padStart(8, '0') + lo.toString(16).padStart(8, '0');
}

function run(graph) {
  try {
    return stream(layered(graph));
  } catch (e) {
    return String(e.message);
  }
}

function plain(model) {
  return { ...model, nodes: [...model.nodes], edges: [...model.edges], groups: [...model.groups] };
}

// Park-Miller, as tools/conformance/dagre-random.mjs.
let seed = 1;
const rnd = () => {
  seed = (seed * 48271) % 2147483647;
  return seed / 2147483647;
};
const ri = (n) => Math.floor(rnd() * n);
const pick = (a) => a[ri(a.length)];

// Keep in step with `random_graph` in src/layered/tests.rs: same draws, same order.
function randomGraph(t) {
  const g = { direction: pick(DIRS), nodes: [], edges: [], groups: [] };
  const node = pick([50, 30, 20.5, 0]);
  const rank = pick([50, 40, 75, 10]);
  const edge = pick([20, 10, 0]);
  g.spacing = { node, rank, edge };
  if (rnd() < 0.7) g.diagramPadding = pick([0, 8, 12.5]);
  if (rnd() < 0.8) g.routing = pick(['curved', 'stepped', 'straight']);
  if (rnd() < 0.6) g.headRoom = pick([0, 7, 10.5]);
  if (rnd() < 0.2) g.availableWidth = pick([0, 200, 500, 639, 800, 1200, -5]);
  const big = t % 10 === 9;
  // Every hundredth graph is large, with long edges: past the engine's size limits.
  const huge = t % 100 === 99;
  const nn = ri(t < 200 ? 7 : huge ? 151 : big ? 61 : 31);
  const ng = t < 100 ? 0 : ri(big ? 12 : 7);
  for (let j = 0; j < ng; j++) {
    const grp = { id: 'g' + j };
    if (j > 0 && rnd() < 0.5) grp.parent = 'g' + ri(j);
    if (rnd() < 0.03) grp.parent = 'g' + ri(ng);
    if (rnd() < 0.4) grp.direction = pick(DIRS);
    const top = pick([8, 12, 0]);
    const right = pick([8, 20]);
    const bottom = pick([8, 20, 0]);
    const left = pick([8, 20, 3]);
    grp.padding = { top, right, bottom, left };
    if (rnd() < 0.6) {
      const width = pick([0, 30, 80.5, 200]);
      const height = pick([0, 21, 24]);
      grp.title = { width, height };
    }
    g.groups.push(grp);
  }
  for (let i = 0; i < nn; i++) {
    const width = pick([0, 10, 40, 80.5, 120.25, 200]);
    const height = pick([0, 10, 21, 45, 60.75]);
    const n = { id: 'n' + i, width, height };
    if (ng > 0 && rnd() < 0.6) n.parent = 'g' + ri(ng);
    else if (rnd() < 0.03) n.parent = pick(['nope', 'n0']);
    if (rnd() < 0.15) n.span = pick([0, 10, 30.5]);
    g.nodes.push(n);
  }
  const end = () => (ng > 0 && rnd() < 0.15 ? 'g' + ri(ng) : 'n' + ri(nn));
  const ne = nn === 0 ? 0 : ri(nn * 2 + 1);
  for (let i = 0; i < ne; i++) {
    const source = end();
    const target = rnd() < 0.08 ? source : end();
    const minLen = huge ? pick([1, 1, 2, 30, 1000, 5000]) : pick([1, 1, 1, 2, 3, 0.4, 2.5]);
    const e = { id: 'e' + i, source, target, minLen };
    if (rnd() < 0.4) {
      const width = pick([0, 20, 35.5, 90]);
      const height = pick([0, 21, 24]);
      e.label = { width, height };
    }
    g.edges.push(e);
  }
  if (rnd() < 0.01 && nn > 0) g.nodes[0].width = -1;
  return g;
}

if (mode === 'corpus') {
  const [calls, out] = args;
  const res = JSON.parse(fs.readFileSync(calls, 'utf8')).map((c) => {
    const model = c.model;
    const m = {
      ...model,
      nodes: new Map(model.nodes),
      edges: new Map(model.edges),
      groups: new Map(model.groups),
    };
    const h = hash(stream(m));
    if (h !== hash(run(c.graph))) throw new Error('bundle disagrees with the recorded model');
    return { graph: c.graph, hash: h };
  });
  fs.writeFileSync(out, '[\n' + res.map((r) => JSON.stringify(r)).join(',\n') + '\n]\n');
} else if (mode === 'random') {
  const [n, s, out, full] = args;
  seed = +s;
  const hashes = [];
  const all = [];
  for (let t = 0; t < +n; t++) {
    const graph = randomGraph(t);
    let model;
    try {
      model = plain(layered(graph));
    } catch (e) {
      model = { error: String(e.message) };
    }
    hashes.push(hash(run(graph)));
    if (full) all.push({ graph, model });
  }
  fs.writeFileSync(out, `seed ${s}\n` + hashes.join('\n') + '\n');
  if (full) fs.writeFileSync(full, JSON.stringify(all));
} else if (mode === 'one') {
  const [n, s, index] = args;
  seed = +s;
  for (let t = 0; t < +n; t++) {
    const graph = randomGraph(t);
    if (t === +index) {
      console.log(JSON.stringify(graph));
      try {
        console.log(JSON.stringify(plain(layered(graph))));
      } catch (e) {
        console.log(String(e.message));
      }
      break;
    }
  }
}
