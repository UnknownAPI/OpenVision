// The project the concepts organise: what exists in the repository for this
// example, and in what state. Where a number was not computed, none is shown.
import { samples } from './runs.svelte';
export type Kind = 'workflow' | 'data' | 'model' | 'calibration' | 'study' | 'experiment' | 'picture';
export interface Thing { id: string; kind: Kind; name: string; says: string }
export const things: Thing[] = [
  { id: 'inspection', kind: 'workflow', name: 'Industrial inspection', says: '35 nodes' },
  { id: 'component', kind: 'workflow', name: 'Component inspection', says: '7 nodes, 6 functions' },
  { id: 'segment', kind: 'workflow', name: 'Segment and measure', says: '20 nodes' },
  { id: 'parts', kind: 'data', name: 'Parts', says: `${samples.length} pictures` },
  { id: 'seg', kind: 'model', name: 'Part segmentation', says: 'ONNX, not released' },
  { id: 'bench', kind: 'calibration', name: 'Bench', says: 'Camera and plane' },
  { id: 'study', kind: 'study', name: 'Outcomes on Parts', says: `${samples.length} of ${samples.length} pictures` },
  { id: 'tune', kind: 'experiment', name: 'Surface tolerance', says: 'Not taken over' },
];
export const KINDS: { kind: Kind; name: string }[] = [
  { kind: 'workflow', name: 'Workflows' }, { kind: 'data', name: 'Datasets' }, { kind: 'model', name: 'Models' },
  { kind: 'calibration', name: 'Calibrations' }, { kind: 'study', name: 'Studies' }, { kind: 'experiment', name: 'Experiments' },
];
