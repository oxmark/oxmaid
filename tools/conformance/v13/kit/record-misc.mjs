// The kit's other pure functions, recorded for `src/v13/shared/svg/tests.rs`: routes, markers,
// style declarations, text styles, font sizes, icon names, node paint and gradients.
import { streamWriter, checkStyle } from '@mermaid-js/core/svg';
import { createTheme, loadTheme, THEME_NAMES } from '@mermaid-js/core/theme';
import { fontSizePx } from '@mermaid-js/core/text';
import { drawRoute, curveRouting, curveKind } from '@mermaid-js/shared/svg/route';
import { arrowheads, marker, markerTrim, markerReach } from '@mermaid-js/shared/svg/arrowheads';
import { textStyle, addsEmphasis } from '@mermaid-js/shared/svg/graph';
import { nodePaint } from '@mermaid-js/shared/svg/node-paint';
import { normalizeIconName } from '@mermaid-js/shared/svg/icons';
import { scaledUnknownIcon, unknownIcon } from '@mermaid-js/shared/svg/unknown-icon';
import { writeFragment } from '@mermaid-js/core/svg';

const KINDS = ['curved', 'linear', 'step', 'stepBefore', 'stepAfter', 'rounded'];

function randomRoute(rand, round) {
  const n = 2 + Math.floor(rand() * 5);
  const ortho = rand() < 0.6;
  let x = round(rand() * 400);
  let y = round(rand() * 400);
  const pts = [{ x, y, axis: rand() < 0.5 ? 'h' : 'v' }];
  let h = rand() < 0.5;
  for (let i = 1; i < n; i++) {
    const step = () => {
      const r = rand();
      return r < 0.1 ? round(rand() * 0.02) : r < 0.2 ? 0 : round((rand() * 2 - 1) * 150);
    };
    if (ortho) {
      if (h) x = round(x + step());
      else y = round(y + step());
      h = !h;
      if (rand() < 0.3) {
        // A jog that is not in line, as engines sometimes leave.
        x = round(x + step());
        y = round(y + step());
      }
    } else {
      x = round(x + step());
      y = round(y + step());
    }
    const p = { x, y };
    const a = rand();
    if (a < 0.45) p.axis = 'h';
    else if (a < 0.9) p.axis = 'v';
    pts.push(p);
  }
  return pts;
}

export async function record({ themes, rand, pick, round, json, COUNT }) {
  // Routes.
  for (let i = 0; i < COUNT * 40; i++) {
    const route = randomRoute(rand, round);
    const kind = pick(KINDS);
    const st = rand() < 0.3 ? 0 : round(rand() * 14);
    const et = rand() < 0.3 ? 0 : round(rand() * 14);
    const radius = rand() < 0.5 ? undefined : round(rand() * 20);
    const w = streamWriter();
    const r = drawRoute(w, route.map((p) => ({ ...p })), kind, st, et, radius);
    console.log(json({ k: 'route', route, kind, st, et, radius, out: r, routing: curveRouting(kind) }));
  }
  for (const c of [undefined, 'basis', 'linear', 'rounded', 'step', 'stepAfter', 'bogus', 'monotoneY'])
    console.log(json({ k: 'curve', c, kind: curveKind(c) }));
  // Markers.
  for (const t of themes) {
    const g = arrowheads(t);
    console.log(json({ k: 'arrowheads', theme: t.name, g }));
    for (const type of ['arrow_point', 'arrow_circle', 'arrow_cross', 'none'])
      console.log(json({ k: 'trim', theme: t.name, type, trim: markerTrim(type, g), reach: markerReach(type, g) }));
    for (let i = 0; i < COUNT * 3; i++) {
      const a = rand() * 2 * Math.PI;
      const end = { x: round(rand() * 300), y: round(rand() * 300), dx: Math.cos(a), dy: Math.sin(a) };
      const type = pick(['arrow_point', 'arrow_circle', 'arrow_cross']);
      const paint =
        rand() < 0.5
          ? { fill: 'var(--_ar)' }
          : { fill: '#f00', opacity: 0.5, 'fill-opacity': 0.25 };
      const fade = rand() < 0.5;
      const w = streamWriter();
      w.open('g');
      marker(w, type, end, paint, g, fade);
      w.close();
      console.log(json({ k: 'marker', theme: t.name, type, end, paint, fade, svg: w.finish() }));
    }
  }
  // Style declarations.
  const DECLS = [
    ['fill:#f9f', 'stroke:#333', 'stroke-width:4px'],
    ['color:red', 'font-weight:bold', 'font-style:italic', 'font-size:18px'],
    ['fill:rgb(255', ' 200', ' 200)', 'stroke-dasharray: 5 5'],
    ['font-family:Arial', ' Helvetica', ' sans-serif'],
    ['stroke-dasharray:5,3,2', 'opacity:0.5', 'fill-opacity:50%', 'mix-blend-mode:multiply'],
    ['fill:url(javascript:alert(1))', 'bogus:1', 'stroke:none', 'stroke-linecap:ROUND'],
    ['text-decoration:underline line-through', 'letter-spacing:2px', 'font-weight:700', 'font-size:larger'],
    ['font-size:1.5em', 'color:#0f0 !important', 'rx:5', 'ry:10'],
    ['fill:var(--x)', 'stroke:transparent', 'font-weight: 600'],
    [' fill : #abc ', 'stroke-width:-2', 'stroke-dashoffset:3.5px', 'font-size:2vw'],
    ['color:hsl(120, 50%, 50%)', 'stroke-linejoin:bevel', 'font-style:oblique', 'opacity:1.5'],
    [],
  ];
  for (const decls of DECLS) {
    const s = checkStyle(decls);
    const font = { family: 'Arimo', size: 16, weight: 400 };
    const [f, bits] = textStyle(s, font);
    console.log(json({ k: 'style', decls, shape: s.shape, text: s.text, font: f, bits }));
  }
  for (const v of ['18px', ' 1.5EM', '12pt', 'large', 'smaller', '2vw', '.5em', '5.', '10%', '1in', '3mm', '2pc', '7cm', 'abc', '14']) {
    console.log(json({ k: 'fontSize', v, base: 15, px: fontSizePx(v, 15) ?? null }));
  }
  for (const v of ['mdi:fire', ' mdi mdi-fire', 'fab fa-github', 'fa fa-book', 'fa-book', 'star', 'mdi fa-book', 'a:b:c', 'fas  fa-x', 'x\\ty-z', 'p q-r s'])
    console.log(json({ k: 'icon', v, name: normalizeIconName(v) ?? null }));
  // Node paint, per theme.
  for (const n of THEME_NAMES) {
    for (const plain of [false, true]) {
      for (const grad of [false, true]) {
        const t = createTheme(await loadTheme(n), {
          idPrefix: () => 'my-id',
          themeVariables: grad ? { useGradient: true } : {},
        });
        const p = nodePaint(t, () => plain);
        const g = t.gradient() ?? null;
        console.log(json({ k: 'paint', theme: n, plain, grad, paint: p, gradient: g, root: t.rootStyleText() }));
      }
    }
  }
  // Unknown icon.
  for (const size of [undefined, 24, 33.5]) {
    const w = streamWriter();
    writeFragment(w, size === undefined ? unknownIcon() : scaledUnknownIcon(size));
    console.log(json({ k: 'unknownIcon', size: size ?? null, svg: w.finish() }));
  }
}
