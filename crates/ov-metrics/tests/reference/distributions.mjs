// Distribution functions by numerical integration, to check
// src/statistics/distributions.rs, which uses continued fractions and
// series. The densities are integrated with the double exponential rule,
// which copes with end points where a density is infinite; their constants
// come from the same integration, so no gamma function is used at all.
// Run: node distributions.mjs

/** ∫ f over (a, b): f gets x and its distances to both ends. */
function integrate(f, a, b) {
  const h = 1 / 256;
  const half = (b - a) / 2;
  let sum = 0;
  for (let k = -1700; k <= 1700; k++) {
    const t = k * h;
    const u = (Math.PI / 2) * Math.sinh(t);
    // Distance to the near end, without cancellation.
    const gap = Math.exp(-Math.abs(u)) / Math.cosh(u); // 1 - tanh|u|
    const near = half * gap;
    const weight = ((Math.PI / 2) * Math.cosh(t)) / Math.cosh(u) ** 2;
    if (near === 0 || !(weight > 0)) continue;
    const x = t < 0 ? a + near : b - near;
    const value = f(x, t < 0 ? near : x - a, t < 0 ? b - x : near);
    if (Number.isFinite(value)) sum += weight * value;
  }
  return sum * h * half;
}

/** I_x(a, b), each integral over a piece with its own ends. */
function beta(a, b, x) {
  const peak = a > 1 && b > 1 ? (a - 1) / (a + b - 2) : 0.5;
  const log = (p, q) => (a - 1) * Math.log(p) + (b - 1) * Math.log(q);
  const top = log(peak, 1 - peak);
  // below: pieces starting at 0; above: measured from 1.
  const low = (to) => integrate((v) => Math.exp((a - 1) * Math.log(v) + (b - 1) * Math.log1p(-v) - top), 0, to);
  const high = (to) => integrate((w) => Math.exp((b - 1) * Math.log(w) + (a - 1) * Math.log1p(-w) - top), 0, to);
  // Distances measured from an end are exact only there: split at 1/2.
  const below = x <= 0.5 ? low(x) : low(0.5) + high(0.5) - high(1 - x);
  return below / (low(0.5) + high(0.5));
}

/** P(a, x) of the gamma distribution. */
function gamma(a, x) {
  const top = a > 1 ? (a - 1) * Math.log(a - 1) - (a - 1) : 0;
  const part = (from, to) =>
    integrate((v) => Math.exp((a - 1) * Math.log(v) - v - top), from, to);
  const far = Math.max(60 + 4 * a, x + 60);
  return part(0, x) / (part(0, x) + part(x, far));
}

const normal = (z) =>
  integrate((v) => Math.exp((-v * v) / 2), 0, z) / (2 * integrate((v) => Math.exp((-v * v) / 2), 0, 40)) + 0.5;
const t = (v, n) => 1 - beta(n / 2, 0.5, n / (n + v * v)) / 2;
const f = (v, m, n) => beta(m / 2, n / 2, (m * v) / (n + m * v));

const rows = [];
const row = (call, value) => rows.push(`            (${call}, ${value.toPrecision(15)}),`);
for (const z of [0.5, 1, 1.959964, 3]) row(`normal_cdf(${z}_f64)`, normal(z));
for (const [v, n] of [[0.7, 1], [2, 3], [2.5, 9], [1.2, 33], [4, 120]]) row(`t_cdf(${v}_f64, ${n}.0)`, t(v, n));
for (const [v, n] of [[0.5, 1], [3, 2], [11.07, 5], [24.57, 6], [90, 100]])
  row(`chi_square_cdf(${v}_f64, ${n}.0)`, gamma(n / 2, v / 2));
for (const [v, m, n] of [[0.3, 1, 4], [5.19, 4, 5], [2.45, 5, 40], [1.18046237, 4, 20], [0.434, 18, 60], [1.1, 90, 70]])
  row(`f_cdf(${v}_f64, ${m}.0, ${n}.0)`, f(v, m, n));
for (const [a, b, x] of [[0.1, 0.2, 0.4], [15, 134, 0.1], [300, 200, 0.62]])
  row(`incomplete_beta(${a}_f64, ${b}_f64, ${x})`, beta(a, b, x));
console.log(rows.join('\n'));
