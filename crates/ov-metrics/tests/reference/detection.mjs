// A second implementation of the COCO and PASCAL VOC evaluation, to check
// src/detection.rs. Written after the published algorithms, with other
// means than the crate: truths are marked as used in a plain loop, and the
// precision at a recall is searched over the whole curve by its definition.
// The objects come from a small linear congruential generator that the Rust
// test repeats. Run: node detection.mjs

let state = 20251212;
const next = () => (state = (state * 48271) % 2147483647);
const below = (n) => next() % n;

const classes = ['bolt', 'nut', 'washer'];
const images = [];
for (let i = 0; i < 40; i++) {
  const truths = [];
  for (let k = below(7); k > 0; k--)
    truths.push({ c: classes[below(3)], x: below(60), y: below(60), w: 10 + below(30), h: 10 + below(30), ignore: below(8) === 0 });
  const predictions = [];
  for (const t of truths)
    for (let k = below(3); k > 0; k--)
      predictions.push({ c: below(10) === 0 ? classes[below(3)] : t.c, score: below(50) / 50, x: t.x + below(7) - 3, y: t.y + below(7) - 3, w: t.w + below(7) - 3, h: t.h + below(7) - 3 });
  for (let k = below(3); k > 0; k--)
    predictions.push({ c: classes[below(3)], score: below(50) / 50, x: below(60), y: below(60), w: 10 + below(30), h: 10 + below(30) });
  images.push({ truths, predictions });
}

const iou = (a, b) => {
  const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
  const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
  if (w <= 0 || h <= 0) return 0;
  return (w * h) / (a.w * a.h + b.w * b.h - w * h);
};

/** Ranked list of [score, found] and the number of objects. */
function rank(c, threshold, limit) {
  const list = [];
  let objects = 0;
  for (const image of images) {
    const truths = image.truths.filter((t) => t.c === c);
    // The evaluation of COCO puts ignored truths last and stops there.
    truths.sort((a, b) => a.ignore - b.ignore);
    objects += truths.filter((t) => !t.ignore).length;
    const used = truths.map(() => false);
    const predictions = image.predictions.filter((p) => p.c === c).sort((a, b) => b.score - a.score).slice(0, limit);
    for (const p of predictions) {
      let best = threshold;
      let match = -1;
      for (let g = 0; g < truths.length; g++) {
        if (used[g] && !truths[g].ignore) continue;
        if (match >= 0 && !truths[match].ignore && truths[g].ignore) break;
        const overlap = iou(p, truths[g]);
        if (overlap < best) continue;
        best = overlap;
        match = g;
      }
      if (match >= 0) used[match] = true;
      if (match >= 0 && truths[match].ignore) continue;
      list.push([p.score, match >= 0]);
    }
  }
  list.sort((a, b) => b[0] - a[0]);
  return [list, objects];
}

function ap([list, objects], recalls) {
  let tp = 0;
  const curve = list.map(([, found], i) => [(tp += found), tp / (i + 1)]);
  // Highest precision among points whose recall is at least r = a/b.
  const at = (a, b) => Math.max(0, ...curve.filter(([t]) => t * b >= a * objects).map((c) => c[1]));
  if (recalls) {
    let sum = 0;
    for (let k = 0; k < recalls; k++) sum += at(k, recalls - 1);
    return sum / recalls;
  }
  // The area: the precision that holds between two object counts.
  let sum = 0;
  for (let k = 1; k <= objects; k++) sum += at(k, objects) / objects;
  return sum;
}

const mean = (v) => v.reduce((a, b) => a + b, 0) / v.length;
const show = (name, v) => console.log(name, v.toPrecision(15));
const over = (threshold, recalls, limit) => mean(classes.map((c) => ap(rank(c, threshold, limit), recalls)));
show('objects', classes.reduce((n, c) => n + rank(c, 0.5)[1], 0));
show('predictions', classes.reduce((n, c) => n + rank(c, 0.5)[0].length, 0));
show('voc2007_11_point at 0.5', over(0.5, 11));
show('voc_all_points at 0.5', over(0.5, 0));
show('coco_101_point at 0.5', over(0.5, 101, 100));
show('coco_101_point at 0.75', over(0.75, 101, 100));
const steps = [...Array(10).keys()].map((k) => (10 + k) / 20);
show('coco mean', mean(steps.map((t) => over(t, 101, 100))));
show('coco mean, one prediction per class', mean(steps.map((t) => over(t, 101, 1))));
