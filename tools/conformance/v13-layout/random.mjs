// Records engine calls on seeded random graphs (compound groups, ports, sides,
// labels, end labels and markers, self loops, cycles, edges to groups), so
// that the replay covers what the fixture corpus does not reach.
// usage (from record.sh's work dir): REC_OUT=random.jsonl node random.mjs
import { layered } from './node_modules/@mermaid-js/core/dist/layout/layered/index.js';
import { tree } from './node_modules/@mermaid-js/core/dist/layout/tree/index.js';
import { compass } from './node_modules/@mermaid-js/core/dist/layout/compass/index.js';
import { honourSides } from './node_modules/@mermaid-js/core/dist/layout/layered/sides.js';
import { layoutTitles } from './node_modules/@mermaid-js/core/dist/layout/title-ladder.js';
import { hopPaths } from './node_modules/@mermaid-js/core/dist/layout/hops/hops.js';
import { swimlane } from './node_modules/@mermaid-js/core/dist/layout/swimlane/index.js';

// mulberry32, as the TypeScript fuzz specs use.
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

const DIRS = ['TB', 'BT', 'LR', 'RL'];
const SIDES = ['top', 'right', 'bottom', 'left'];
const ROUTINGS = ['curved', 'stepped', 'straight'];
const SHAPES = ['rounded', 'circle', 'diamond', 'hexagon', 'rect'];
const TITLES = ['top-left', 'top-center', 'top-right', 'bottom-left', 'bottom-center', 'bottom-right'];

const tryCall = (fn, ...a) => {
  try {
    fn(...a);
  } catch {}
};

// A JSON-shaped tree with facing ports (ports-fuzz.spec.ts).
function portTree(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const nodes = [];
  const edges = [];
  const make = (depth) => {
    const id = `n${nodes.length}`;
    const rows = Array.from({ length: int(1, 7) }, () => (r() < 0.15 ? 48 : 30));
    nodes.push({ id, width: int(90, 260), height: 24 + rows.reduce((a, b) => a + b, 0) });
    let y = 24;
    for (const h of rows) {
      const offset = y + h / 2;
      y += h;
      if (depth >= 4 || nodes.length >= 30 || r() > 0.45) continue;
      const fan = r() < 0.3 ? int(2, 4) : 1;
      for (let i = 0; i < fan && nodes.length < 30; i++) {
        const target = make(depth + 1);
        edges.push({ id: `${id}-${target}`, source: id, target, minLen: 1, ports: { source: { offset, side: 'facing' } } });
      }
    }
    return id;
  };
  make(0);
  return { nodes, edges };
}

// A general graph.
function general(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const pick = (xs) => xs[Math.floor(r() * xs.length)];
  const len = (a, b) => Math.round((a + r() * (b - a)) * 10) / 10;
  const big = r() < 0.1;
  const groups = [];
  for (let i = 0, n = int(0, big ? 8 : 4); i < n; i++) {
    const g = { id: `g${i}`, padding: { top: int(8, 24), right: int(8, 20), bottom: int(8, 20), left: int(8, 20) } };
    if (i > 0 && r() < 0.45) g.parent = `g${int(0, i - 1)}`;
    if (r() < 0.35) g.direction = pick(DIRS);
    if (r() < 0.7) g.title = { width: len(10, 140), height: pick([16.1, 19, 24]) };
    if (g.title && r() < 0.2) g.titlePosition = pick(TITLES);
    if (r() < 0.1) g.order = int(0, 5);
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0, n = int(1, big ? 60 : 18); i < n; i++) {
    const v = { id: `n${i}`, width: len(20, 200), height: len(20, 90) };
    if (groups.length && r() < 0.55) v.parent = pick(groups).id;
    if (r() < 0.25) v.shape = pick(SHAPES);
    if (r() < 0.15) v.span = len(0, v.width);
    if (r() < 0.1) v.order = int(0, 9);
    if (r() < 0.05) v.anchorY = len(0, v.height);
    nodes.push(v);
  }
  const ends = [...nodes.map((v) => v.id), ...(r() < 0.3 ? groups.map((g) => g.id) : [])];
  const edges = [];
  for (let i = 0, m = int(0, Math.round(nodes.length * (big ? 1.6 : 2))); i < m; i++) {
    const source = pick(ends);
    const target = r() < 0.08 ? source : pick(ends);
    const e = { id: `e${i}`, source, target, minLen: r() < 0.15 ? 2 : 1 };
    if (r() < 0.3) e.label = { width: len(10, 120), height: pick([16.1, 24, 40]) };
    if (r() < 0.08) e.startLabel = { width: len(5, 40), height: 16.1 };
    if (r() < 0.08) e.endLabel = { width: len(5, 40), height: 16.1 };
    if (r() < 0.3) e.endMarker = { length: pick([7, 10, 12]), width: pick([7, 10]) };
    if (r() < 0.1) e.startMarker = { length: pick([7, 10, 12]), width: pick([7, 10]) };
    if (r() < 0.15) e.heads = { source: r() < 0.4, target: r() < 0.8 };
    if (r() < 0.06) e.ports = { source: { offset: len(0, 30), side: r() < 0.6 ? 'facing' : pick(SIDES) } };
    if (r() < 0.06) e.sides = { source: pick(SIDES), target: pick(SIDES) };
    edges.push(e);
  }
  const graph = {
    direction: pick(DIRS),
    nodes,
    edges,
    groups,
    spacing: { node: int(20, 60), rank: int(30, 70), edge: int(10, 25) },
  };
  if (r() < 0.8) graph.diagramPadding = 8;
  const routing = r();
  if (routing < 0.75) graph.routing = pick(ROUTINGS);
  if (r() < 0.5) graph.headRoom = pick([0, 7]);
  if (r() < 0.1) graph.availableWidth = int(100, 900);
  if (r() < 0.1) graph.turnedSpacing = { node: int(10, 40), rank: int(20, 50), edge: int(5, 20) };
  if (r() < 0.05) graph.twoSided = true;
  return graph;
}

