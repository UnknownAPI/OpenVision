// The real backend: Tauri commands, the native dialog plugin and the
// `ovimage` URI scheme for binary image previews.

import type { Leaving } from '$lib/shell/confirm.svelte';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { confirming } from '$lib/shell/confirm.svelte';
import type { Conversion } from '$lib/bindings/Conversion';
import type { Reach } from '$lib/bindings/Reach';
import type { WireEnd } from '$lib/bindings/WireEnd';
import type { NodeId } from '$lib/bindings/NodeId';
import type { Position } from '$lib/bindings/Position';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import type { ImageRelation } from '$lib/bindings/ImageRelation';
import type { CalibrationQuery } from '$lib/bindings/CalibrationQuery';
import type { Assumption } from '$lib/bindings/Assumption';
import type { Carry } from '$lib/bindings/Carry';
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import type { Measurement } from '$lib/bindings/Measurement';
import type { BatchProgress } from '$lib/bindings/BatchProgress';
import type { BatchReport } from '$lib/bindings/BatchReport';
import type { Catalog } from '$lib/bindings/Catalog';
import type { DatasetView } from '$lib/bindings/DatasetView';
import type { DiskStatus } from '$lib/bindings/DiskStatus';
import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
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
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { WatchView } from '$lib/bindings/WatchView';
import type { ExpressionAnswer } from '$lib/bindings/ExpressionAnswer';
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
import type { CalibrationComparison } from '$lib/bindings/CalibrationComparison';
import type { Method } from '$lib/bindings/Method';
import type { PlaneMeasurement } from '$lib/bindings/PlaneMeasurement';
import type { SavedCalibration } from '$lib/bindings/SavedCalibration';
import type { StudioView } from '$lib/bindings/StudioView';
import type { TransformedPoint } from '$lib/bindings/TransformedPoint';
import { decodePreview, decodeRegion, type RegionRequest } from './preview';
import type { DataApi, ShownSample } from './data';
import type { ShownView, StudioApi, TaskDone } from './studio';
import type { AssistantApi } from './assistant';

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

async function ask<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toBackendError(error);
  }
}

const WORKFLOW_FILTER = [{ name: 'OpenVision workflow', extensions: ['json'] }];
const DATASET_FILTER = [{ name: 'OpenVision dataset', extensions: ['json'] }];

/** The bytes of an image request; `path` is below the `ovimage` scheme. */
async function pixels(path: string, query: string): Promise<ArrayBuffer> {
  // `convertFileSrc` yields the platform's form of a custom-scheme URL
  // (http://ovimage.localhost/… on Windows, ovimage://localhost/… elsewhere)
  // and encodes a slash, so a path with one is added after it.
  const [first, ...rest] = path.split('/');
  const base = [convertFileSrc(first!, 'ovimage'), ...rest].join('/');
  const response = await fetch(query ? `${base}?${query}` : base, { cache: 'no-store' });
  if (!response.ok) {
    throw toBackendError({
      kind: response.status === 404 ? 'stale_image' : 'image_request',
      message: (await response.text()) || `image request failed (${response.status})`,
      diagnostics: [],
    });
  }
  return response.arrayBuffer();
}

const regionQuery = (r: RegionRequest) => `x=${r.x}&y=${r.y}&w=${r.width}&h=${r.height}&level=${r.level}`;
/** How many pictures the window asked the dataset views for (`data_show`'s `turn`). */
let shownTurn = 0;

// Tauri takes the arguments of a command in camel case.
const assistant: AssistantApi = {
  settings: () => ask('assistant_settings'),
  configure: (settings, key, forgetKey) => ask('assistant_configure', { settings, key, forgetKey }),
  models: () => ask('assistant_models'),
  start: (root, mode, conversation) => ask('assistant_start', { root, mode, conversation }),
  attach: (document) => ask('assistant_attach', { document }),
  send: (text, card, images) => ask('assistant_send', { text, card, images }),
  progress: (after) => ask('assistant_progress', { after }),
  proceed: () => ask('assistant_proceed'),
  cancel: () => ask('assistant_cancel'),
  state: () => ask('assistant_state'),
  accept: (proposal) => ask('assistant_accept', { proposal }),
  try: (proposal) => ask('assistant_try', { proposal }),
  policy: (root) => ask('assistant_policy', { root }),
  setPolicy: (root, remoteForbidden) => ask('assistant_set_policy', { root, remoteForbidden }),
  reject: (proposal) => ask('assistant_reject', { proposal }),
  decide: (request, grant) => ask('assistant_decide', { request, grant }),
  consent: (kinds) => ask('assistant_consent', { kinds }),
  mode: (mode) => ask('assistant_mode', { mode }),
  rename: (title) => ask('assistant_rename', { title }),
  conversations: (root) => ask('assistant_conversations', { root }),
  conversation: (root, id) => ask('assistant_conversation', { root, id }),
  deleteConversation: (root, id) => ask('assistant_delete_conversation', { root, id }),
  exportConversation: (root, id) => ask('assistant_export', { root, id }),
  renameConversation: (root, id, title) => ask('assistant_rename_conversation', { root, id, title }),
  async exportTo(root, id, suggested) {
    const answer = await scripted<string>();
    const path = answer !== undefined ? answer : await save({ filters: [{ name: 'Markdown', extensions: ['md'] }], defaultPath: suggested });
    if (path === null) return null;
    await ask('assistant_export_to', { root, id, path });
    return path;
  },
};

