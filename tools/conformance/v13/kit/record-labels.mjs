// Label layout with inline links and images, and the writer's label drawing, recorded for
// `src/v13/core/text/label_tests.rs`: random labels made of link, image, emphasis and text
// fragments, in each markup mode, with and without image labels and at each security level.
import { tableMeasurer, layoutLabel, inlineSpans, DEFAULT_FONT_FAMILY } from '@mermaid-js/core/text';
import { tagsOnly } from '../node_modules/@mermaid-js/core/dist/text/tags-only.js';
import { streamWriter } from '@mermaid-js/core/svg';

const FRAGMENTS = [
  'word', 'two words', 'Supercalifragilisticexpialidocious', ' ', '  ', '漢字かな', '😀', 'soft\u00adhyphen',
  '<a href=https://x.org>', '</a>', '<A HREF="https://y.org/p?q=1&amp;r=2" title="T &amp; x">',
  '<a href="javascript:alert(1)">', '<a target=_top href=/rel>', '<a target=evil href=mailto:a@b.c>',
  '<a href="">', '<a>', '</a >', '[text](https://x.y "ti")', '[t **b**](https://x.y)', '[t](<a b>)',
  '[e]()', '[n](javascript:x)', '[x](a(b)c)', '[x]', '](', '![alt](https://i.org/x.png)',
  '![](data:image/png;base64,AAAA)', '![a\\*b](x.png "T")', '<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=">',
  '<img src=x.png width=30 height="40px" alt="A" title="T">', '<img src="data:text/html;base64,PGI+">',
  '<img src="https://i.org/big.png" width=5000>', '<img alt=only>', '<IMG SRC=\'y.jpg\' height=12/>',
  '<img src="data:,abc">', '**', '*', '_', '__', '`code`', '`', '<b>', '</b>', '<i>', '</i>', '<sub>', '</sub>',
  '<br>', '\n', '&lt;', '&amp;', '&#x41;', '\\[', '\\*', 'fa:fa-car', '$$x^2$$', '<span>', '<a href=#x>',
];

const SETTINGS = [
  { name: 'none' },
  { name: 'strict', securityLevel: 'strict' },
  { name: 'images', image: 'strict', securityLevel: 'strict' },
  { name: 'loose', image: 'loose', securityLevel: 'loose' },
  { name: 'stricter', image: 'stricter', securityLevel: 'stricter' },
  { name: 'schemes', securityLevel: 'strict', linkSchemes: ['ftp', 'https', 'javascript'] },
  { name: 'tagsOnly', securityLevel: 'strict', tagsOnly: true },
];

export async function record({ rand, pick, json, COUNT }) {
  const m = tableMeasurer;
  for (let i = 0; i < COUNT * 100; i++) {
    const n = 1 + Math.floor(rand() * 8);
    let raw = '';
    for (let k = 0; k < n; k++) {
      if (rand() < 0.15) raw += pick(['- ', '* ', '  - ']);
      raw += pick(FRAGMENTS);
      if (rand() < 0.5) raw += ' ';
    }
    const setting = pick(SETTINGS);
    const markup = pick(['plain', 'emphasis', 'markdown']);
    const maxWidth = pick([Infinity, 40, 90, 160, 300]);
    const font = { family: DEFAULT_FONT_FAMILY, size: pick([16, 14, 12.5]), weight: pick([400, 700]) };
    const style = rand() < 0.2 ? 1 : 0;
    const keepWords = rand() < 0.3;
    const inAnchor = rand() < 0.2;
    const attrs = pick([
      { fill: 'red' },
      { class: 'c', transform: 'rotate(5)', 'data-id': 'n1', id: 't1', cursor: 'pointer' },
      { 'text-anchor': 'end', style: 'x' },
    ]);
    let inline;
    if (setting.name !== 'none') {
      inline = inlineSpans([], () => {}, 'svg', undefined, [], {
        image: setting.image,
        securityLevel: setting.securityLevel,
        linkSchemes: setting.linkSchemes,
      });
      if (setting.tagsOnly) inline = tagsOnly(inline);
    }
    const box = layoutLabel(raw, font, maxWidth, m, { markup, inline, style, keepWords });
    const w = streamWriter();
    w.open('g');
    if (inAnchor) w.open('a', { href: '#z' });
    w.label(box, 10.5, -3.25, attrs);
    if (inAnchor) w.close();
    w.close();
    console.log(
      json({
        k: 'label', raw, setting: setting.name, markup, maxWidth, font, style, keepWords, inAnchor, attrs,
        width: box.width, height: box.height, baselines: box.baselines ?? null, svg: w.finish(),
      })
    );
  }
}
