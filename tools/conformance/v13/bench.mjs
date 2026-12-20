// Times Mermaid 13's `mermaid.render` in Node, rendered as oracle.mjs renders
// the fixtures (deterministic text measurement, id `d`, fixed `now`). Each
// argument is a Mermaid file (one diagram) or a fixture file
// (tests/fixtures/svg13/<type>.txt, every `>>> ` source in it). After WARM
// warm-up passes, prints the best of RUNS passes over each argument's
// sources. PLAIN=1 skips sources that set config (front matter `config:` or a
// `%%{init}` directive).
// See docs/performance.md.
//
// usage: TZ=UTC node bench.mjs [files...]   (env: WARM=3 RUNS=20 PLAIN=1)
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import mermaid from '@mermaid-js/mermaid-max';

const NOW = Date.UTC(2026, 0, 1);
process.env.TZ ??= 'UTC';
mermaid.initialize({ deterministic: true });
const warm = Number(process.env.WARM ?? 3);
const runs = Number(process.env.RUNS ?? 20);

function unescape(s) {
  return s.replace(/\\(.)/g, (_, c) => (c === 'n' ? '\n' : c === 't' ? '\t' : c));
}

let total = 0;
for (const file of process.argv.slice(2)) {
  const text = readFileSync(file, 'utf8');
  let srcs = file.endsWith('.txt')
    ? text.split('\n').filter((l) => l.startsWith('>>> ')).map((l) => unescape(l.slice(4)))
    : [text];
  if (process.env.PLAIN) srcs = srcs.filter((s) => !s.includes('config:') && !s.includes('%%{'));
  const pass = async () => {
    const t = performance.now();
    for (const src of srcs) {
      try {
        await mermaid.render('d', src, { now: NOW });
      } catch {
        // Rejected sources cost their parse.
      }
    }
    return performance.now() - t;
  };
  for (let i = 0; i < warm; i++) await pass();
  let best = Infinity;
  for (let i = 0; i < runs; i++) best = Math.min(best, await pass());
  total += best;
  console.log(`${basename(file, file.endsWith('.txt') ? '.txt' : '.mmd')}\t${srcs.length}\t${best.toFixed(3)} ms`);
}
console.log(`TOTAL\t${total.toFixed(3)} ms`);
