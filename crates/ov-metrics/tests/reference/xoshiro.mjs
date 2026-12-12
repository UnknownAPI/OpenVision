// xoshiro256** after the description of D. Blackman and S. Vigna, with
// BigInt and the state 1, 2, 3, 4, and SplitMix64 from the seed 1234567.
// Run: node xoshiro.mjs
const mask = (1n << 64n) - 1n;
const rotate = (x, k) => ((x << k) | (x >> (64n - k))) & mask;
let [a, b, c, d] = [1n, 2n, 3n, 4n];
for (let i = 0; i < 5; i++) {
  console.log(`                ${(rotate((b * 5n) & mask, 7n) * 9n) & mask},`);
  // The published step, written as one simultaneous assignment.
  const [x, y] = [c ^ a, d ^ b];
  [a, b, c, d] = [a ^ y, b ^ x, x ^ ((b << 17n) & mask), rotate(y, 45n)];
}

let seed = 1234567n;
for (let i = 0; i < 5; i++) {
  seed = (seed + 0x9e3779b97f4a7c15n) & mask;
  let z = ((seed ^ (seed >> 30n)) * 0xbf58476d1ce4e5b9n) & mask;
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & mask;
  console.log(z ^ (z >> 31n));
}
