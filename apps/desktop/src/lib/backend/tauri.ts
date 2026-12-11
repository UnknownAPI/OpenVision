// The real backend: Tauri commands, the native dialog plugin and the
// `ovimage` URI scheme for binary image previews.

import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { ask, open, save } from '@tauri-apps/plugin-dialog';
import type { ImageRelation } from '$lib/bindings/ImageRelation';
import type { CalibrationQuery } from '$lib/bindings/CalibrationQuery';
import type { Measurement } from '$lib/bindings/Measurement';
import type { BatchProgress } from '$lib/bindings/BatchProgress';
import type { BatchReport } from '$lib/bindings/BatchReport';
import type { Catalog } from '$lib/bindings/Catalog';
import type { DatasetView } from '$lib/bindings/DatasetView';
import type { DiskStatus } from '$lib/bindings/DiskStatus';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Fragment } from '$lib/bindings/Fragment';
import type { Histogram } from '$lib/bindings/Histogram';
import type { PinnedImage } from '$lib/bindings/PinnedImage';
import type { Literal } from '$lib/bindings/Literal';
import type { Overlay } from '$lib/bindings/Overlay';
import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';
import type { PortRef } from '$lib/bindings/PortRef';
import type { Profile } from '$lib/bindings/Profile';
import type { RunProgressView } from '$lib/bindings/RunProgressView';
import type { PauseView } from '$lib/bindings/PauseView';
import type { RunView } from '$lib/bindings/RunView';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { ResourceReference } from '$lib/bindings/ResourceReference';
import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import type { Plot } from '$lib/bindings/Plot';
import type { FeatureMap } from '$lib/bindings/FeatureMap';
import type { TensorWindow } from '$lib/bindings/TensorWindow';
import { toBackendError, type Backend } from './api';
import { decodePreview, decodeRegion } from './preview';

/**
 * A scripted answer to a file dialog (debug builds started by an
 * end-to-end scenario only; `e2e_dialog_answer` in the shell), or
 * `undefined` to show the real dialog.
 */
async function scripted<T>(): Promise<T | null | undefined> {
  const answer = await invoke<{ answer: T | null } | null>('e2e_dialog_answer').catch(() => null);
  return answer ? answer.answer : undefined;
}

const IMAGE_FILTER = [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'bmp', 'tif', 'tiff', 'pgm', 'ppm', 'pnm', 'webp'] }];

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toBackendError(error);
  }
}

const WORKFLOW_FILTER = [{ name: 'OpenVision workflow', extensions: ['json'] }];
const DATASET_FILTER = [{ name: 'OpenVision dataset', extensions: ['json'] }];

