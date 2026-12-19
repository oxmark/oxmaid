// Prints Mermaid 13's SVG for one source (a file, or stdin), rendered exactly
// as oracle.mjs renders the fixtures. Diff it with oxmaid's output.
//
// usage: node render.mjs [file.mmd]
import { readFileSync } from 'node:fs';
import mermaid from '@mermaid-js/mermaid-max';

const NOW = Date.UTC(2026, 0, 1);
process.env.TZ ??= 'UTC';
mermaid.initialize({ deterministic: true });
const src = readFileSync(process.argv[2] ?? 0, 'utf8');
try {
  const r = await mermaid.render('d', src, { now: NOW });
  process.stdout.write(r.svg);
  for (const w of r.warnings) console.error(`warning ${w.code}: ${w.message}`);
} catch (e) {
  console.error(`error ${e?.code}: ${e?.message}`);
  process.exit(1);
}
