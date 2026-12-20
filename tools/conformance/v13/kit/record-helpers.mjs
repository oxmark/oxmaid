// The shared kit's small helpers, recorded for `src/v13/shared/config/tests.rs`: config
// readers, the ellipsis, segment clipping, grown boxes and the palette-slot rules.
import * as R from '../node_modules/@mermaid-js/shared/dist/config/readers.js';
import { truncateLineWithEllipsis } from '../node_modules/@mermaid-js/shared/dist/text/ellipsis.js';
import { clipSegment } from '../node_modules/@mermaid-js/shared/dist/layout/segment-clip.js';
import { grownBox } from '../node_modules/@mermaid-js/shared/dist/layout/grown.js';
import { slotTint, slotOutline } from '../node_modules/@mermaid-js/shared/dist/theme/tint.js';
import { tableMeasurer, layoutLabel, DEFAULT_FONT_FAMILY } from '@mermaid-js/core/text';

const VALUES = [
  undefined, null, true, false, 0, -0, 12, -3.5, 1e5, NaN, Infinity, '', ' ', '20', ' 20 ', '2.5', '20px', '.5', '5.',
  '+3', '-1e3', '1e', '0x10', 'bold', 'bolder', 'normal', '700', 'abc', [], [7], ['8'], [1, 2], {}, '1_0', '١٢',
];

export async function record({ rand, pick, round, json, COUNT }) {
  for (const v of VALUES) {
    console.log(json({
      k: 'reader', v: v === undefined ? { undef: true } : v,
      numeric: typeof v === 'string' ? R.NUMERIC.test(v) : null,
      num: Number(v), raw: R.rawConfigNumber(v), rawBlank: R.rawConfigNumber(v, true),
      cfg: R.configNumber(v, 0, 100) ?? null, weight: R.fontWeightOf(v, 700, 400),
      umw: [R.useMaxWidth(v), R.useMaxWidth(v, 'truthy'), R.useMaxWidth(v, 'boolean', false)],
      len: R.lengthReader('X', undefined)(v, 9, 'p', 1),
      lens: R.configLengths('s', 'X', v === undefined ? {} : { k: v }, { k: 33 }, undefined)('k') ?? null,
      range: R.configRanges('s', 'X', v === undefined ? {} : { k: v }, () => {})('k', 5, { min: 0, max: 50, wants: '' }),
    }));
  }
  const m = tableMeasurer;
  const WORDS = ['alpha', 'beta gamma', 'Supercalifragilistic', '漢字', '😀 ok', 'x'];
  for (let i = 0; i < COUNT * 20; i++) {
    const font = { family: DEFAULT_FONT_FAMILY, size: pick([12, 16]), weight: pick([400, 700]) };
    const raw = Array.from({ length: 1 + Math.floor(rand() * 4) }, () => (rand() < 0.3 ? '**' : '') + pick(WORDS)).join(' ');
    const box = layoutLabel(raw, font, Infinity, m, { markup: 'markdown' });
    const room = round(rand() * 160);
    const allowEmpty = rand() < 0.5;
    const [runs, width] = truncateLineWithEllipsis(box.lines[0] ?? [], room, font, m, { allowEmpty });
    console.log(json({ k: 'ellipsis', raw, font, room, allowEmpty, runs: runs.map((r) => [r.text, r.width]), width }));
  }
  for (let i = 0; i < COUNT * 20; i++) {
    const p = { x: round(rand() * 20 - 5), y: round(rand() * 20 - 5) };
    const d = { x: pick([0, round(rand() * 20 - 10)]), y: pick([0, round(rand() * 20 - 10)]) };
    const s = { x0: 0, y0: 0, x1: round(rand() * 10), y1: round(rand() * 10) };
    console.log(json({ k: 'clip', p, d, s, out: clipSegment(p, d, s) ?? null }));
    const ms = { width: round(rand() * 50), height: round(rand() * 50) };
    const bx = rand() < 0.2 ? undefined : { width: round(ms.width + rand() * 4 - 1, 1000), height: round(ms.height + rand() * 4 - 1, 1000) };
    console.log(json({ k: 'grown', ms, bx: bx ?? null, out: grownBox(ms, bx) }));
  }
  for (const [n, w] of [[0, undefined], [3, 25], [11, 7.5]])
    console.log(json({ k: 'tint', n, w: w ?? 16, tint: slotTint(n, w), outline: slotOutline(n) }));
}
