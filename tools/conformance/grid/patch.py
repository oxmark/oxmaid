# Patches the unminified Mermaid bundle to record the grid layout calls.
# usage: python3 grid/patch.py mermaid-rec.js
import os, sys
src = open(os.path.join(os.path.dirname(__file__), '../node_modules/mermaid/dist/mermaid.js')).read()
ser = r'''
globalThis.__grid = [];
globalThis.__gser = function(v, opts) {
  opts = opts || {};
  const refs = opts.refs || new Map(); // object -> ref json
  const seen = new Set();
  const go = (x, depth) => {
    if (x === undefined) return undefined;
    if (x === null) return null;
    const t = typeof x;
    if (t === 'number') return Number.isFinite(x) ? x : { $num: String(x) };
    if (t === 'string' || t === 'boolean') return x;
    if (t === 'function' || t === 'symbol' || t === 'bigint') return undefined;
    if (refs.has(x) && depth > 0) return refs.get(x);
    if (typeof Node !== 'undefined' && x instanceof Node) return { $dom: x.nodeName };
    if (x && typeof x.node === 'function' && typeof x.attr === 'function') return { $d3: true };
    if (seen.has(x)) return { $cycle: true };
    seen.add(x);
    let r;
    if (x instanceof Map) r = { $map: [...x].map(([k, val]) => [go(k, depth + 1), go(val, depth + 1)]) };
    else if (x instanceof Set) r = { $set: [...x].map((val) => go(val, depth + 1)) };
    else if (Array.isArray(x)) r = x.map((val) => { const o = go(val, depth + 1); return o === undefined ? null : o; });
    else {
      r = {};
      for (const k of Object.keys(x)) { const o = go(x[k], depth + 1); if (o !== undefined) r[k] = o; }
    }
    seen.delete(x);
    return r;
  };
  return go(v, 0);
};
globalThis.__gdata = function(d) {
  return globalThis.__gser({ nodes: d.nodes, edges: d.edges, config: { grid: d.config && d.config.grid, look: d.config && d.config.look }, direction: d.direction, type: d.type, layoutAlgorithm: d.layoutAlgorithm });
};
globalThis.__gresult = function(d, result) {
  const refs = new Map();
  for (const n of d.nodes) refs.set(n, { $node: n.id });
  for (const e of d.edges) refs.set(e, { $edge: e.id });
  return globalThis.__gser(result, { refs });
};
'''
anchor = '"use strict";'
i = src.index(anchor) + len(anchor)
src = src[:i] + ser + src[i:]
old = '    routeGridEdges(data6, result, options2.metrics, options2.routing);\n'
assert src.count(old) == 1
new = '''    const __rin = { layout: globalThis.__gdata(data6), result: globalThis.__gresult(data6, result) };
    let __rerr;
    try { routeGridEdges(data6, result, options2.metrics, options2.routing); } catch (e) { __rerr = String(e && e.message || e); globalThis.__grid.push({ kind: 'route', input: __rin, error: __rerr }); throw e; }
    globalThis.__grid.push({ kind: 'route', input: __rin, output: { edges: globalThis.__gser(data6.edges.map((e) => ({ id: e.id, points: e.points, curve: e.curve, cornerRadius: e.cornerRadius }))), layout: globalThis.__gdata(data6) } });
'''
src = src.replace(old, new)
old = '''    const working = cloneGridLayoutData(data6);
    const result = runGridLayoutCoreInPlace(working, options2);
    commitGridGeometry(working, data6);
'''
assert src.count(old) == 1
new = '''    const __cin = globalThis.__gdata(data6);
    const working = cloneGridLayoutData(data6);
    let result;
    try { result = runGridLayoutCoreInPlace(working, options2); } catch (e) { globalThis.__grid.push({ kind: 'core', input: __cin, error: String(e && e.message || e) }); throw e; }
    commitGridGeometry(working, data6);
    globalThis.__grid.push({ kind: 'core', input: __cin, output: globalThis.__gdata(data6), result: globalThis.__gresult(working, result) });
'''
src = src.replace(old, new)
open(sys.argv[1], 'w').write(src)
