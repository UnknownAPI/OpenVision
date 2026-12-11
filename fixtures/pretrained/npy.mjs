// Reading and writing NumPy `.npy` files (version 1.0, C order) for the
// pretrained verification: f32, f64, u8, i32 and i64 little-endian.
import { readFileSync, writeFileSync } from 'node:fs';

const TYPES = {
  '<f4': Float32Array,
  '<f8': Float64Array,
  '|u1': Uint8Array,
  '<i4': Int32Array,
  '<i8': BigInt64Array,
};

/** `{ descr, shape, data }` of a `.npy` file. */
export function readNpy(path) {
  const b = readFileSync(path);
  if (b.toString('latin1', 0, 6) !== '\x93NUMPY') throw new Error(`${path} is not a .npy file`);
  const major = b[6];
  const len = major === 1 ? b.readUInt16LE(8) : b.readUInt32LE(8);
  const start = major === 1 ? 10 : 12;
  const header = b.toString('latin1', start, start + len);
  const descr = /'descr':\s*'([^']+)'/.exec(header)?.[1];
  if (/'fortran_order':\s*True/.test(header)) throw new Error(`${path}: Fortran order is not read`);
  const shape = (/'shape':\s*\(([^)]*)\)/.exec(header)?.[1] ?? '')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)
    .map(Number);
  const Type = TYPES[descr];
  if (!Type) throw new Error(`${path}: element ${descr} is not read`);
  const offset = start + len;
  const bytes = b.subarray(offset);
  const copy = new Uint8Array(bytes.length);
  copy.set(bytes);
  return { descr, shape, data: new Type(copy.buffer, 0, bytes.length / Type.BYTES_PER_ELEMENT) };
}

/** Writes `data` (a typed array) with `shape` as a `.npy` file. */
export function writeNpy(path, shape, data) {
  const descr = Object.entries(TYPES).find(([, T]) => data instanceof T)?.[0];
  if (!descr) throw new Error('unsupported typed array');
  const dims = shape.length === 1 ? `${shape[0]},` : shape.join(', ');
  let header = `{'descr': '${descr}', 'fortran_order': False, 'shape': (${dims}), }`;
  const pad = 64 - ((10 + header.length + 1) % 64);
  header += ' '.repeat(pad % 64) + '\n';
  const head = Buffer.alloc(10);
  head.write('\x93NUMPY', 0, 'latin1');
  head[6] = 1;
  head[7] = 0;
  head.writeUInt16LE(header.length, 8);
  writeFileSync(path, Buffer.concat([head, Buffer.from(header, 'latin1'), Buffer.from(data.buffer, data.byteOffset, data.byteLength)]));
}

/** Largest absolute difference and its flat index. */
export function maxAbsDiff(a, b) {
  if (a.length !== b.length) throw new Error(`lengths differ: ${a.length} and ${b.length}`);
  let max = 0;
  let at = -1;
  for (let i = 0; i < a.length; i++) {
    const d = Math.abs(Number(a[i]) - Number(b[i]));
    if (d > max) {
      max = d;
      at = i;
    }
  }
  return { max, at };
}

/** Indices of the `k` largest values, largest first. */
export function topK(values, k) {
  return [...values.keys()].sort((i, j) => values[j] - values[i]).slice(0, k);
}