let k = 0;
for (let seed = 1; seed <= 20; seed++)
  for (const direction of DIRS)
    for (const routing of ['stepped', 'curved']) {
      const { nodes, edges } = portTree(seed);
      globalThis.__recCase = `random-ports:${k++}`;
      tryCall(layered, { direction, routing, nodes, edges, groups: [], spacing: { node: 30, rank: 60, edge: 20 }, diagramPadding: 8 });
    }
const N = Number(process.env.RANDOM_CASES ?? 250);
const FIRST = Number(process.env.RANDOM_FIRST ?? 1);
for (let seed = FIRST; seed < FIRST + N; seed++) {
  globalThis.__recCase = `random:${seed}`;
  tryCall(layered, general(seed * 7919));
}

// Line hops: orthogonal and slanted polylines on a small lattice (so that
// crossings cluster and hops merge), with corners, curves and closed paths.
function paths(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const at = () => int(0, 40) * pickStep() + (r() < 0.2 ? Math.round(r() * 100) / 100 : 0);
  const pickStep = () => (r() < 0.5 ? 5 : r() < 0.5 ? 3 : 11);
  const out = [];
  for (let i = 0, n = int(1, 12); i < n; i++) {
    if (r() < 0.05) {
      out.push(r() < 0.5 ? 'M0,0 l10,10' : '');
      continue;
    }
    let x = at();
    let y = at();
    let d = `M${x},${y}`;
    for (let k = 0, m = int(1, 6); k < m; k++) {
      const kind = r();
      if (kind < 0.35) x = at();
      else if (kind < 0.7) y = at();
      else if (kind < 0.8) {
        x = at();
        y = at();
      } else if (kind < 0.87) {
        const nx = at();
        d += `Q${x},${y} ${nx},${y}`;
        x = nx;
        continue;
      } else if (kind < 0.93) {
        const ny = at();
        d += `A5,5 0 0,1 ${x + 5},${ny}`;
        x += 5;
        y = ny;
        continue;
      } else if (kind < 0.97) {
        const nx = at();
        const ny = at();
        d += `C${x},${ny} ${nx},${y} ${nx},${ny}`;
        x = nx;
        y = ny;
        continue;
      } else {
        d += 'Z';
        continue;
      }
      d += `L${x},${y}`;
    }
    out.push(d);
  }
  return out;
}
const H = Number(process.env.RANDOM_HOPS ?? 300);
for (let seed = FIRST; seed < FIRST + H; seed++) {
  globalThis.__recCase = `random-hops:${seed}`;
  tryCall(hopPaths, paths(seed * 104729), seed % 3 === 0 ? 'gap' : 'arc');
}

