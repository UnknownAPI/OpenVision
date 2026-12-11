#!/usr/bin/env node
// Converts ONNX TensorProto files (the `test_data_set_*/*.pb` reference
// pairs of the ONNX Model Zoo) to NumPy `.npy` files that OpenVision reads.
// Development tool: `node pb2npy.mjs file.pb [...]` writes `file.npy` beside
// each and prints name, element type and shape.
import { readFileSync, writeFileSync } from 'node:fs';

const TYPES = { 1: ['<f4', 4], 2: ['|u1', 1], 3: ['|i1', 1], 6: ['<i4', 4], 7: ['<i8', 8], 11: ['<f8', 8] };

function varint(b, at) {
  let v = 0n, shift = 0n;
  for (;;) {
    const byte = b[at.i++];
    v |= BigInt(byte & 0x7f) << shift;
    if (byte < 0x80) return v;
    shift += 7n;
  }
}

export function readTensorProto(b) {
  const at = { i: 0 };
  const dims = [];
  let type = 0, name = '', raw = null;
  const floats = [], int64s = [], int32s = [];
  while (at.i < b.length) {
    const key = Number(varint(b, at));
    const field = key >> 3, wire = key & 7;
    if (wire === 0) {
      const v = varint(b, at);
      if (field === 1) dims.push(Number(v));
      else if (field === 2) type = Number(v);
      else if (field === 5) int32s.push(Number(BigInt.asIntN(32, v)));
      else if (field === 7) int64s.push(BigInt.asIntN(64, v));
    } else if (wire === 2) {
      const len = Number(varint(b, at));
      const body = b.subarray(at.i, at.i + len);
      at.i += len;
      if (field === 1) { const s = { i: 0 }; while (s.i < body.length) dims.push(Number(varint(body, s))); }
      else if (field === 8) name = new TextDecoder().decode(body);
      else if (field === 9) raw = Buffer.from(body);
      else if (field === 4) for (let k = 0; k < body.length; k += 4) floats.push(body.readFloatLE(k));
      else if (field === 5) { const s = { i: 0 }; while (s.i < body.length) int32s.push(Number(BigInt.asIntN(32, varint(body, s)))); }
      else if (field === 7) { const s = { i: 0 }; while (s.i < body.length) int64s.push(BigInt.asIntN(64, varint(body, s))); }
    } else if (wire === 5) { if (field === 4) floats.push(b.readFloatLE(at.i)); at.i += 4; }
    else if (wire === 1) at.i += 8;
    else throw new Error(`wire type ${wire}`);
  }
  if (!TYPES[type]) throw new Error(`element type ${type} not handled`);
  const [, size] = TYPES[type];
  const count = dims.reduce((a, d) => a * d, 1);
  if (!raw) {
    raw = Buffer.alloc(count * size);
    if (type === 1) floats.forEach((v, k) => raw.writeFloatLE(v, 4 * k));
    else if (type === 7) int64s.forEach((v, k) => raw.writeBigInt64LE(v, 8 * k));
    else if (type === 6 || type === 2 || type === 3) int32s.forEach((v, k) => (size === 1 ? raw.writeInt8(((v + 128) % 256) - 128, k) : raw.writeInt32LE(v, 4 * k)));
  }
  if (raw.length !== count * size) throw new Error(`${raw.length} bytes for shape [${dims}] of type ${type}`);
  return { name, type, dims, raw };
}

export function npy({ type, dims, raw }) {
  const descr = TYPES[type][0];
  let header = `{'descr': '${descr}', 'fortran_order': False, 'shape': (${dims.join(', ')}${dims.length === 1 ? ',' : ''}), }`;
  const pad = 64 - ((10 + header.length + 1) % 64);
  header += ' '.repeat(pad % 64) + '\n';
  const h = Buffer.alloc(10);
  h.write('\x93NUMPY', 0, 'latin1');
  h[6] = 1; h[7] = 0;
  h.writeUInt16LE(header.length, 8);
  return Buffer.concat([h, Buffer.from(header, 'latin1'), raw]);
}

if (import.meta.url === `file://${process.argv[1].replace(/\\/g, '/')}` || process.argv[1]?.endsWith('pb2npy.mjs')) {
  for (const file of process.argv.slice(2)) {
    const t = readTensorProto(readFileSync(file));
    writeFileSync(file.replace(/\.pb$/, '.npy'), npy(t));
    console.log(`${file}: ${t.name || '(no name)'} type ${t.type} [${t.dims.join(', ')}]`);
  }
}
