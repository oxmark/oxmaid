// Records what the shared node/edge kit computes in Mermaid 13.0.0, for the Rust replay in
// `src/v13/shared/shapes/tests.rs` (and the other kit tests): every shape's size, drawing (plain
// and hand-drawn), insets, spans and outlines, on random label boxes and every theme's pads.
//
// usage: node kit/record.mjs <section> [count] [seed] > out.jsonl
//   sections: pads, shapes, misc, labels, helpers
import { createTheme, loadTheme, THEME_NAMES } from '@mermaid-js/core/theme';
import { streamWriter } from '@mermaid-js/core/svg';
import { themePads } from '@mermaid-js/shared/shapes/kit';
import * as basic from '@mermaid-js/shared/shapes/basic';
import * as extended from '@mermaid-js/shared/shapes/extended';
import { draw as handDraw } from '../node_modules/@mermaid-js/plugin-hand-drawn/dist/drawer.js';

const [section = 'shapes', countArg = '20', seedArg = '1'] = process.argv.slice(2);
const COUNT = Number(countArg);

let state = Number(seedArg) >>> 0;
/** mulberry32 */
export function rand() {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const pick = (xs) => xs[Math.floor(rand() * xs.length)];
const round = (x, k = 100) => Math.round(x * k) / k;

/** JSON with JavaScript's non-finite numbers and -0 as strings. */
export const json = (v) =>
  JSON.stringify(v, (_k, x) =>
    typeof x === 'number'
      ? Number.isNaN(x)
        ? 'NaN'
        : x === Infinity
          ? 'Infinity'
          : x === -Infinity
            ? '-Infinity'
            : Object.is(x, -0)
              ? '-0'
              : x
      : x
  );

const themes = [];
for (const n of THEME_NAMES) themes.push(createTheme(await loadTheme(n), {}));

if (section === 'misc') {
  await import('./record-misc.mjs').then((m) => m.record({ themes, rand, pick, round, json, COUNT }));
  process.exit(0);
}

if (section === 'helpers') {
  await import('./record-helpers.mjs').then((m) => m.record({ rand, pick, round, json, COUNT }));
  process.exit(0);
}

if (section === 'labels') {
  await import('./record-labels.mjs').then((m) => m.record({ rand, pick, json, COUNT }));
  process.exit(0);
}

if (section === 'pads') {
  for (const t of themes)
    for (const pad of [8, 15, 5.5, 0])
      console.log(json({ k: 'pads', theme: t.name, pad, pads: themePads(t, pad) }));
  process.exit(0);
}

const SHAPES = Object.entries({ ...basic, ...extended }).filter(
  ([, s]) => s && typeof s === 'object' && typeof s.draw === 'function'
);

const PAINTS = [
  {
    class: 'node',
    fill: 'var(--_mb)',
    stroke: 'var(--_nb)',
    'stroke-width': 'var(--_sw)',
  },
  {
    fill: '#f9f',
    stroke: 'url(#d-gradient)',
    'stroke-width': 1.5,
    filter: 'var(--_ds)',
    'stroke-dasharray': '5 3',
  },
  { fill: 'none', stroke: '#333' },
  { 'fill-opacity': 0.5, fill: 'red', 'stroke-opacity': 0.3, stroke: 'blue', opacity: 0.8 },
];
const LINES = [
  { stroke: 'var(--_nb)', 'stroke-width': 'var(--_sw)' },
  { stroke: '#333', 'stroke-width': 2 },
];

function drawn(shape, W, H, a, line, p, outline) {
  const w = streamWriter(outline ? { outline } : {});
  w.open('g');
  shape.draw(w, W, H, a, line, p);
  w.close();
  return w.finish();
}

const padsList = [];
for (const t of themes) for (const pad of [8, 15]) padsList.push(themePads(t, pad));

for (const [name, shape] of SHAPES) {
  for (let i = 0; i < COUNT; i++) {
    const tw = i === 0 ? 0 : round(rand() * 300);
    const th = i === 0 ? 0 : round(pick([17, 19.2, 24, 38.4, 57.6]) * (1 + Math.floor(rand() * 3)) * (rand() < 0.2 ? rand() : 1));
    const p0 = pick(padsList);
    const pads = rand() < 0.15 ? { ...p0, diamondR: round(rand() * 12) } : p0;
    const size = shape.size(tw, th, pads);
    // Sometimes a layout gives the shape a box of its own (a grown box, D785).
    const grow = rand() < 0.25;
    const W = grow ? round(size.w + rand() * 40) : size.w;
    const H = grow ? round(size.h + rand() * 40) : size.h;
    const p = size.frame ? { ...pads, frame: size.frame } : pads;
    const a = pick(PAINTS);
    const line = pick(LINES);
    const svg = drawn(shape, W, H, a, line, p);
    const seed = pick([0, 1, 42, 7, 123456]);
    const hd = drawn(shape, W, H, a, line, p, (role, tag, attrs, sink) =>
      handDraw(role, tag, attrs, sink, { handDrawn: true, handDrawnSeed: seed })
    );
    const insets = [];
    if (shape.inset)
      for (let side = 0; side < 4; side++)
        for (let j = 0; j < 3; j++) {
          const half = (side & 1 ? H : W) / 2;
          const t = j === 0 ? 0 : round((rand() * 2.4 - 1.2) * half);
          insets.push([side, t, shape.inset(W, H, side, t, p)]);
        }
    const spans = shape.span ? [shape.span(W, H, false), shape.span(W, H, true)] : null;
    const points = shape.points ? shape.points(W, H, p) : null;
    const outline = shape.outline ? shape.outline(W, H, p) : null;
    console.log(
      json({ k: 'shape', name, tw, th, pads: p, size, W, H, a, line, svg, seed, hd, insets, spans, points, outline })
    );
  }
}
