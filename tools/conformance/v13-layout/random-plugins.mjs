// Records the plugin engines' calls (layout-elk's `elkEngine`, layout-tidy-tree's
// `tidyTreeEngine`) on seeded random graphs, with random `elk` and `tidyTree` config sections,
// so that the replay covers what the fixture corpus does not reach. The graph generators are
// random.mjs's.
// usage (from record-plugins.sh's work dir): REC_OUT=random.jsonl node random-plugins.mjs
import { elkEngine } from './node_modules/@mermaid-js/layout-elk/dist/adapter.js';
import { tidyTreeEngine } from './node_modules/@mermaid-js/layout-tidy-tree/dist/engine.js';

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

const ELK_DEFAULTS = {
  mergeEdges: false, preset: 'default', straightenEdges: true, lineHops: true, layeringLayerBound: 4,
  forceNodeModelOrder: false, considerModelOrder: 'NODES_AND_EDGES', keepEntryNodeOnTop: false,
  orientFeedbackEdges: true,
};
function elkConfig(r) {
  const pick = (xs) => xs[Math.floor(r() * xs.length)];
  const elk = { ...ELK_DEFAULTS };
  if (r() < 0.2) elk.preset = pick(['legacy', 'modelOrder', 'depthFirst', 'nope']);
  if (r() < 0.15) elk.straightenEdges = false;
  if (r() < 0.15) elk.keepEntryNodeOnTop = true;
  if (r() < 0.1) elk.orientFeedbackEdges = false;
  if (r() < 0.1) elk.mergeEdges = true;
  if (r() < 0.1) elk.nodePlacementStrategy = pick(['SIMPLE', 'NETWORK_SIMPLEX', 'LINEAR_SEGMENTS', 'BRANDES_KOEPF']);
  if (r() < 0.1) elk.nodePlacementAlignment = pick(['NONE', 'LEFTUP', 'RIGHTDOWN', 'BALANCED']);
  if (r() < 0.1) elk.cycleBreakingStrategy = pick(['GREEDY', 'DEPTH_FIRST', 'GREEDY_MODEL_ORDER']);
  if (r() < 0.05) elk.layeringStrategy = pick(['LONGEST_PATH', 'COFFMAN_GRAHAM']);
  if (r() < 0.05) elk.forceNodeModelOrder = true;
  if (r() < 0.05) elk.considerModelOrder = pick(['NONE', 'NODES_AND_EDGES', 'PREFER_EDGES']);
  return elk;
}
const tryElk = (algorithm, g, elk) => {
  try {
    elkEngine(algorithm)(g, { config: { elk } });
  } catch {}
};
const EK = Number(process.env.RANDOM_ELK ?? 300);
const FIRST = Number(process.env.RANDOM_FIRST ?? 1);
for (let seed = FIRST; seed < FIRST + EK; seed++) {
  const r = random(seed * 7727);
  const g = r() < 0.75 ? general(seed * 7919) : architecture(seed * 6007);
  const algorithm = r() < 0.85 ? 'layered' : r() < 0.5 ? 'box' : 'rectpacking';
  globalThis.__recCase = `random-elk:${seed}`;
  tryElk(algorithm, g, elkConfig(r));
}

// Trees, forests and non-trees for tidy-tree, with groups, labels and orientations.
const TT = Number(process.env.RANDOM_TIDY ?? 300);
for (let seed = FIRST; seed < FIRST + TT; seed++) {
  const g = general(seed * 3571);
  const r = random(seed * 131);
  if (r() < 0.7) {
    g.edges = g.nodes.slice(1).map((v, i) => {
      const e = { id: `t${i}`, source: g.nodes[Math.floor(r() * (i + 1))].id, target: v.id, minLen: 1 };
      if (r() < 0.3) e.label = { width: Math.round(r() * 800) / 10, height: 16.1 };
      if (r() < 0.05) e.startLabel = { width: Math.round(r() * 300) / 10, height: 16.1 };
      if (r() < 0.05) e.endLabel = { width: Math.round(r() * 300) / 10, height: 16.1 };
      if (r() < 0.05) e.border = { source: r() < 0.5, target: r() < 0.5 };
      return e;
    }).concat(r() < 0.3 ? g.edges.slice(0, 3) : []);
  }
  if (r() < 0.3) g.twoSided = true;
  const orientation = r() < 0.6 ? undefined : ['auto', 'two-sided', 'TB', 'BT', 'LR', 'RL', 'bogus'][Math.floor(r() * 7)];
  globalThis.__recCase = `random-tidy:${seed}`;
  try {
    tidyTreeEngine(g, { config: orientation === undefined ? {} : { tidyTree: { orientation } }, warn: () => {} });
  } catch {}
}
