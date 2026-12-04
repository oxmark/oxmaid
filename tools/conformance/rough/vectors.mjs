// Writes tests/fixtures/rough.json: rough.js 4.6.6 path data for a set of
// shapes and options, to check oxmaid's port (src/rough) against.
// It runs in Chromium, like the Mermaid oracle: V8's Math.sin and Math.cos
// give different last bits in Node.
// Usage (in a folder with roughjs@4.6.6 and playwright installed):
//   node tools/conformance/rough/vectors.mjs > tests/fixtures/rough.json
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const { chromium } = require('playwright')
const bundle = readFileSync(require.resolve('roughjs/bundled/rough.js'), 'utf8')

function vectors() {
  // eslint-disable-next-line no-undef
  const gen = rough.generator()
  const options = [
    { name: 'classic', o: { roughness: 0, fill: '#eee', fillStyle: 'solid', seed: 1, strokeWidth: 1.3, fillWeight: 1.5, hachureGap: 1.5 } },
    { name: 'hand', o: { roughness: 0.7, fill: '#eee', fillStyle: 'hachure', seed: 1, strokeWidth: 1.3, fillWeight: 1.5, hachureGap: 1.5 } },
    { name: 'hand-seed-42', o: { roughness: 0.7, fill: '#eee', fillStyle: 'hachure', seed: 42, strokeWidth: 2, fillWeight: 1.5, hachureGap: 1.5 } },
    { name: 'rough-2', o: { roughness: 2, fill: '#eee', fillStyle: 'hachure', seed: 7, strokeWidth: 1 } },
    { name: 'cross-hatch', o: { roughness: 0.7, fill: '#eee', fillStyle: 'cross-hatch', seed: 3, fillWeight: 2, hachureGap: 6 } },
    { name: 'solid-rough', o: { roughness: 0.7, fill: '#eee', fillStyle: 'solid', seed: 5 } },
    { name: 'no-fill', o: { roughness: 1, seed: 9 } },
    { name: 'single-stroke', o: { roughness: 1, seed: 11, disableMultiStroke: true, fill: '#eee', fillStyle: 'hachure', preserveVertices: true } },
  ]
  const shapes = [
    ['line', [0, 0, 120, 40]],
    ['line', [-30.5, 12.25, 700, 12.25]],
    ['rectangle', [-60, -25, 120, 50]],
    ['rectangle', [0, 0, 340.234375, 84]],
    ['polygon', [[[0, 0], [80, 0], [100, 30], [80, 60], [0, 60]]]],
    ['ellipse', [0, 0, 80, 40]],
    ['circle', [10, 10, 30]],
    ['linearPath', [[[0, 0], [30, 30], [60, 0], [90, 30]]]],
    ['curve', [[[0, 0], [30, 30], [60, 0], [90, 30]]]],
    ['arc', [0, 0, 80, 80, 0, Math.PI / 2, true]],
    ['arc', [0, 0, 60, 40, -Math.PI / 4, Math.PI, false]],
    ['path', ['M0 0 L100 0 L100 50 L0 50 Z']],
    ['path', ['M-40,-20 h80 a10,10 0 0 1 10,10 v20 a10,10 0 0 1 -10,10 h-80 a10,10 0 0 1 -10,-10 v-20 a10,10 0 0 1 10,-10 Z']],
    ['path', ['M10 10 C 20 20, 40 20, 50 10 S 80 0, 90 10 Q 100 30 120 10 T 150 10']],
    ['path', ['M0,0 L50,0 L25,40 Z M60,0 L110,0 L85,40 Z']],
  ]
  const out = []
  for (const { name, o } of options) {
    for (const [shape, args] of shapes) {
      const recorded = JSON.parse(JSON.stringify(args))
      const d = gen[shape](...JSON.parse(JSON.stringify(args)), { ...o })
      out.push({
        options: name,
        shape,
        args: recorded,
        sets: d.sets.map((s) => ({ type: s.type, d: gen.opsToPath(s) })),
      })
    }
  }
  return out
}

const browser = await chromium.launch()
const page = await browser.newPage()
await page.addScriptTag({ content: bundle })
console.log(JSON.stringify(await page.evaluate(vectors)))
await browser.close()
