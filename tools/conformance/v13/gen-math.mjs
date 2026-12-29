// Writes the tables of oxmaid's math plugin from MathJax 4.1.3 as Mermaid 13's plugin-math sets
// it up: the TeX symbols (`tex/tables.rs`), the operators (`operators.rs`) and the font
// (`output/font.bin`, `output/font_tables.rs`), in src/v13/plugins/math.
//
// usage: npm install && node gen-math.mjs && cargo fmt
import { TeX } from '@mathjax/src/js/input/tex.js';
import '@mathjax/src/js/input/tex/base/BaseConfiguration.js';
import '@mathjax/src/js/input/tex/ams/AmsConfiguration.js';
import '@mathjax/src/js/input/tex/amscd/AmsCdConfiguration.js';
import '@mathjax/src/js/input/tex/boldsymbol/BoldsymbolConfiguration.js';
import '@mathjax/src/js/input/tex/cancel/CancelConfiguration.js';
import '@mathjax/src/js/input/tex/color/ColorConfiguration.js';
import '@mathjax/src/js/input/tex/enclose/EncloseConfiguration.js';
import '@mathjax/src/js/input/tex/mathtools/MathtoolsConfiguration.js';
import '@mathjax/src/js/input/tex/verb/VerbConfiguration.js';
import BM from '@mathjax/src/js/input/tex/base/BaseMethods.js';
import PM from '@mathjax/src/js/input/tex/ParseMethods.js';
import { AmsMethods as AM } from '@mathjax/src/js/input/tex/ams/AmsMethods.js';
import CD from '@mathjax/src/js/input/tex/amscd/AmsCdMethods.js';
import { MathtoolsMethods as MM } from '@mathjax/src/js/input/tex/mathtools/MathtoolsMethods.js';
import { ColorMethods as CM } from '@mathjax/src/js/input/tex/color/ColorMethods.js';
import { registerKatexPackage } from './node_modules/@mermaid-js/plugin-math/dist/macros.js';
import fs from 'fs';
import { OPTABLE, RANGES } from '@mathjax/src/js/core/MmlTree/OperatorDictionary.js';
import '@mathjax/src/js/output/common/LinebreakVisitor.js';
import { COLORS } from '@mathjax/src/js/input/tex/color/ColorConstants.js';
import { createMermaidTexFont } from './node_modules/@mermaid-js/plugin-math/dist/font.js';

const ROOT = new URL('../../../src/v13/plugins/math/', import.meta.url).pathname;

/** Every command, environment, delimiter and character, by the map that is asked first. */
function symbols() {
  registerKatexPackage();
  const PACKAGES = [
    'base',
    'ams',
    'amscd',
    'boldsymbol',
    'cancel',
    'color',
    'enclose',
    'mathtools',
    'verb',
    'mermaid-katex',
  ];
  const input = new TeX({
    packages: PACKAGES,
    mathtools: { 'allow-mathtoolsset': false, legacycolonsymbols: true },
  });
  const H = input.parseOptions.handlers;
  const names = new Map();
  for (const [p, o] of [
    ['', PM],
    ['', BM],
    ['', AM],
    ['Cd', CD],
    ['', MM],
    ['', CM],
  ])
    for (const [k, f] of Object.entries(o))
      if (typeof f === 'function' && !names.has(f)) names.set(f, p + k);
  const nm = (f) => names.get(f) || f.name || '?';
  const out = {};
  for (const kind of ['character', 'delimiter', 'macro', 'environment']) {
    const h = H.get(kind);
    const maps = [...h._configuration].map((x) => x.item);
    const toks = new Set();
    const isD = (m) => m.constructor.name === 'DelimiterMap' && kind === 'macro';
    for (const m of maps)
      if (m.map)
        for (const k of m.map.keys())
          if (isD(m)) {
            if (k.startsWith('\\')) toks.add(k.slice(1));
          } else toks.add(k);
    const res = [];
    for (const t of toks)
      for (const m of maps) {
        if (!m.map) continue;
        const k = isD(m) ? '\\' + t : t;
        if (!m.contains(k)) continue;
        const v = m.lookup(k);
        if ('func' in v || v._func) {
          res.push([t, m.constructor.name, nm(v.func), v.args]);
        } else
          res.push([t, m.constructor.name, m.parser ? nm(m.parser) : '', v.char, v.attributes]);
        break;
      }
    out[kind] = res;
  }
  return out;
}

