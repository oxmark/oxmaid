// Records `routeGridEdges` calls on random grid layouts from Mermaid 12.4.1.
//
// usage: node grid-router-random.js mermaid-rr.js count seed out.json [scale]
//
// `scale` multiplies the size of the large cases (default 1).
//
// `mermaid-rr.js` is Mermaid's IIFE bundle patched to record every
// `routeGridEdges` call into `globalThis.__grid` and to expose
// `runGridLayoutCore` as `globalThis.__runGridLayoutCore`
// (`grid-router-patch.py`). Each case builds a random `LayoutData`
// (nested groups, stacked cells, explicit placements, parallel, reverse and
// self-loop edges, labels) and runs the grid layout core on it directly.
const { chromium } = require('playwright');
const fs = require('fs');

(async () => {
  const [bundle, count, seed, out, scale = '1'] = process.argv.slice(2);
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined });
  const page = await browser.newPage();
  await page.setContent('<html><body><div id=c></div></body></html>');
  await page.addScriptTag({ path: bundle });
  // Rendering one grid diagram initializes the lazily loaded grid layout chunk.
  await page.evaluate(async () => {
    mermaid.initialize({ startOnLoad: false });
    await mermaid.render('warm', '---\nconfig:\n  layout: grid\n---\nflowchart LR\n  a --> b\n');
  });
  const results = await page.evaluate(
    ({ count, seed, scale }) => {
      let s = seed >>> 0;
      const rnd = () => {
        s = (s + 0x6d2b79f5) >>> 0;
        let t = s;
        t = Math.imul(t ^ (t >>> 15), t | 1);
        t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
      };
      const int = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1));
      const pick = (a) => a[Math.floor(rnd() * a.length)];
      const size = () => (rnd() < 0.3 ? int(20, 200) : Math.round(rnd() * 2000) / 10 + 10);
      const out = [];
      for (let c = 0; c < count; c++) {
        const big = rnd() < (scale > 1 ? 0.5 : 0.1);
        const n = big ? int(30 * scale, 70 * scale) : int(2, 14);
        const nodes = [];
        const groups = [];
        for (let i = 0; i < n; i++) {
          const isGroup = rnd() < 0.2;
          const node = { id: (rnd() < 0.1 ? 'n-' : 'n') + i, isGroup, label: isGroup ? 'G' + i : 'N' + i };
          if (isGroup) {
            if (rnd() < 0.8) node.labelBBox = { width: 30, height: pick([12, 19, 24.5]) };
          } else {
            node.width = size();
            node.height = size() / 2 + 5;
          }
          if (groups.length && rnd() < 0.5) node.parentId = pick(groups).id;
          nodes.push(node);
          if (isGroup) groups.push(node);
        }
        // Empty groups cannot be measured: give each one a child.
        for (const g of groups) {
          if (!nodes.some((x) => x.parentId === g.id)) {
            nodes.push({ id: g.id + '-c', isGroup: false, label: 'c', width: size(), height: size() / 2 + 5, parentId: g.id });
          }
        }
        const ids = nodes.map((x) => x.id);
        const edges = [];
        const m = big ? int(n, n * 2) : int(1, n + 4);
        for (let i = 0; i < m; i++) {
          let a = pick(ids);
          let b = rnd() < 0.08 ? a : pick(ids);
          if (edges.length && rnd() < 0.12) {
            const e = pick(edges);
            [a, b] = rnd() < 0.5 ? [e.start, e.end] : [e.end, e.start];
          }
          const edge = { id: `L_${a}_${b}_${i}`, start: a, end: b, type: 'arrow_point' };
          if (rnd() < 0.2) {
            const label = { id: `edge-label-${a}-${b}-${edge.id}`, isEdgeLabel: true, isGroup: false, label: 'x', width: int(10, 130), height: pick([21, 42, 84]) };
            nodes.push(label);
            edge.labelNodeId = label.id;
          }
          edges.push(edge);
        }
        const grid = {};
        if (rnd() < 0.5) grid.columns = int(1, 5);
        if (rnd() < 0.3) grid.rowGap = int(0, 80);
        if (rnd() < 0.3) grid.columnGap = int(0, 80);
        if (rnd() < 0.2) grid.cellGap = int(0, 30);
        if (rnd() < 0.2) grid.containerPadding = int(0, 30);
        if (rnd() < 0.2) grid.horizontalAlign = pick(['start', 'center', 'end']);
        if (rnd() < 0.2) grid.verticalAlign = pick(['top', 'center', 'bottom']);
        if (rnd() < 0.4) {
          grid.placements = {};
          for (const node of nodes) {
            if (!node.isEdgeLabel && rnd() < 0.5) {
              grid.placements[node.id] = { row: int(1, 4), column: int(1, 4) };
            }
          }
        }
        const data = { nodes, edges, config: { grid }, direction: 'TB', type: 'flowchart', layoutAlgorithm: 'grid' };
        globalThis.__grid = [];
        let error;
        try {
          globalThis.__runGridLayoutCore(data);
        } catch (e) {
          error = String((e && e.message) || e);
        }
        for (const call of globalThis.__grid) {
          if (call.kind === 'route') out.push({ file: `random-${seed}-${c}`, ...call });
        }
      }
      return out;
    },
    { count: Number(count), seed: Number(seed), scale: Number(scale) }
  );
  fs.writeFileSync(out, JSON.stringify(results));
  process.stderr.write(`${results.length} routing calls, ${results.filter((r) => r.error).length} errors\n`);
  await browser.close();
})();
