// The box of a node of the live graph: what its face and whoever carries one
// both go by.
import type { Kind, Port } from './engine';
import { WIDTH, type Density, type Point } from './live.svelte';

export const HEAD = 30;
export const ROW = 22;
export const PW = WIDTH - 12;
export const PH = Math.round(PW * 0.75);
export const HUE = { image: 'oklch(0.66 0.11 250)', int: 'oklch(0.68 0.09 160)', bool: 'oklch(0.7 0.1 75)', blobs: 'oklch(0.66 0.09 310)', class: 'oklch(0.66 0.12 20)' } as const;
/** The output a node shows as its picture. */
export const mainOf = (k: Kind) => k.outputs.find((p) => p.type === 'image') ?? k.outputs.find((p) => p.type === 'blobs');
/** An input that has to read another node: it has no value of its own. */
export const needed = (p: Port) => p.default === undefined && !p.optional;

export interface Shape { height: number; ins: (Port & Point)[]; outs: (Port & Point)[] }
/** How high a new node of a kind is and where its ports are, from its top left corner. */
export function shape(k: Kind, density: Density): Shape {
  if (density === 'names') return { height: HEAD, ins: k.inputs.map((p) => ({ ...p, x: 0, y: HEAD / 2 })), outs: k.outputs.map((p) => ({ ...p, x: WIDTH, y: HEAD / 2 })) };
  const top = HEAD + (density === 'pictures' && mainOf(k) ? PH : 0) + 4;
  return {
    height: top + ROW * (k.inputs.length + k.outputs.length) + 5,
    ins: k.inputs.map((p, i) => ({ ...p, x: 0, y: top + ROW * i + ROW / 2 })),
    outs: k.outputs.map((p, i) => ({ ...p, x: WIDTH, y: top + ROW * (k.inputs.length + i) + ROW / 2 })),
  };
}