/** `tex/tables.rs` and `operators.rs`. */
function writeTables(o) {
  const q = (s) =>
    '"' +
    [...s]
      .map((c) => {
        const n = c.codePointAt(0);
        if (c === '"' || c === '\\') return '\\' + c;
        if (n < 32 || n > 126) return '\\u{' + n.toString(16) + '}';
        return c;
      })
      .join('') +
    '"';
  const fn = (n) =>
    ({
      rule: 'RuleLatex',
      Cdarrow: 'CdArrow',
      CdminCDarrowwidth: 'CdMinWidth',
      CdminCDarrowheight: 'CdMinHeight',
      CdCD: 'Cd',
      refuseCommand: 'Refuse',
      lcGreek: 'LcGreek',
      ucGreek: 'UcGreek',
    })[n] || n[0].toUpperCase() + n.slice(1);
  const cmp = (a, b) => Buffer.compare(Buffer.from(a[0]), Buffer.from(b[0]));
  let out = `// Generated from MathJax 4.1.3 (Apache-2.0): its TeX symbol maps, operator dictionary and colours.\n// Do not edit: run \`node gen-math.mjs\` in tools/conformance/v13, then \`cargo fmt\`.\n\n`;
  const used = new Set();
  const arg = (a) => (a === null ? '~' : a === true ? 'true' : a === false ? 'false' : String(a));
  const ent = (r) => {
    used.add(fn(r[2]));
    let a;
    if (r[1] === 'CharacterMap' || r[1] === 'DelimiterMap') {
      a = [r[3], ...Object.entries(r[4] || {}).flatMap(([k, v]) => [k, arg(v)])];
    } else a = (r[3] || []).map(arg);
    return `(${q(r[0])}, F::${fn(r[2])}, &[${a.map(q).join(', ')}]),\n`;
  };
  let body = '';
  for (const [k, n] of [
    ['macro', 'MACROS'],
    ['environment', 'ENVIRONMENTS'],
    ['delimiter', 'DELIMITERS'],
    ['character', 'CHARACTERS'],
  ]) {
    body += `pub(super) static ${n}: &[Entry] = &[\n${o[k]
      .sort(cmp)
      .map((r) => {
        if (k === 'environment' && r[3].length && r[3][0] === null)
          r = [r[0], r[1], r[2], r[3].slice(1)];
        return ent(r);
      })
      .join('')}];\n\n`;
  }
  out +=
    `/// What a command, an environment or a character does.\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n#[allow(clippy::enum_variant_names)]\npub(super) enum F {\n${[
      ...used,
    ]
      .sort()
      .map((x) => '    ' + x + ',\n')
      .join(
        '',
      )}}\n\n/// A name, what it does and its arguments (\`~\` for \`null\`), sorted by name.\npub(super) type Entry = (&'static str, F, &'static [&'static str]);\n\n` +
    body;
  out += `/// \`COLORS\`: the colour names of TeX.\npub(super) static COLORS: &[(&str, &str)] = &[\n${[
    ...COLORS,
  ]
    .sort(cmp)
    .map(([a, b]) => `(${q(a)}, ${q(b)}),\n`)
    .join('')}];\n\n`;
  fs.writeFileSync(ROOT + 'tex/tables.rs', out);
  const FL = {
    fence: 1,
    stretchy: 2,
    symmetric: 4,
    largeop: 8,
    movablelimits: 16,
    accent: 32,
    linebreakstyle: 64,
    separator: 128,
  };
  let op = `// Generated from MathJax 4.1.3 (Apache-2.0): its operator dictionary.\n// Do not edit: run \`node gen-math.mjs\` in tools/conformance/v13, then \`cargo fmt\`.\n\n/// Text, left and right space in 1/18 em, TeX class and attributes (\`FENCE\` and the like).\npub(super) type Op = (&'static str, u8, u8, i8, u8);\n\n`;
  for (const f of ['prefix', 'postfix', 'infix']) {
    op += `pub(super) static ${f.toUpperCase()}: &[Op] = &[\n${Object.entries(OPTABLE[f])
      .sort(cmp)
      .map(
        ([k, d]) =>
          `(${q(k)}, ${d[0]}, ${d[1]}, ${d[2]}, ${Object.keys(d[3] || {})
            .filter((x) => x !== 'linebreak')
            .reduce((s, x) => {
              if (!FL[x]) throw x;
              return s | FL[x];
            }, 0)}),\n`,
      )
      .join('')}];\n\n`;
  }
  op += `/// \`RANGES\`: first and last character, TeX class, element and whether it is upright.\npub(super) static RANGES: &[(u32, u32, i8, Kind, bool)] = &[\n${RANGES.map((r) => `(${r[0]}, ${r[1]}, ${r[2]}, Kind::${r[3][0].toUpperCase() + r[3].slice(1)}, ${!!r[4]}),\n`).join('')}];\n\n`;
  let r = [],
    p = -2;
  for (let c = 128; c < 0x110000; c++) {
    if (c >= 0xd800 && c < 0xe000) continue;
    const x = String.fromCodePoint(c);
    if (x.normalize('NFD').match(/[a-zA-Z\u0370-\u03F0]/)) {
      if (c === p + 1) r[r.length - 1][1] = c;
      else r.push([c, c]);
      p = c;
    }
  }
  op += `/// The characters past ASCII that decompose into a Latin or Greek letter.\npub(super) static LETTERS: &[(u32, u32)] = &[\n${r.map((x) => `(${x[0]}, ${x[1]}),`).join(' ')}\n];\n`;
  fs.writeFileSync(
    ROOT + 'operators.rs',
    op.replace('\n/// Text,', '\nuse super::mml::Kind;\n\n/// Text,'),
  );
}