// Trees, forests and non-trees (cycles, extra edges, self loops, edges to
// groups) for the tree engine, with groups and labels.
const TR = Number(process.env.RANDOM_TREES ?? 200);
for (let seed = FIRST; seed < FIRST + TR; seed++) {
  const g = general(seed * 3571);
  const r = random(seed);
  if (r() < 0.6) {
    // Mostly a tree: each node after the first hangs off an earlier one.
    g.edges = g.nodes.slice(1).map((v, i) => {
      const e = { id: `t${i}`, source: g.nodes[Math.floor(r() * (i + 1))].id, target: v.id, minLen: 1 };
      if (r() < 0.3) e.label = { width: Math.round(r() * 800) / 10, height: 16.1 };
      return e;
    }).concat(r() < 0.3 ? g.edges.slice(0, 3) : []);
  }
  globalThis.__recCase = `random-tree:${seed}`;
  tryCall(tree, g);
}

// Architecture-like graphs for the compass engine: icons with labels below,
// nested groups, sides (some missing, some alike), borders, edges to groups,
// labels, end labels, markers and align hints.
function architecture(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const pick = (xs) => xs[Math.floor(r() * xs.length)];
  const groups = [];
  for (let i = 0, n = int(0, 5); i < n; i++) {
    const g = { id: `g${i}`, padding: { top: 20, right: 20, bottom: 20, left: 20 } };
    if (i > 0 && r() < 0.5) g.parent = `g${int(0, i - 1)}`;
    if (r() < 0.05) g.parent = `g${i}`;
    if (r() < 0.7) g.title = { width: Math.round(r() * 1500) / 10, height: 16.1 };
    if (g.title && r() < 0.2) g.titlePosition = pick(TITLES);
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0, n = int(1, 16); i < n; i++) {
    const v = r() < 0.8
      ? { id: `n${i}`, width: 80, height: pick([80, 102.05, 126.1]), anchorY: 40, shape: 'service' }
      : { id: `n${i}`, width: pick([10, 20, 80]), height: pick([10, 20, 80]) };
    if (groups.length && r() < 0.6) v.parent = pick(groups).id;
    nodes.push(v);
  }
  const ends = [...nodes.map((v) => v.id), ...(r() < 0.3 ? groups.map((g) => g.id) : [])];
  const edges = [];
  for (let i = 0, m = int(0, Math.round(nodes.length * 1.5)); i < m; i++) {
    const source = pick(ends);
    const target = r() < 0.05 ? source : pick(ends);
    const e = { id: `e${i}`, source, target, minLen: 1 };
    if (r() < 0.85) e.sides = { source: pick(SIDES), target: pick(SIDES) };
    if (r() < 0.25) e.label = { width: Math.round(r() * 1200) / 10, height: pick([16.1, 40]) };
    if (r() < 0.1) e.startLabel = { width: Math.round(r() * 300) / 10, height: 16.1 };
    if (r() < 0.1) e.endLabel = { width: Math.round(r() * 300) / 10, height: 16.1 };
    if (r() < 0.3) e.endMarker = { length: 10, width: 10 };
    if (r() < 0.1) e.startMarker = { length: 10, width: 10 };
    if (r() < 0.1) e.border = { source: r() < 0.5, target: r() < 0.5 };
    edges.push(e);
  }
  const graph = { direction: pick(DIRS), nodes, edges, groups, spacing: { node: 50, rank: 50, edge: 20 }, diagramPadding: 40 };
  if (r() < 0.3) {
    graph.align = [];
    for (let i = 0, n = int(1, 3); i < n; i++)
      graph.align.push({ axis: r() < 0.5 ? 'row' : 'column', members: Array.from({ length: int(2, 4) }, () => pick(nodes).id) });
  }
  return graph;
}
const CP = Number(process.env.RANDOM_COMPASS ?? 250);
for (let seed = FIRST; seed < FIRST + CP; seed++) {
  globalThis.__recCase = `random-compass:${seed}`;
  tryCall(compass, architecture(seed * 6007));
}

// `honourSides` after `layered`, on graphs whose edges name sides (as
// architecture with a flow engine and json pass them).
const SD = Number(process.env.RANDOM_SIDES ?? 250);
for (let seed = FIRST; seed < FIRST + SD; seed++) {
  const r = random(seed * 92821);
  const g = r() < 0.5 ? architecture(seed * 31) : general(seed * 37);
  for (const e of g.edges) {
    if (r() < 0.6) e.sides = { source: SIDES[Math.floor(r() * 4)], target: SIDES[Math.floor(r() * 4)] };
    else if (r() < 0.3) e.sides = r() < 0.5 ? { source: SIDES[Math.floor(r() * 4)] } : { target: SIDES[Math.floor(r() * 4)] };
    if (r() < 0.1) e.label = { width: Math.round(r() * 900) / 10, height: 16.1 };
  }
  if (r() < 0.5) g.headRoom = 7;
  globalThis.__recCase = `random-sides:${seed}`;
  try {
    honourSides(g, layered(g));
  } catch {}
}

