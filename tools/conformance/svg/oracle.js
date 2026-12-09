// Renders every input with Mermaid 12.4.1 in Chromium, with the id `d` and a
// fresh page per case (Mermaid keeps module state between renders).
// usage: node svg/oracle.js inputs.json oracle.json   (from tools/conformance)
const { chromium } = require('playwright'); const fs = require('fs'); const path = require('path');
(async () => {
  const [inp, out] = process.argv.slice(2);
  const cases = JSON.parse(fs.readFileSync(inp, 'utf8'));
  const b = await chromium.launch(); const p = await b.newPage();
  const res = [];
  for (const c of cases) {
    await p.setContent('<html><body><div id=c></div></body></html>');
    await p.addScriptTag({ path: path.join(__dirname, '../node_modules/mermaid/dist/mermaid.min.js') });
    await p.evaluate(() => mermaid.initialize({ startOnLoad: false }));
    const r = await p.evaluate(async (src) => {
      try { return { svg: (await mermaid.render('d', src)).svg }; }
      catch (e) { return { error: String(e.message || e).slice(0, 300) }; }
    }, c.src).catch((e) => ({ error: 'page: ' + e }));
    res.push({ ...c, ...r });
  }
  fs.writeFileSync(out, JSON.stringify(res));
  await b.close();
})();
