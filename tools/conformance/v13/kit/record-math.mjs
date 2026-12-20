// Records Node's Math.sin, cos, atan and atan2 on random arguments of every magnitude, for
// `src/fdlibm.rs`'s test.
let state = 7;
function rand() {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const arg = () => {
  const r = rand();
  if (r < 0.5) return (rand() * 2 - 1) * 8;
  if (r < 0.8) return (rand() * 2 - 1) * 10 ** (rand() * 8);
  if (r < 0.95) return (rand() * 2 - 1) * 10 ** (rand() * 300);
  return (rand() * 2 - 1) * 1e-10;
};
const hex = (x) => {
  const b = new DataView(new ArrayBuffer(8));
  b.setFloat64(0, x);
  return b.getBigUint64(0).toString(16);
};
const n = Number(process.argv[2] ?? 2000);
const extra = [0, -0, 1, -1, Math.PI, Math.PI / 2, -Math.PI / 2, 1e300, Infinity, -Infinity, NaN];
for (let i = 0; i < n + extra.length; i++) {
  const x = i < extra.length ? extra[i] : arg();
  const y = i < extra.length ? extra[(i + 3) % extra.length] : arg();
  console.log([x, y, Math.sin(x), Math.cos(x), Math.atan(x), Math.atan2(y, x)].map(hex).join(' '));
}
