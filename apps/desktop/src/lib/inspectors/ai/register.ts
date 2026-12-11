// The inspectors of the AI extension's result types (ADR 0059), registered
// through the public list-inspector registry exactly as an extension
// package would: keyed by the item type ids `openvision.ai` registers, no
// node is named. A build without the AI extension never shows them (no
// value of these types exists).
import { listInspectors } from '$lib/extensibility/registry';
import AnomalyRegions from './AnomalyRegions.svelte';
import ClassAreas from './ClassAreas.svelte';
import ClassScores from './ClassScores.svelte';
import Detections from './Detections.svelte';
import Instances from './Instances.svelte';
import Keypoints from './Keypoints.svelte';
import OcrCharacters from './OcrCharacters.svelte';

export function registerAiInspectors(): void {
  listInspectors.register('ai.class_score', ClassScores);
  listInspectors.register('ai.detection', Detections);
  listInspectors.register('ai.instance', Instances);
  listInspectors.register('ai.keypoint', Keypoints);
  listInspectors.register('ai.class_area', ClassAreas);
  listInspectors.register('ai.ocr_character', OcrCharacters);
  listInspectors.register('ai.anomaly_region', AnomalyRegions);
}