const studio: StudioApi = {
  methods: () => ask<Method[]>('studio_methods'),
  state: () => ask<StudioView | null>('studio_state'),
  open: (path) => ask<StudioView>('studio_open', { path }),
  close: () => ask<void>('studio_close'),
  edit: (commands, expected) => ask<StudioView>('studio_edit', { commands, expected }),
  undo: () => ask<StudioView>('studio_undo'),
  redo: () => ask<StudioView>('studio_redo'),
  run: (task) => ask<TaskDone>('studio_run', { task }),
  progress: () => ask<[number, number] | null>('studio_progress'),
  cancel: () => ask<void>('studio_cancel'),
  show: (view, what) => ask<ShownView>('studio_show', { view, what }),
  plots: () => ask<Plot[]>('studio_plots'),
  measure: (request) => ask<PlaneMeasurement>('studio_measure', { request }),
  transform: (points) => ask<TransformedPoint[]>('studio_transform', { points }),
  save: (path, overwrite) => ask<StudioView>('studio_save', { path, overwrite }),
  saveTarget: (path, overwrite) => ask<void>('studio_save_target', { path, overwrite }),
  saveCalibration: (path, about, overwrite) => ask<[SavedCalibration, StudioView]>('studio_save_calibration', { path, about, overwrite }),
  compare: (first, second) => ask<CalibrationComparison>('calibration_compare', { first, second }),
  mark: (path, status, note) => ask<SavedCalibration>('calibration_mark', { path, status, note }),
  check: (path, image) => ask<string[]>('calibration_check', { path, image }),
  fetchPreview: async (handle, max) => decodePreview(await pixels(`studio/${handle}`, `max=${max}`)),
  fetchRegion: async (handle, region) => decodeRegion(await pixels(`studio/${handle}`, regionQuery(region))),
};

const data: DataApi = {
  author: () => ask<string>('data_author'),
  ask: (path, version, request, by, task = null) => ask('data_ask', { path, version, request, by, task }),
  train: (path, request, by, task = null) => ask('train_ask', { path, request, by, task }),
  optimize: (path, request, by, task = null) => ask('optimize_ask', { path, request, by, task }),
  progress: (task) => ask<[number, number] | null>('data_progress', { task }),
  cancel: (task) => ask<void>('data_cancel', { task }),
  find: (folder) => ask('data_find', { folder }),
  close: (path) => ask<void>('data_close', { path }),
  thumbnail: (path, version, sample, side) => ask<ArrayBuffer>('data_thumbnail', { path, version, sample, side }),
  // The order of asking: a view keeps the picture asked for last, whichever answer ends last.
  show: (path, version, of, hidden, pane) => ask<ShownSample>('data_show', { path, version, of, hidden, pane, turn: ++shownTurn }),
  fetchPreview: async (handle, max) => decodePreview(await pixels(`data/${handle}`, `max=${max}`)),
  fetchRegion: async (handle, region) => decodeRegion(await pixels(`data/${handle}`, regionQuery(region))),
  async pickFile(name, extensions) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    const selected = await open({ multiple: false, directory: false, filters: extensions.length > 0 ? [{ name, extensions }] : [] });
    return typeof selected === 'string' ? selected : null;
  },
  async pickTarget(suggested) {
    const answer = await scripted<string>();
    if (answer !== undefined) return answer;
    return save({ defaultPath: suggested });
  },
};

