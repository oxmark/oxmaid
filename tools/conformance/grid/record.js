// Records the runGridLayoutCore and routeGridEdges calls of every case.
// usage: python3 grid/patch.py mermaid-rec.js && node grid/record.js $PWD/mermaid-rec.js cases.json rec.json
const { chromium } = require('playwright'); const fs = require('fs');
(async () => {
  const [rec, inp, out] = process.argv.slice(2);
  const cases = JSON.parse(fs.readFileSync(inp, 'utf8'));
  const b = await chromium.launch(process.env.CHROMIUM ? { executablePath: process.env.CHROMIUM } : {}); const p = await b.newPage();
  const res = [];
  for (const c of cases) {
    await p.setContent('<html><body><div id=c></div></body></html>');
    await p.addScriptTag({ path: rec });
    await p.evaluate(() => { globalThis.__grid = []; mermaid.initialize({ startOnLoad: false }); });
    const r = await p.evaluate(async (src) => {
      globalThis.__grid = [];
      let svg, error;
      try { svg = (await mermaid.render('d', src)).svg; } catch (e) { error = String(e.message || e).slice(0, 300); }
      return { calls: globalThis.__grid, svg, error };
    }, c.src).catch((e) => ({ error: 'page: ' + e, calls: [] }));
    res.push({ file: c.file, type: c.type, src: c.src, ...r });
    process.stderr.write(`${c.file}: ${r.calls.length} calls ${r.error || ''}\n`);
  }
  fs.writeFileSync(out, JSON.stringify(res));
  await b.close();
})();
