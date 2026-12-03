// Times Mermaid 12.3's `mermaid.render` in Chromium on Mermaid files: one page,
// Mermaid loaded once, 3 warm-up renders, then the best of 20. Browser start
// and script loading are not counted. See docs/performance.md.
// usage: node bench-mermaid.js ../../examples/diagrams/*.mmd   (from tools/conformance)
const { chromium } = require('playwright'); const fs = require('fs'); const path = require('path');
(async () => {
  const files = process.argv.slice(2);
  const b = await chromium.launch(); const p = await b.newPage();
  await p.setContent('<html><body><div id=c></div></body></html>');
  await p.addScriptTag({ path: path.join(__dirname, 'node_modules/mermaid/dist/mermaid.min.js') });
  await p.evaluate(() => mermaid.initialize({ startOnLoad: false }));
  for (const f of files) {
    const best = await p.evaluate(async (src) => {
      for (let i = 0; i < 3; i++) await mermaid.render(`w${i}`, src);
      let best = Infinity;
      for (let i = 0; i < 20; i++) {
        const t = performance.now();
        await mermaid.render(`r${i}`, src);
        best = Math.min(best, performance.now() - t);
      }
      return best;
    }, fs.readFileSync(f, 'utf8'));
    console.log(`${path.basename(f)}\t${best.toFixed(3)} ms`);
  }
  await b.close();
})();
