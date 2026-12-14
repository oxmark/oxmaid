// Lists the characters of src/font_metrics_fallback.rs that Chromium draws with Unifont when the
// font is Mermaid's "Recursive Variable",arial,sans-serif, as inclusive ranges.
// usage: [CHROMIUM=path] node fallback_fonts.js ../../src/font_metrics_fallback.rs unifont.json
const { chromium } = require('playwright'); const fs = require('fs');
(async () => {
  const [table, out] = process.argv.slice(2);
  const src = fs.readFileSync(table, 'utf8');
  const regular = src.slice(src.indexOf('FALLBACK_REGULAR'), src.indexOf('FALLBACK_BOLD'));
  const codes = [];
  for (const m of regular.matchAll(/\(0x([0-9A-F]+), 0x([0-9A-F]+),/g)) {
    for (let c = parseInt(m[1], 16); c <= parseInt(m[2], 16); c++) codes.push(c);
  }
  const b = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const p = await b.newPage();
  const cdp = await p.context().newCDPSession(p);
  await cdp.send('DOM.enable'); await cdp.send('CSS.enable');
  const font = `16px "Recursive Variable",arial,sans-serif`;
  const ranges = [];
  for (let k = 0; k < codes.length; k += 2000) {
    const chunk = codes.slice(k, k + 2000);
    await p.setContent('<html><body>' + chunk.map((c) => `<span style='font:${font}'>&#${c};</span>`).join('') + '</body></html>');
    const doc = await cdp.send('DOM.getDocument', { depth: -1 });
    const { nodeIds } = await cdp.send('DOM.querySelectorAll', { nodeId: doc.root.nodeId, selector: 'span' });
    for (let i = 0; i < chunk.length; i++) {
      const { fonts } = await cdp.send('CSS.getPlatformFontsForNode', { nodeId: nodeIds[i] });
      if (fonts.length !== 1 || fonts[0].postScriptName !== 'Unifont') continue;
      const last = ranges[ranges.length - 1];
      if (last && last[1] === chunk[i] - 1) last[1] = chunk[i]; else ranges.push([chunk[i], chunk[i]]);
    }
  }
  fs.writeFileSync(out, JSON.stringify(ranges));
  await b.close();
})();
