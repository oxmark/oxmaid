// Typesets every formula of tests/fixtures/math13.txt with Mermaid 13's math plugin (MathJax
// 4.1.3) and writes the FNV-1a 64 hash of the paths next to it, or `!` for a formula it
// refuses. A line is a formula (`\n`, `\t` and `\\` escaped), a tab and the hash; to add one,
// append the formula and run this again.
//
// The font is 16 px, and a character MathJax has no glyph for is 10 px and its code modulo 7
// wide, as in the test (src/v13/plugins/math/tests.rs).
//
// usage: node math-oracle.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { typeset } from './node_modules/@mermaid-js/plugin-math/dist/engine.js';

const file = new URL('../../../tests/fixtures/math13.txt', import.meta.url);
const measure = (text) => {
  let width = 0;
  for (let i = 0; i < text.length; i++) width += 10 + (text.charCodeAt(i) % 7);
  return width;
};
const OPTIONS = { ex: 8, em: 16, measure };

function fnv1a64(text) {
  let h = 0xcbf29ce484222325n;
  for (const b of new TextEncoder().encode(text))
    h = BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n);
  return h.toString(16).padStart(16, '0');
}

function drawn(tex) {
  let box;
  try {
    box = typeset(tex, OPTIONS);
  } catch (error) {
    if (error.name !== 'MathError') throw error;
    return '!';
  }
  // MathJax keeps the width of `\hsize` for the formulas after it.
  if (tex.includes('hsize')) typeset('\\hsize=100000em x', OPTIONS);
  let out = `${box.width} ${box.height} ${box.baseline}\n`;
  for (const { tag, attrs, children = [] } of box.node.children) {
    out += tag;
    for (const [name, value] of Object.entries(attrs)) out += `\t${name}=${value}`;
    for (const text of children) out += `\t${text}`;
    out += '\n';
  }
  return fnv1a64(out);
}

const unescape = (s) =>
  s.replace(/\\(.)/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c));
const out = readFileSync(file, 'utf8')
  .split('\n')
  .filter((line) => line !== '')
  .map((line) => line.split('\t')[0])
  .map((tex) => `${tex}\t${drawn(unescape(tex))}\n`);
writeFileSync(file, out.join(''));
