#!/usr/bin/env node
// Development-time model preparation (not used at inspection time):
// lists the tensors of an ONNX model's graph, or writes a copy whose graph
// outputs are replaced by intermediate tensors, turning a published
// classifier into a feature extractor. The weights and every node are
// copied unchanged; only GraphProto.output (field 12) is rewritten.
//
//   node onnx-outputs.mjs list  model.onnx
//   node onnx-outputs.mjs write model.onnx out.onnx tensorA[,tensorB]
//
// Dependency-free protobuf handling, the same wire format the repository's
// ov-onnx proto.rs reads.
import { readFileSync, writeFileSync, existsSync } from "node:fs";

function varint(b, at) {
  let v = 0n, shift = 0n;
  for (;;) {
    const byte = b[at.i++];
    v |= BigInt(byte & 0x7f) << shift;
    if (byte < 0x80) return v;
    shift += 7n;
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

// Top-level fields of a message: [{field, wire, start, end, body}]
function fields(b) {
  const at = { i: 0 };
  const out = [];
  while (at.i < b.length) {
    const start = at.i;
    const key = Number(varint(b, at));
    const field = key >> 3, wire = key & 7;
    let body = null;
    if (wire === 0) varint(b, at);
    else if (wire === 1) at.i += 8;
    else if (wire === 5) at.i += 4;
    else if (wire === 2) {
      const len = Number(varint(b, at));
      body = b.subarray(at.i, at.i + len);
      at.i += len;
    } else throw new Error(`unsupported wire type ${wire}`);
    out.push({ field, wire, start, end: at.i, body });
  }
  return out;
}

const text = (b) => new TextDecoder().decode(b);

function lengthDelimited(field, body) {
  return Buffer.concat([encodeVarint((field << 3) | 2), encodeVarint(body.length), body]);
}

// ValueInfoProto { name = 1; type = 2 { tensor_type = 1 { elem_type = 1 (FLOAT) } } }
function valueInfo(name) {
  const tensorType = Buffer.concat([encodeVarint((1 << 3) | 0), encodeVarint(1)]);
  const type = lengthDelimited(1, tensorType);
  return Buffer.concat([lengthDelimited(1, Buffer.from(name, "utf8")), lengthDelimited(2, type)]);
}

const [command, input, output, names] = process.argv.slice(2);
if (!command || !input) {
  console.error("usage: onnx-outputs.mjs list model.onnx | write model.onnx out.onnx name[,name]");
  process.exit(2);
}
const model = readFileSync(input);
const top = fields(model);
const graphField = top.find((f) => f.field === 7);
if (!graphField) throw new Error("no graph in the model");
const graph = fields(graphField.body);

if (command === "list") {
  for (const f of graph.filter((g) => g.field === 1)) {
    const node = fields(f.body);
    const op = text(node.find((n) => n.field === 4)?.body ?? Buffer.alloc(0));
    const name = text(node.find((n) => n.field === 3)?.body ?? Buffer.alloc(0));
    const outs = node.filter((n) => n.field === 2).map((n) => text(n.body));
    console.log(`${op.padEnd(18)} ${name.padEnd(28)} -> ${outs.join(", ")}`);
  }
  const outs = graph.filter((g) => g.field === 12).map((g) => text(fields(g.body).find((x) => x.field === 1).body));
  console.log(`graph outputs: ${outs.join(", ")}`);
} else if (command === "write") {
  if (!output || !names) throw new Error("write needs an output file and tensor names");
  if (existsSync(output)) throw new Error(`${output} exists; refusing to overwrite`);
  const known = new Set();
  for (const f of graph.filter((g) => g.field === 1)) for (const n of fields(f.body).filter((x) => x.field === 2)) known.add(text(n.body));
  const wanted = names.split(",");
  for (const n of wanted) if (!known.has(n)) throw new Error(`no node produces ${n}`);
  // With --dynamic, the image input's height and width become named
  // dimensions ("height", "width") so the extractor takes any image size;
  // batch and channels keep their values.
  const dynamic = process.argv.includes("--dynamic");
  const initializers = new Set(graph.filter((g) => g.field === 5).map((g) => text(fields(g.body).find((x) => x.field === 8)?.body ?? Buffer.alloc(0))));
  const rewriteInput = (g) => {
    const vi = fields(g.body);
    const name = text(vi.find((x) => x.field === 1).body);
    if (!dynamic || initializers.has(name)) return graphField.body.subarray(g.start, g.end);
    const dims = [
      lengthDelimited(1, Buffer.concat([encodeVarint(1 << 3), encodeVarint(1)])),
      lengthDelimited(1, Buffer.concat([encodeVarint(1 << 3), encodeVarint(3)])),
      lengthDelimited(1, lengthDelimited(2, Buffer.from("height"))),
      lengthDelimited(1, lengthDelimited(2, Buffer.from("width"))),
    ];
    const tensorType = Buffer.concat([encodeVarint(1 << 3), encodeVarint(1), lengthDelimited(2, Buffer.concat(dims))]);
    console.log(`input ${name}: [1, 3, height, width]`);
    return lengthDelimited(11, Buffer.concat([lengthDelimited(1, Buffer.from(name)), lengthDelimited(2, lengthDelimited(1, tensorType))]));
  };
  // Intermediate value_info (field 13) records shapes for the original input size: dropped with --dynamic.
  const kept = graph.filter((g) => g.field !== 12 && !(dynamic && g.field === 13)).map((g) => (g.field === 11 ? rewriteInput(g) : graphField.body.subarray(g.start, g.end)));
  const newGraph = Buffer.concat([...kept, ...wanted.map((n) => lengthDelimited(12, valueInfo(n)))]);
  const parts = top.map((f) => (f === graphField ? lengthDelimited(7, newGraph) : model.subarray(f.start, f.end)));
  writeFileSync(output, Buffer.concat(parts), { flag: "wx" });
  console.log(`wrote ${output} with outputs ${wanted.join(", ")}`);
} else {
  throw new Error(`unknown command ${command}`);
}