/** `output/font.bin` and `output/font_tables.rs`. */
function writeFont() {
  const F = createMermaidTexFont();
  const f = new F();
  const out = ROOT + 'output/';
  const names = Object.keys(f.variant);
  const own = [];
  const seen = new Map();
  // layers: own map objects by variant
  for (const v of names) {
    own.push(f.variant[v].chars);
  }
  const defs = [...F.defaultVariants];
  const th = (x) => {
    const n = Math.round((x ?? 0) * 1000);
    if (Math.abs(n / 1000 - (x ?? 0)) > 1e-12 || n > 32767 || n < -32768)
      throw new Error('not thousandths ' + x);
    return n;
  };
  const paths = [];
  const at = new Map();
  let size = 0;
  const push = (b) => {
    const k = b.toString('latin1');
    if (at.has(k)) return at.get(k);
    const o = size;
    at.set(k, o);
    paths.push(b);
    size += b.length;
    return o;
  };
  const zz = (n) => {
    let u = n >= 0 ? n * 2 : -n * 2 - 1;
    const r = [];
    while (u > 127) {
      r.push((u & 127) | 128);
      u = Math.floor(u / 128);
    }
    r.push(u);
    return r;
  };
  const uv = (u) => {
    const r = [];
    while (u > 127) {
      r.push((u & 127) | 128);
      u = Math.floor(u / 128);
    }
    r.push(u);
    return r;
  };
  function enc(p) {
    // implicit leading M and trailing Z
    const t = (p ? 'M' + p + 'Z' : '').match(/[A-Za-z]|-?\d+(?:\.\d+)?/g) || [];
    const cmds = [];
    let i = 0,
      cmd = '';
    while (i < t.length) {
      if (/[A-Z]/.test(t[i])) {
        cmd = t[i++];
        if (cmd === 'Z') {
          cmds.push(['Z']);
          continue;
        }
      }
      const n = { M: 2, L: 2, C: 6 }[cmd];
      if (!n) throw new Error('op ' + cmd);
      const a = t.slice(i, i + n).map(Number);
      if (a.length !== n || a.some((x) => !Number.isInteger(x))) throw new Error('args ' + p);
      i += n;
      cmds.push([cmd, ...a]);
      if (cmd === 'M') cmd = 'L';
    }
    const b = [];
    let x = 0,
      y = 0;
    for (let k = 0; k < cmds.length;) {
      let j = k;
      while (j < cmds.length && cmds[j][0] === cmds[k][0] && j - k < 63) j++;
      b.push(({ M: 1, L: 2, C: 3, Z: 0 }[cmds[k][0]] << 6) | (j - k));
      for (; k < j; k++) {
        const c = cmds[k];
        for (let q = 1; q < c.length; q += 2) {
          b.push(...zz(c[q] - x), ...zz(c[q + 1] - y));
          x = c[q];
          y = c[q + 1];
        }
      }
    }
    return Buffer.from([...uv(cmds.length ? b.length : 0), ...b]);
  }
  let recs = [];
  const counts = [];
  for (const c of own) {
    let n = 0;
    for (const k of Object.keys(c)
      .map(Number)
      .sort((a, b) => a - b)) {
      const e = c[k];
      if (!Array.isArray(e)) throw new Error('dyn');
      const o = e[3] || {};
      let kind = 0,
        data = 0;
      for (const q of Object.keys(o))
        if (!['p', 'sk', 'ic', 'dx', 'c', 'smp', 'oc'].includes(q)) throw new Error(q);
      if (o.smp !== undefined) {
        kind = 3;
        data = o.smp;
        if (o.p || o.c) throw new Error('smp+p');
      } else if ('p' in o) {
        kind = 1;
        data = push(enc(o.p));
      } else if ('c' in o) {
        kind = 2;
        const s = Buffer.from(o.c);
        data = push(Buffer.from([...uv(s.length), ...s]));
      }
      const b = Buffer.alloc(22);
      b.writeUInt32LE(k, 0);
      b.writeUInt32LE(((kind << 30) >>> 0) + data, 4);
      [e[0], e[1], e[2], o.sk, o.ic, o.dx, o.oc].forEach((v, i) =>
        b.writeInt16LE(th(v), 8 + 2 * i),
      );
      recs.push(b);
      n++;
    }
    counts.push(n);
  }
  const head = Buffer.alloc(4 * names.length);
  counts.forEach((n, i) => head.writeUInt32LE(n, 4 * i));
  const blob = Buffer.concat([head, ...recs, ...paths]);
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(out + 'font.bin', blob);
  const idx = (n) => (n == null ? 'NO' : String(names.indexOf(n)));
  let r = `// Generated from MathJax 4.1.3 and @mathjax/mathjax-tex-font 4.1.3 (Apache-2.0), with the glyphs\n// @mermaid-js/plugin-math adds. Do not edit: run \`node gen-math.mjs\` in tools/conformance/v13,\n// then \`cargo fmt\`.\n\nuse super::font::{Delim, Variant, H, V};\n\n/// No variant.\nconst NO: u8 = u8::MAX;\n\n`;
  const css = f.cssFontMap;
  r += `/// The variants, in the order of the font's tables: a name, the variant it inherits from and the\n/// one it copies, and whether text it lacks is italic and bold.\npub(super) static VARIANTS: &[Variant] = &[\n${names
    .map((n) => {
      const d = defs.find((d) => d[0] === n) || [n];
      const c = css[n] || ['serif', false, false];
      return `Variant { name: "${n}", inherits: ${idx(d[1])}, copies: ${idx(d[2])}, italic: ${!!c[1]}, bold: ${!!c[2]} },\n`;
    })
    .join('')}];\n\n`;
  const fl = (x) => (Number.isInteger(x) ? x + '.0' : String(x));
  r += `/// The characters that stretch, by code.\npub(super) static DELIMITERS: &[(u32, Delim)] = &[\n`;
  for (const [k, d] of Object.entries(f.delimiters).sort((a, b) => a[0] - b[0])) {
    for (const q of Object.keys(d))
      if (!['dir', 'sizes', 'stretch', 'stretchv', 'HDW', 'hd', 'c', 'fullExt', 'min'].includes(q))
        throw new Error(q);
    const st = (d.stretch || []).map(
      (c, i) =>
        `(${c}, ${['-size4', 'normal', '-smallop'].map((v) => names.indexOf(v))[(d.stretchv || [])[i] ?? 0]})`,
    );
    r += `(${k}, Delim { dir: ${d.dir === 'h' ? 'H' : 'V'}, char: ${d.c ?? 0}, sizes: &[${(d.sizes || []).map(fl)}], stretch: &[${st}], hdw: [${(d.HDW || [0.75, 0.25, 0]).map(fl)}], hd: ${d.hd ? `Some([${d.hd.map(fl)}])` : 'None'}, ext: ${d.fullExt ? `Some([${d.fullExt.map(fl)}])` : 'None'}, min: ${fl(d.min ?? 0)} }),\n`;
  }
  r += `];\n`;
  fs.writeFileSync(out + 'font_tables.rs', r);
}

writeTables(JSON.parse(JSON.stringify(symbols())));
writeFont();
