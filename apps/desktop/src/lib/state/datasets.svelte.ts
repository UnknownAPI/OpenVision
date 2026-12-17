// The dataset open beside the document, and batches run over it
// (docs/datasets.md). The backend owns the manifest: every change is one
// `DatasetEdit`, saved as it is made, and answered with the whole view.
// Expected classifications (ground truth) and batch results (predictions)
// are kept apart: a result never changes what a sample is expected to be.

import type { BatchProgress } from '$lib/bindings/BatchProgress';
import type { Preview } from '$lib/backend/preview';
import type { BatchReport } from '$lib/bindings/BatchReport';
import type { DatasetEdit } from '$lib/bindings/DatasetEdit';
import type { DatasetView } from '$lib/bindings/DatasetView';
import type { Expected } from '$lib/bindings/Expected';
import type { Outcome } from '$lib/bindings/Outcome';
import type { Sample } from '$lib/bindings/Sample';
import type { SampleId } from '$lib/bindings/SampleId';
import type { SampleResult } from '$lib/bindings/SampleResult';
import type { Type } from '$lib/bindings/Type';
import type { AppModel } from './app.svelte';

function typeId(type: Type): string | null {
  return typeof type === 'string' ? type : 'type' in type ? type.type : null;
}

export class DatasetModel {
  readonly #app: AppModel;
  view = $state.raw<DatasetView | null>(null);
  /** The sample shown in the editor: its file is the document's run input. */
  selected = $state<SampleId | null>(null);
  /** The `core.string` workflow input samples are given to (`null`: the only or `image`-named one). */
  input = $state<string | null>(null);
  /** The `core.bool` output that accepts a part (`null`: the only one). */
  verdict = $state<string | null>(null);
  /** The `core.string` output naming each part's outcome (`null`: one called `outcome` when the dataset defines outcomes). */
  outcome = $state<string | null>(null);
  /** Text, tag or expectation the list is narrowed to. */
  text = $state('');
  tag = $state<string | null>(null);
  expected = $state<Expected | null>(null);
  /** What the batch said of them. */
  said = $state<'wrong' | Outcome | null>(null);
  batchRunning = $state(false);
  /** Somebody asked the batch to stop; the sample in hand ends first. */
  stopping = $state(false);
  progress = $state.raw<BatchProgress | null>(null);
  /** The last batch's report; replaced by the next batch, never stored in the dataset. */
  report = $state.raw<BatchReport | null>(null);

  constructor(app: AppModel) {
    this.#app = app;
  }

