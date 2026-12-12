// Limits for proportions without any special function: the exact interval
// by bisection on sums of binomial probabilities, the Wilson interval by
// bisection on the score test it inverts. Run: node proportions.mjs

function bisect(f, low, high) {
  // f(low) < 0 <= f(high)
  for (let i = 0; i < 200; i++) {
    const middle = (low + high) / 2;
    if (f(middle) < 0) low = middle;
    else high = middle;
  }
  return (low + high) / 2;
}

/** P(from <= X <= to) for n trials with probability p. */
function binomial(n, p, from, to) {
  let sum = 0;
  let logChoose = 0;
  for (let k = 0; k <= to; k++) {
    if (k > 0) logChoose += Math.log((n - k + 1) / k);
    if (k >= from) sum += Math.exp(logChoose + k * Math.log(p) + (n - k) * Math.log1p(-p));
  }
  return sum;
}

// Two-sided normal quantiles as tabulated: 0.90, 0.95, 0.99.
const Z = { 0.9: 1.6448536269514722, 0.95: 1.959963984540054, 0.99: 2.5758293035489004 };

for (const [k, n, level] of [[81, 263, 0.95], [15, 148, 0.95], [0, 20, 0.95], [1, 29, 0.95], [1, 29, 0.99], [3, 10, 0.9], [499, 500, 0.95], [0, 20, 0.99]]) {
  const tail = (1 - level) / 2;
  const exact = [
    k === 0 ? 0 : bisect((p) => binomial(n, p, k, n) - tail, 1e-12, k / n),
    k === n ? 1 : bisect((p) => tail - binomial(n, p, 0, k), k / n || 1e-12, 1 - 1e-12),
  ];
  const z = Z[level];
  const score = (p) => Math.abs(k / n - p) / Math.sqrt((p * (1 - p)) / n);
  const wilson = [
    k === 0 ? 0 : bisect((p) => z - score(p), 1e-15, k / n),
    k === n ? 1 : bisect((p) => score(p) - z, k / n || 1e-15, 1 - 1e-15),
  ];
  const show = (v) => v.toPrecision(13);
  console.log(`            (${k}, ${n}, ${level}, [${wilson.map(show)}], [${exact.map(show)}]),`);
}