// `layoutTitles` (where `ctx.layout` calls an engine) around `layered`, on
// graphs with `auto` group titles (`titleLadder`) and bottom titles.
const TL = Number(process.env.RANDOM_TITLES ?? 200);
const titled = (g) => layoutTitles(layered, g, {});
for (let seed = FIRST; seed < FIRST + TL; seed++) {
  const r = random(seed * 15485863);
  const g = general(seed * 41);
  for (const group of g.groups) {
    if (!group.title && r() < 0.5) group.title = { width: Math.round(r() * 1200) / 10, height: 16.1 };
    if (group.title && r() < 0.7) group.titleLadder = r() < 0.5 ? 'top-right' : 'bottom-center';
  }
  globalThis.__recCase = `random-titles:${seed}`;
  tryCall(globalThis.__rec('titles', titled), g);
}

// `swimlane`, on graphs shaped like a swimlane flowchart's: top-level groups are lanes (some
// empty), nested groups inside them, loose nodes, labelled, self and cross-lane edges, edges to
// groups, and each tuning of `config.swimlane`.
function lanes(seed) {
  const r = random(seed);
  const int = (a, b) => a + Math.floor(r() * (b - a + 1));
  const pick = (xs) => xs[Math.floor(r() * xs.length)];
  const len = (a, b) => Math.round((a + r() * (b - a)) * 10) / 10;
  const big = r() < 0.08;
  const groups = [];
  const laneCount = int(0, big ? 7 : 4);
  for (let i = 0; i < laneCount; i++) {
    const g = { id: `L${i}`, padding: { top: 8, right: 8, bottom: 8, left: 8 } };
    if (r() < 0.85) g.title = { width: len(10, 160), height: pick([16.1, 19, 24, 40]) };
    groups.push(g);
  }
  for (let i = 0, n = laneCount === 0 ? 0 : int(0, big ? 5 : 2); i < n; i++) {
    const g = { id: `s${i}`, parent: pick(groups).id, padding: { top: int(8, 16), right: 8, bottom: 8, left: 8 } };
    if (i > 0 && r() < 0.3) g.parent = `s${int(0, i - 1)}`;
    if (r() < 0.8) g.title = { width: len(10, 120), height: pick([16.1, 19, 24]) };
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0, n = int(1, big ? 45 : 14); i < n; i++) {
    const v = { id: `n${i}`, width: len(20, 180), height: len(20, 80) };
    if (groups.length && r() < 0.88) v.parent = pick(groups).id;
    if (r() < 0.3) v.shape = pick(['rounded', 'circle', 'diamond', 'hexagon', 'rect', 'stadium', 'question']);
    nodes.push(v);
  }
  const ends = [...nodes.map((v) => v.id), ...(r() < 0.15 ? groups.map((g) => g.id) : [])];
  const edges = [];
  for (let i = 0, m = int(0, Math.round(nodes.length * (big ? 1.5 : 1.8))); i < m; i++) {
    const source = pick(ends);
    const target = r() < 0.1 ? source : pick(ends);
    const e = { id: `e${i}`, source, target, minLen: 1 };
    if (r() < 0.3) e.label = { width: len(10, 110), height: pick([16.1, 24, 40]) };
    if (r() < 0.6) e.endMarker = { length: 10, width: 10 };
    edges.push(e);
  }
  const graph = {
    direction: pick(DIRS),
    nodes,
    edges,
    groups,
    spacing: { node: pick([50, int(20, 80)]), rank: pick([50, int(30, 90)]), edge: 20 },
    diagramPadding: 8,
  };
  const tuning = {};
  for (const k of ['ignoreCrossLaneEdges', 'optimizeRanksByCrossings', 'automaticLaneOrdering'])
    if (r() < 0.4) tuning[k] = r() < 0.5;
  return [graph, r() < 0.15 ? undefined : tuning];
}
const SW = Number(process.env.RANDOM_SWIMLANE ?? 250);
for (let seed = FIRST; seed < FIRST + SW; seed++) {
  globalThis.__recCase = `random-swimlane:${seed}`;
  const [graph, tuning] = lanes(seed * 104729);
  tryCall(swimlane, graph, tuning === undefined ? undefined : { config: { swimlane: tuning } });
}
