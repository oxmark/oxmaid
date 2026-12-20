// Recording helper: globalThis.__rec(name, fn) wraps an engine so that each call writes
// {e: name, case, g: input, c: ctx-part, m: output} as one JSON line to REC_OUT.
import { appendFileSync } from 'node:fs';
const out = process.env.REC_OUT;
const enc = (k, v) => {
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return 'NaN';
    if (v === Infinity) return 'Infinity';
    if (v === -Infinity) return '-Infinity';
    if (Object.is(v, -0)) return '-0';
    return v;
  }
  if (v instanceof Map) return { __map: [...v.entries()] };
  if (v instanceof Set) return { __set: [...v] };
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (typeof v === 'function') return undefined;
  return v;
};
globalThis.__recCase = '';
globalThis.__recDepth = 0;
globalThis.__rec = (name, fn, nargs = 1, ctxPart) => (...args) => {
  const gin = out ? JSON.stringify(args.slice(0, nargs), enc) : undefined;
  const cin = out && ctxPart ? JSON.stringify(ctxPart(args[nargs]) ?? null, enc) : 'null';
  let r, err;
  try { r = fn(...args); } catch (e) { err = String(e?.message ?? e); }
  if (out) {
    const line = `{"e":${JSON.stringify(name)},"case":${JSON.stringify(globalThis.__recCase)},"g":${gin},"c":${cin},` +
      (err !== undefined ? `"err":${JSON.stringify(err)}}` : `"m":${JSON.stringify(r, enc)}}`);
    appendFileSync(out, line + '\n');
  }
  if (err !== undefined) throw new Error(err);
  return r;
};