  /** Workflow inputs that can take a sample's path. */
  stringInputs = $derived.by(() =>
    Object.entries(this.#app.doc?.workflow.inputs ?? {})
      .filter(([, input]) => input && typeId(input.type) === 'core.string')
      .map(([id]) => id),
  );

  /** Workflow outputs that can be a verdict. */
  boolOutputs = $derived.by(() =>
    Object.entries(this.#app.doc?.workflow.outputs ?? {})
      .filter(([, output]) => output && typeId(output.type) === 'core.bool')
      .map(([id]) => id),
  );

  /** Workflow outputs that can name an outcome. */
  stringOutputs = $derived.by(() =>
    Object.entries(this.#app.doc?.workflow.outputs ?? {})
      .filter(([, output]) => output && typeId(output.type) === 'core.string')
      .map(([id]) => id),
  );

  /** The dataset's outcome definitions in their order. */
  outcomes = $derived.by(() => [...(this.view?.dataset.outcomes ?? [])].sort((a, b) => a.order - b.order));

  /**
   * The output a batch classifies by: the chosen one, else (when the
   * dataset defines outcomes) one called `outcome`; `null`: by verdict.
   */
  outcomeOutput = $derived.by(() => {
    const outputs = this.stringOutputs;
    if (this.outcome === '') return null;
    if (this.outcome && outputs.includes(this.outcome)) return this.outcome;
    return this.outcomes.length > 0 && outputs.includes('outcome') ? 'outcome' : null;
  });

  /** The input samples go to: the chosen one, else the only one, else one named like an image. */
  target = $derived.by(() => {
    const inputs = this.stringInputs;
    if (this.input && inputs.includes(this.input)) return this.input;
    if (inputs.length === 1) return inputs[0] ?? null;
    return inputs.find((id) => id.includes('image')) ?? null;
  });

  /** The verdict a batch uses: the chosen one, else the only boolean output. */
  verdictOutput = $derived.by(() => {
    const outputs = this.boolOutputs;
    if (this.verdict && outputs.includes(this.verdict)) return this.verdict;
    return outputs.length === 1 ? (outputs[0] ?? null) : null;
  });

  tags = $derived.by(() => [...new Set((this.view?.dataset.samples ?? []).flatMap((s) => s.tags ?? []))].sort());

  /** The samples the list shows, in dataset order. */
  samples = $derived.by(() => {
    const text = this.text.trim().toLowerCase();
    return (this.view?.dataset.samples ?? []).filter(
      (s) =>
        (!this.tag || (s.tags ?? []).includes(this.tag)) &&
        (!this.expected || (s.expected ?? 'unknown') === this.expected) &&
        (!this.said || (this.said === 'wrong' ? this.results.get(s.id)?.agrees === false : this.results.get(s.id)?.outcome === this.said)) &&
        (!text || s.name.toLowerCase().includes(text) || s.path.toLowerCase().includes(text)),
    );
  });

  /** Results of the last batch, or of the batch in progress, by sample. */
  results = $derived.by(() => {
    const map = new Map<SampleId, SampleResult>();
    for (const result of this.progress?.results ?? this.report?.results ?? []) map.set(result.sample, result);
    return map;
  });

  missing = $derived(new Set(this.view?.check.missing ?? []));
  changed = $derived(new Set(this.view?.check.changed ?? []));

  async create(): Promise<void> {
    const backend = this.#app.backend;
    const path = await backend.pickDatasetPath(true);
    if (!path) return;
    const name = (path.split(/[\\/]/).pop() ?? 'dataset').replace(/\.ovdata\.json$|\.json$/, '');
    await this.#app.attempt(async () => this.#show(await backend.newDataset(path, name)));
  }

  async open(path?: string): Promise<void> {
    const backend = this.#app.backend;
    const chosen = path ?? (await backend.pickDatasetPath(false));
    if (!chosen) return;
    await this.#app.attempt(async () => this.#show(await backend.openDataset(chosen)));
  }

  /** Shows the dataset the backend has open already (one given at start). */
  async load(): Promise<void> {
    const view = await this.#app.backend.getDataset();
    if (view) this.#show(view);
  }

  async close(): Promise<void> {
    await this.#app.attempt(async () => {
      await this.#app.backend.closeDataset();
      this.#show(null);
    });
  }

  async importFolder(): Promise<void> {
    const folder = await this.#app.backend.pickFolder();
    if (folder) await this.edit({ op: 'import_folder', folder });
  }

  /** Thumbnails by sample and file version, loaded once (`SampleThumbnail.svelte`). */
  #thumbnails = new Map<string, Promise<Preview>>();

  /** The thumbnail of a sample; `key` names the file version it shows. */
  thumbnail(key: string, sample: SampleId, maxDimension: number): Promise<Preview> {
    let found = this.#thumbnails.get(key);
    if (!found) {
      found = this.#app.backend.fetchThumbnail(sample, maxDimension);
      // A failure is not kept: the file may be readable later.
      found.catch(() => this.#thumbnails.delete(key));
      if (this.#thumbnails.size > 2000) this.#thumbnails.clear();
      this.#thumbnails.set(key, found);
    }
    return found;
  }

  async importFiles(): Promise<void> {
    const files = await this.#app.backend.pickImageFiles();
    if (files && files.length > 0) await this.edit({ op: 'import_files', files });
  }

  setExpected(sample: SampleId, expected: Expected): Promise<boolean> {
    return this.edit({ op: 'set_expected', sample, expected });
  }

  setExpectedOutcome(sample: SampleId, outcome: string | null): Promise<boolean> {
    return this.edit(outcome === null ? { op: 'set_expected_outcome', sample } : { op: 'set_expected_outcome', sample, outcome });
  }

  toggleTag(sample: Sample, tag: string): Promise<boolean> {
    const present = !(sample.tags ?? []).includes(tag);
    return this.edit({ op: 'set_tag', sample: sample.id, tag, present });
  }

  async remove(samples: SampleId[]): Promise<void> {
    if (samples.length === 0) return;
    const ok = await this.#app.backend.confirm(
      `Remove ${samples.length === 1 ? 'this sample' : `${samples.length} samples`} from the dataset? The image files are not deleted.`,
      { action: 'Remove', danger: true },
    );
    if (!ok) return;
    if ((await this.edit({ op: 'remove', samples })) && this.selected && samples.includes(this.selected)) this.selected = null;
  }

  async edit(edit: DatasetEdit): Promise<boolean> {
    return this.#app.attempt(async () => {
      this.view = await this.#app.backend.editDataset(edit);
    });
  }

  /**
   * Shows a sample in the editor: its file becomes the document's run
   * input and the workflow runs, as any change of a run input would.
   */
  async select(sample: SampleId): Promise<void> {
    const file = this.view?.files[sample];
    const input = this.target;
    if (!file) return;
    if (!input) {
      this.#app.notice = 'This workflow has no image path input. Add an input of type String and connect it to the path of Load Image.';
      return;
    }
    this.selected = sample;
    await this.#app.updateLayout({ op: 'set_run_input', id: input, value: file });
    if (this.#app.doc?.valid) await this.#app.runWorkflow();
  }

  /** The next (`step` 1) or previous (-1) sample of the list, from the selected one. */
  async step(step: number): Promise<void> {
    const list = this.samples;
    if (list.length === 0) return;
    const at = list.findIndex((s) => s.id === this.selected);
    const to = at < 0 ? 0 : Math.min(list.length - 1, Math.max(0, at + step));
    const next = list[to];
    if (next && to !== at) await this.select(next.id);
  }

  /** Runs the workflow over the listed samples. */
  async runBatch(): Promise<void> {
    const input = this.target;
    if (this.batchRunning || !this.view || !input) return;
    // Those that are listed now: what a batch says changes the list.
    const samples = this.samples.length === this.view.dataset.samples.length ? [] : this.samples.map((s) => s.id);
    this.batchRunning = true;
    this.progress = { total: this.samples.length, results: [] };
    const poll = setInterval(() => {
      void this.#app.backend.batchProgress().then(
        (progress) => {
          if (this.batchRunning && progress) this.progress = progress;
        },
        () => undefined,
      );
    }, 250);
    await this.#app.attempt(async () => {
      const outcome = this.outcomeOutput;
      this.report = await this.#app.backend.runBatch(
        outcome === null ? { input, verdict: this.verdictOutput, samples } : { input, verdict: null, outcome, samples },
      );
    });
    clearInterval(poll);
    this.batchRunning = false;
    this.stopping = false;
    this.progress = null;
  }

  async cancelBatch(): Promise<void> {
    this.stopping = this.batchRunning;
    await this.#app.backend.cancelBatch();
  }

  #show(view: DatasetView | null): void {
    this.view = view;
    this.selected = null;
    this.report = null;
    this.text = '';
    this.tag = null;
    this.expected = null;
    this.said = null;
  }
}
