// Dumps Mermaid 12.3's theme variables for every theme, with and without
// overrides, as JSON. usage: node theme/oracle.js oracle.json (from tools/conformance)
const { chromium } = require('playwright'); const fs = require('fs'); const path = require('path');
const THEMES = ['base', 'dark', 'default', 'forest', 'neutral', 'neo', 'neo-dark', 'redux',
  'redux-dark', 'redux-color', 'redux-dark-color'];
const OVERRIDES = [
  undefined,
  { primaryColor: '#ff0000' },
  { primaryColor: '#00ff00', darkMode: true, background: '#333' },
  { primaryColor: 'rgb(10, 20, 200)', lineColor: 'hsl(120, 50%, 50%)', nodeBorder: 'red',
    xyChart: { titleColor: 'blue' } },
  { primaryColor: '#abc', secondaryColor: 'Purple', tertiaryColor: 'hsla(30, 40%, 50%, 0.5)' },
];
(async () => {
  const b = await chromium.launch(); const p = await b.newPage();
  const res = [];
  for (const theme of THEMES) for (const overrides of OVERRIDES) {
    await p.setContent('<html><body></body></html>');
    await p.addScriptTag({ path: path.join(__dirname, '../node_modules/mermaid/dist/mermaid.min.js') });
    const vars = await p.evaluate(([theme, themeVariables]) => {
      mermaid.initialize({ startOnLoad: false, theme, themeVariables });
      const v = mermaid.mermaidAPI.getConfig().themeVariables;
      const out = {};
      for (const k of Object.keys(v)) {
        const x = v[k];
        if (x && typeof x === 'object' && !Array.isArray(x)) {
          for (const s of Object.keys(x)) out[k + '.' + s] = String(x[s]);
        } else out[k] = String(x);
      }
      return out;
    }, [theme, overrides]);
    res.push({ theme, overrides: overrides || null, vars });
  }
  fs.writeFileSync(process.argv[2], JSON.stringify(res));
  await b.close();
})();