/** The backend as the document `document` has it; without one, as the window has it. */
function backendOf(document: number | null): Backend {
  const call = <T>(command: string, args?: Record<string, unknown>) => ask<T>(command, document === null ? args : { ...args, document });
  return {
    studio,
    assistant,
    data,
    documents: {
      list: () => call<number[]>('open_documents'),
      add: () => call<number>('add_document'),
      of: (path) => call<number | null>('document_of', { path }),
      close: (id) => call<boolean>('close_document', { id }),
      openExperiment: (file) => call<number>('open_experiment_copy', { file }),
      at: backendOf,
    },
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
    applyEditsMoving: (commands, expectedRevision, subgraph, moves) => call<DocumentState>('apply_edits_moving', { commands, expectedRevision, subgraph, moves }),
    insertionOffer: (command) => call<InsertionOffer>('insertion_offer', { command }),
    documentChanges: (other) => call<DocumentChanges>('document_changes', { with: other }),
    followers: (subgraph, node) => call<NodeTypeId[]>('followers', { subgraph, node }),
    wireEnds: (subgraph, node, port, direction) => call<WireEnd[]>('wire_ends', { subgraph, node, port, direction }),
    conversions: (subgraph, from, to) => call<Conversion[]>('conversions', { subgraph, from, to }),
    reach: (subgraph, node) => call<Reach>('reach', { subgraph, node }),
    arrangement: (subgraph, sizes) => call<Record<NodeId, Position>>('arrangement', { subgraph, sizes }),
    connectionCandidates: (subgraph, node, port, direction) =>
      call<PortRef[]>('connection_candidates', { subgraph, node, port, direction }),
    checkExpression: (subgraph, target, text) => call<ExpressionCheck>('check_expression', { subgraph, target, text }),
    literalOverlays: (type, literal, placement = null) => call<Overlay[]>('literal_overlays', { ty: type, literal, placement }),
    placeOverlays: (overlays, placement) => call<Overlay[]>('place_overlays', { overlays, placement }),
    moveHandle: (type, literal, handle, x, y, placement = null) =>
      call<Literal>('move_handle', { ty: type, literal, handle, x, y, placement }),
    moveShape: (type, literal, from, to, placement = null) => call<Literal>('move_shape', { ty: type, literal, from, to, placement }),
    removeHandle: (type, literal, handle) => call<Literal>('remove_handle', { ty: type, literal, handle }),
    createGeometry: (type, frame, points, placement = null) =>
      call<Literal>('create_geometry', { ty: type, frame, points, placement }),
    placementsFor: (image, frame) => call<PlacementCandidate[]>('placements_for', { image, frame }),
    imageHistogram: (image, region) => call<Histogram>('image_histogram', { image, region }),
    imageProfile: (image, from, to) => call<Profile>('image_profile', { image, from, to }),
    relateImages: (a, b, through) => call<ImageRelation>('relate_images', { a, b, through: through ?? null }),
    imageCalibration: (image) => call<CalibrationQuery>('image_calibration', { image }),
    sampleValues: (image, x, y) => call<number[] | null>('sample_values', { image, x, y }),
    shapeValues: (image, shape) => call<ShapeValue[]>('shape_values', { image, shape }),
    placeShape: (subgraph, node, port, shape, from, assume) => call<Carry>('place_shape', { subgraph, node, port, shape, from, assume }),
    measureImage: (image, shape, unit, through = null) => call<Measurement>('measure_image', { image, shape, unit, through }),
    pinImage: (image, label) => call<PinnedImage>('pin_image', { image, label }),
    unpinImage: (image) => call<void>('unpin_image', { image }),
    pinnedImages: () => call<PinnedImage[]>('pinned_images'),
    copyNodes: (subgraph, nodes) => call<Fragment>('copy_nodes', { subgraph, nodes }),
    pasteCommands: (subgraph, fragment, offset) => call<EditCommand[]>('paste_commands', { subgraph, fragment, offset }),
    undo: () => call<DocumentState>('undo'),
    redo: () => call<DocumentState>('redo'),
    updateLayout: (update) => call<DocumentState>('update_layout', { update }),
    runWorkflow: (reuse = false) => call<RunView>('run_workflow', { reuse }),
    cancelRun: () => call<void>('cancel_run'),
    runProgress: () => call<RunProgressView | null>('run_progress'),
    debugWorkflow: (settings, runTo = null) => call<RunView>('debug_workflow', { settings, runTo }),
    setDebugSettings: (settings) => call<void>('debug_settings', { settings }),
    debugEvaluate: (text) => call<WatchView | null>('debug_evaluate', { text }),
    preview: (request) => call<PreviewView>('preview', { request }),
    cancelPreview: () => call<void>('cancel_preview'),
    applyPatch: (patch) => call<DocumentState>('apply_patch', { patch }),
    profileWorkflow: () => call('profile_workflow'),
    demonstrate: (id, value) => call('demonstrate', { id, value }),
    fetchLearning: async (handle, max) => decodePreview(await pixels(`learning/${handle}`, `max=${max}`)),
    stepsReached: (id, shown) => call('steps_reached', { id, shown }),
    beginExample: (id, fresh) => call('begin_example', { id, fresh }),
    windowTasks: () => call('window_tasks'),
    cancelWindowTask: (task) => call('window_task_cancel', { task }),
    setAside: (name, to) => call('set_aside', { name, to }),
    documentExperiment: () => call<string | null>('document_experiment'),
    keepExperimentCopy: () => call<DocumentState>('keep_experiment_copy'),
    evaluateExpression: (text) => call<ExpressionAnswer>('evaluate_expression', { text }),
    recordWorkflow: (to) => call('record_workflow', { to }),
    workbench: (request) => call('workbench_ask', { request }),
    debugState: () => call<PauseView | null>('debug_state'),
    debugCommand: (command) => call<boolean>('debug_command', { command }),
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

    fetchPreview: async (handle, maxDimension) => decodePreview(await pixels(String(handle), maxDimension ? `max=${maxDimension}` : '')),
    fetchRegion: async (handle, region) => decodeRegion(await pixels(String(handle), regionQuery(region))),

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
      const response = await fetch(`${base}?max=${maxDimension}&document=${document ?? 0}`, { cache: 'no-store' });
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
    confirm: (message, sure) => confirming.ask(message, sure),
    onLeaving: (ask) => void listen<Leaving>('leaving', async ({ payload }) => call('answer_leaving', { close: await ask(payload).catch(() => false) })),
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
}

export const tauriBackend: Backend = backendOf(null);
