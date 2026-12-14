// What OpenVision computed for the pictures of the example (`record.mjs`).
import recorded from './recorded.json';
import type { GNode } from './graph.svelte';
import type { Told } from './NodeFace.svelte';

export interface P { x: number; y: number }
interface Box { center: P; width: number; height: number; angle?: number }
export interface Outputs {
  outcome: 'good' | 'bad' | 'to_clean' | 'unknown';
  hole: { center: P; radius: number } | null;
  top_edge: { origin: P; direction: P } | null;
  bottom_edge: { origin: P; direction: P } | null;
  screws: { index: number; state: string; value: number; region: Box }[];
  defects: { kind: string; polarity: string; region: { area: number; bounds: Box; centroid: P } }[];
  bead_samples: { position: P; width: number | null; first: P | null; second: P | null; within: boolean; status: string }[];
  slot_samples: { position: P; width: number | null; first: P | null; second: P | null; within: boolean; status: string }[];
  codes: { text: string; points: P[] }[];
  [key: string]: unknown;
}
interface Run { outputs: Outputs; nodes: Record<string, Told>; ms: number }
export const all = recorded as unknown as Record<string, Run>;
export const samples = Object.keys(all);
const files = import.meta.glob('../../../../examples/industrial-inspection/*.pgm', { query: '?url', import: 'default', eager: true }) as Record<string, string>;

const pictures = new Map<string, Promise<HTMLCanvasElement>>();
/** The picture itself, read from the PGM file of the example. */
export function picture(sample: string): Promise<HTMLCanvasElement> {
  let held = pictures.get(sample);
  if (!held) {
    held = (async () => {
      const url = files[`../../../../examples/industrial-inspection/${sample}.pgm`]!;
      const bytes = new Uint8Array(await (await fetch(url)).arrayBuffer());
      const [w, h] = new TextDecoder().decode(bytes.subarray(0, 32)).split(/\s+/).slice(1, 3).map(Number) as [number, number];
      const at = bytes.length - w * h;
      const canvas = Object.assign(document.createElement('canvas'), { width: w, height: h });
      const data = new ImageData(w, h);
      for (let i = 0; i < w * h; i++) {
        const v = bytes[at + i]!;
        data.data.set([v, v, v, 255], i * 4);
      }
      canvas.getContext('2d')!.putImageData(data, 0, 0);
      return canvas;
    })();
    pictures.set(sample, held);
  }
  return held;
}

class Runs {
  sample = $state('scratched');
  ran = $state(true);
  running = $state(false);
  current = $derived(all[this.sample]!);
  of = (id: string): Told | null => (this.ran ? (this.current.nodes[id] ?? null) : null);
  valuesOf(n: GNode): Record<string, string> {
    if (!this.ran) return {};
    const o = this.current.outputs;
    const published: Record<string, unknown> = { outcome: o.outcome, hole_ok: o.hole_ok, height_ok: o.height_ok, slot_ok: o.slot_ok, bead_ok: o.bead_ok, screws_ok: o.screws_ok, scratch_free: o.scratch_free, clean: o.clean, hole_diameter: o.hole_diameter, plate_height: o.plate_height, serial: o.serial, check_digit: o.check_digit_ok, screws_absent: o.screws_absent };
    const v = published[n.id];
    if (v === undefined || v === null) return {};
    const out = n.def.outputs[0]?.id ?? 'result';
    return { [out]: typeof v === 'number' ? String(Math.round(v * 100) / 100) : String(v) };
  }
  /** Shows the recorded run of another picture. */
  async show(sample: string) {
    this.sample = sample;
  }
}
export const runs = new Runs();
export const OUTCOMES = { good: ['Good', 'good'], bad: ['Bad', 'bad'], to_clean: ['To clean', 'warn'], unknown: ['Unknown', 'quiet'] } as const;
export const nameOf = (s: string) => s.replaceAll('_', ' ').replace(/^./, (c) => c.toUpperCase());
