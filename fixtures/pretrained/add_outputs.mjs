#!/usr/bin/env node
// Derives a model that also returns intermediate tensors: the ONNX file is
// copied with extra graph outputs (ValueInfoProto with the name and the
// float element type; ONNX Runtime infers the shape). Nodes, weights and
// every other field are kept byte for byte: the derived model computes
// exactly what the published one computes, and exposes more of it.
//
//   node add_outputs.mjs <in.onnx> <out.onnx> <tensor name>...
//
// Used for the pretrained feature extractor of the anomaly verification
// (README.md, "Anomaly detection"). No ONNX library: the protobuf wire
// format is read and written directly (ModelProto.graph = 7,
// GraphProto.output = 12).
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

function varint(b, i) {
  let r = 0n;
  let s = 0n;
  for (;;) {
    const x = b[i++];
    r |= BigInt(x & 0x7f) << s;
    s += 7n;
    if (!(x & 0x80)) return [r, i];
  }
}
function encodeVarint(n) {
  const out = [];
  let v = BigInt(n);
  do {
    let byte = Number(v & 0x7fn);
    v >>= 7n;
    if (v > 0n) byte |= 0x80;
    out.push(byte);
  } while (v > 0n);
  return Buffer.from(out);
}
const field = (number, bytes) => Buffer.concat([encodeVarint((number << 3) | 2), encodeVarint(bytes.length), bytes]);
const intField = (number, value) => Buffer.concat([encodeVarint(number << 3), encodeVarint(value)]);

/** The top-level fields of a message with their byte ranges. */
function split(b) {
  const out = [];
  let i = 0;
  while (i < b.length) {
    const start = i;
    let k;
    [k, i] = varint(b, i);
    const f = Number(k >> 3n);
    const w = Number(k & 7n);
    let data = null;
    if (w === 0) [, i] = varint(b, i);
    else if (w === 2) {
      let l;
      [l, i] = varint(b, i);
      data = b.subarray(i, i + Number(l));
      i += Number(l);
    } else if (w === 5) i += 4;
    else if (w === 1) i += 8;
    else throw new Error(`unsupported wire type ${w}`);
    out.push({ f, data, raw: b.subarray(start, i) });
  }
  return out;
}

/** The model with `names` added as graph outputs. */
export function addOutputs(model, names) {
const top = split(model);
const graphField = top.find((x) => x.f === 7);
if (!graphField) throw new Error('no graph in the model');
const graph = split(graphField.data);
const produced = new Set();
for (const node of graph.filter((x) => x.f === 1)) {
  for (const o of split(node.data).filter((x) => x.f === 2)) produced.add(Buffer.from(o.data).toString());
}
const existing = new Set(graph.filter((x) => x.f === 12).map((x) => Buffer.from(split(x.data).find((y) => y.f === 1).data).toString()));
const extra = [];
for (const name of names) {
  if (!produced.has(name)) throw new Error(`no node produces \`${name}\``);
  if (existing.has(name)) continue;
  // ValueInfoProto { name = 1; type = 2 { tensor_type = 1 { elem_type = 1 (FLOAT) } } }
  const type = field(1, intField(1, 1));
  extra.push(field(12, Buffer.concat([field(1, Buffer.from(name)), field(2, type)])));
}
const newGraph = Buffer.concat([graphField.data, ...extra]);
return Buffer.concat(top.map((x) => (x === graphField ? field(7, newGraph) : x.raw)));
}

/**
 * Whether `derived` is `original` with graph outputs added and nothing
 * else changed: every other top-level field byte for byte, the original
 * graph's bytes (nodes, initializers, inputs, outputs) as the prefix of the
 * derived graph, and only GraphProto.output fields after it.
 */
export function onlyOutputsAdded(original, derived) {
  const a = split(original);
  const b = split(derived);
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i].f !== b[i].f) return false;
    if (a[i].f !== 7) {
      if (!a[i].raw.equals(b[i].raw)) return false;
      continue;
    }
    const g = a[i].data;
    const h = b[i].data;
    if (h.length < g.length || !h.subarray(0, g.length).equals(g)) return false;
    if (!split(h.subarray(g.length)).every((x) => x.f === 12)) return false;
  }
  return true;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [input, output, ...names] = process.argv.slice(2);
  if (!input || !output || names.length === 0) {
    console.error('usage: node add_outputs.mjs <in.onnx> <out.onnx> <tensor name>...');
    process.exit(2);
  }
  writeFileSync(output, addOutputs(readFileSync(input), names));
  console.log(`${output}: ${names.join(', ')} added as outputs`);
}