export const tauriBackend: Backend = {
  getCatalog: () => call<Catalog>('get_catalog'),
  getDocument: () => call<DocumentState>('get_document'),
  newDocument: () => call<DocumentState>('new_document'),
  openDocument: (path) => call<DocumentState>('open_document', { path }),
  newFromTemplate: (template, target) => call<DocumentState>('new_from_template', { template, target }),
  saveDocument: (path, overwrite = false) => call<DocumentState>('save_document', { path, overwrite }),
  diskStatus: () => call<DiskStatus>('disk_status'),
  reloadDocument: () => call<DocumentState>('reload_document'),
  applyEdit: (command, expectedRevision) => call<DocumentState>('apply_edit', { command, expectedRevision }),
  applyEdits: (commands, expectedRevision) => call<DocumentState>('apply_edits', { commands, expectedRevision }),
  connectionCandidates: (subgraph, node, port, direction) =>
    call<PortRef[]>('connection_candidates', { subgraph, node, port, direction }),
  checkExpression: (subgraph, target, text) => call<ExpressionCheck>('check_expression', { subgraph, target, text }),
  literalOverlays: (type, literal, placement = null) => call<Overlay[]>('literal_overlays', { ty: type, literal, placement }),
  placeOverlays: (overlays, placement) => call<Overlay[]>('place_overlays', { overlays, placement }),
  moveHandle: (type, literal, handle, x, y, placement = null) =>
    call<Literal>('move_handle', { ty: type, literal, handle, x, y, placement }),
  createGeometry: (type, frame, points, placement = null) =>
    call<Literal>('create_geometry', { ty: type, frame, points, placement }),
  placementsFor: (image, frame) => call<PlacementCandidate[]>('placements_for', { image, frame }),
  imageHistogram: (image, region) => call<Histogram>('image_histogram', { image, region }),
  imageProfile: (image, from, to) => call<Profile>('image_profile', { image, from, to }),
  relateImages: (a, b, through) => call<ImageRelation>('relate_images', { a, b, through: through ?? null }),
  imageCalibration: (image) => call<CalibrationQuery>('image_calibration', { image }),
  sampleValues: (image, x, y) => call<number[] | null>('sample_values', { image, x, y }),
  measureImage: (image, shape, unit) => call<Measurement>('measure_image', { image, shape, unit }),
  pinImage: (image, label) => call<PinnedImage>('pin_image', { image, label }),
  unpinImage: (image) => call<void>('unpin_image', { image }),
  pinnedImages: () => call<PinnedImage[]>('pinned_images'),
  copyNodes: (subgraph, nodes) => call<Fragment>('copy_nodes', { subgraph, nodes }),
  pasteCommands: (subgraph, fragment, offset) => call<EditCommand[]>('paste_commands', { subgraph, fragment, offset }),
  undo: () => call<DocumentState>('undo'),
  redo: () => call<DocumentState>('redo'),
  updateLayout: (update) => call<DocumentState>('update_layout', { update }),
  runWorkflow: () => call<RunView>('run_workflow'),
  cancelRun: () => call<void>('cancel_run'),
  runProgress: () => call<RunProgressView | null>('run_progress'),
  debugWorkflow: (breakpoints, pauseAtStart, runTo = null) => call<RunView>('debug_workflow', { breakpoints, pauseAtStart, runTo }),
  debugState: () => call<PauseView | null>('debug_state'),
  debugCommand: (command) => call<boolean>('debug_command', { command }),
  setBreakpoints: (breakpoints) => call<void>('set_breakpoints', { breakpoints }),
  debugRunTo: (target) => call<boolean>('debug_run_to', { target }),
  getLastRun: () => call<RunView | null>('get_last_run'),
  testInterface: () => call<boolean>('test_interface'),
  newDataset: (path, name) => call<DatasetView>('new_dataset', { path, name }),
  openDataset: (path) => call<DatasetView>('open_dataset', { path }),
  closeDataset: () => call<void>('close_dataset'),
  getDataset: () => call<DatasetView | null>('get_dataset'),
  editDataset: (edit) => call<DatasetView>('edit_dataset', { edit }),
  runBatch: (request) => call<BatchReport>('run_batch', { request }),
  batchProgress: () => call<BatchProgress | null>('batch_progress'),
  cancelBatch: () => call<void>('cancel_batch'),

  async fetchPreview(handle, maxDimension) {
    // `convertFileSrc` yields the platform's form of a custom-scheme URL
    // (http://ovimage.localhost/… on Windows, ovimage://localhost/… elsewhere).
    const base = convertFileSrc(String(handle), 'ovimage');
    const url = maxDimension ? `${base}?max=${maxDimension}` : base;
    const response = await fetch(url, { cache: 'no-store' });
    if (!response.ok) {
      throw toBackendError({
        kind: response.status === 404 ? 'stale_image' : 'image_request',
        message: (await response.text()) || `image request failed (${response.status})`,
        diagnostics: [],
      });
    }
    return decodePreview(await response.arrayBuffer());
  },

  async fetchRegion(handle, region) {
    const base = convertFileSrc(String(handle), 'ovimage');
    const query = `x=${region.x}&y=${region.y}&w=${region.width}&h=${region.height}&level=${region.level}`;
    const response = await fetch(`${base}?${query}`, { cache: 'no-store' });
    if (!response.ok) {
      throw toBackendError({
        kind: response.status === 404 ? 'stale_image' : 'image_request',
        message: (await response.text()) || `image request failed (${response.status})`,
        diagnostics: [],
      });
    }
    return decodeRegion(await response.arrayBuffer());
  },

  async pickOpenPath() {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    const selected = await open({ multiple: false, directory: false, filters: WORKFLOW_FILTER });
    return typeof selected === 'string' ? selected : null;
  },
  async pickDatasetPath(create) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    if (create) return save({ filters: DATASET_FILTER, defaultPath: 'parts.ovdata.json' });
    const selected = await open({ multiple: false, directory: false, filters: DATASET_FILTER });
    return typeof selected === 'string' ? selected : null;
  },
  async pickFolder() {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    const selected = await open({ multiple: false, directory: true });
    return typeof selected === 'string' ? selected : null;
  },
  async pickImageFiles() {
    const answer = await scripted<string[]>();
    if (answer !== undefined) return answer;
    const selected = await open({ multiple: true, directory: false, filters: IMAGE_FILTER });
    return Array.isArray(selected) && selected.length > 0 ? selected : null;
  },
  async fetchThumbnail(sample, maxDimension) {
    // `convertFileSrc` encodes a slash in its path: add the id after it.
    const base = `${convertFileSrc('sample', 'ovimage')}/${encodeURIComponent(sample)}`;
    const response = await fetch(`${base}?max=${maxDimension}`, { cache: 'no-store' });
    if (!response.ok) {
      throw toBackendError({ kind: 'image_request', message: (await response.text()) || `thumbnail request failed (${response.status})`, diagnostics: [] });
    }
    return decodePreview(await response.arrayBuffer());
  },
  async pickSavePath(suggested) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    return save({ filters: WORKFLOW_FILTER, defaultPath: suggested ?? 'workflow.ovflow.json' });
  },
  confirm: (message) => ask(message, { title: 'OpenVision Studio', kind: 'warning' }),
  exportOutput: (node, port, path, overwrite) => call<ResourceInfo>('export_output', { node, port, path, overwrite }),
  outputPlot: (node, port, index) => call<Plot>('output_plot', { node, port, index }),
  tensorWindow: (node, port, index, offset, limit) => call<TensorWindow>('tensor_window', { node, port, index, offset, limit }),
  tensorFeatureMap: (node, port, index, maxSide) => call<FeatureMap>('tensor_feature_map', { node, port, index, maxSide }),
  inspectResource: (path) => call<ResourceInfo>('inspect_resource', { path }),
  referenceResource: (path) => call<ResourceReference>('reference_resource', { path }),
  previewResource: (format, source, options) => call<ResourceSummary>('preview_resource', { format, source, options }),
  createResource: (source, options, path, overwrite) => call<ResourceInfo>('create_resource', { source, options, path, overwrite }),
  createStarter: (resource, to, overwrite) => call<string>('create_starter', { resource, to, overwrite }),
  resourceUses: () => call<ResourceUse[]>('resource_uses'),
  replaceResource: (subgraph, node, path) => call<ResourceReference>('replace_resource', { subgraph, node, path }),
  async pickSourcePath(suffixes) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    const extensions = [...new Set(suffixes.map((s) => s.split('.').filter(Boolean).pop() ?? ''))].filter(Boolean);
    const filters = extensions.length > 0 ? [{ name: 'Source files', extensions }] : [];
    const selected = await open({ multiple: false, directory: false, filters });
    return typeof selected === 'string' ? selected : null;
  },
  async pickResourceSavePath(suggested, suffix) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    // The dialog filters by the last extension; the full suffix is checked by the backend.
    const extension = suffix.split('.').filter(Boolean).pop() ?? 'json';
    return save({ filters: [{ name: `*${suffix}`, extensions: [extension] }], defaultPath: suggested });
  },
  async pickResourcePath(suffixes) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    const extensions = [...new Set(suffixes.map((s) => s.split('.').filter(Boolean).pop() ?? 'json'))];
    const selected = await open({ multiple: false, directory: false, filters: [{ name: 'Saved resources', extensions }] });
    return typeof selected === 'string' ? selected : null;
  },
};
