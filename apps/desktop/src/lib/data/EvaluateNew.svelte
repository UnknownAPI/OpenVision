<script lang="ts">
  // Says what a study is about. Nothing here can give a workflow what it
  // is compared with: the service refuses it.
  import { untrack } from 'svelte';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { Gate } from '$lib/bindings/data/Gate';
  import type { Level } from '$lib/bindings/data/Level';
  import type { Predictions } from '$lib/bindings/data/Predictions';
  import type { StudyDefinition } from '$lib/bindings/data/StudyDefinition';
  import type { UseReport } from '$lib/bindings/data/UseReport';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import Parameters from './Parameters.svelte';
  import { field, parseField, withValue } from './show';
  import WorkflowForm from './WorkflowForm.svelte';

  let { data, types, done }: { data: DataModel; types: TypeMap; done: () => void } = $props();
  const overview = $derived(data.overview!);
  const choice = $derived(data.evaluate.choice);
  const transformations = $derived(data.contributions.filter((c) => c.kind === 'transformation'));

  let name = $state('');
  let objective = $state('');
  // The one that led here, or the newest.
  let version = $state(untrack(() => data.evaluate.about ?? data.overview?.versions.at(-1)?.id ?? ''));
  let partition = $state('');
  let from = $state<'workflow' | 'file'>('workflow');
  let file = $state<string | null>(null);
  // Readings besides annotations.
  let score = $state('');
  let decision = $state('');
  let values = $state('');
  let seconds = $state('');
  // What counts as found.
  let overlap = $state(0.5);
  let resamples = $state(2000);
  let confidence = $state(95);
  // One condition changed step by step.
  let transformation = $state('');
  let parameters = $state.raw<Record<string, FieldValue>>({});
  let varied = $state('');
  let steps = $state('');
  let seed = $state(1);
  const changed = $derived(transformations.find((t) => t.id === transformation));

  type Draft = { metric: string; minimum: string; maximum: string; fewest: number; interval: boolean };
  let gates = $state<Draft[]>([]);
  const METRICS = [
    ['acceptance.false_acceptance', 'defective parts accepted'],
    ['acceptance.false_rejection', 'good parts rejected'],
    ['acceptance.defect_recall', 'defective parts found'],
    ['objects.recall', 'things found'],
    ['objects.precision', 'found things that are there'],
  ];

  let use = $state.raw<UseReport | null>(null);
  $effect(() => {
    const [v, p] = [version, partition];
    use = null;
    if (v) void data.ask({ op: 'may_use', purpose: 'evaluation', query: where(p) }, v).then((r) => (use = r)).catch(() => {});
  });
  const where = (p: string) => (p ? { condition: { is: 'partition' as const, partition: p } } : {});

  /** `output` or `output.field`. */
  const reading = (text: string) => {
    const [output = '', ...value] = text.trim().split('.');
    return { output, ...(value.length ? { value: value.join('.') } : {}) };
  };
  const numeric = (text: string) => (text.trim() === '' || !Number.isFinite(Number(text)) ? undefined : Number(text));

  function levels(): Loose<Level>[] {
    const parameter = changed?.parameters.find((p) => p.id === varied);
    if (!changed || !parameter) return [];
    const each = steps.split(',').map((s) => parseField(parameter.kind, s)).filter((v): v is FieldValue => v !== null && v !== undefined);
    return [
      { name: 'as it is', recipe: { steps: [], seed } },
      ...each.map((v) => ({
        name: `${parameter.name} ${field(v)}${parameter.unit ? ` ${parameter.unit}` : ''}`,
        ...(typeof v === 'number' ? { value: v } : {}),
        recipe: { steps: [{ transformation: changed.id, parameters: { ...parameters, [parameter.id]: v } }], seed },
      })),
    ];
  }
  function definition(): Loose<StudyDefinition> | null {
    let predictions: Loose<Predictions>;
    if (from === 'file') {
      if (!file) return null;
      predictions = { from: 'file', path: file };
    } else {
      if (!choice.use) return null;
      const more = values.split(',').map((v) => v.trim()).filter(Boolean);
      predictions = {
        from: 'workflow',
        path: choice.use.path,
        setup: choice.use.setup as Loose<Extract<Predictions, { from: 'workflow' }>['setup']>,
        outputs: choice.rules as Loose<Extract<Predictions, { from: 'workflow' }>['outputs']>,
        read: {
          ...(score.trim() ? { score: reading(score) } : {}),
          ...(decision.trim() ? { decision: reading(decision) } : {}),
          ...(more.length ? { values: Object.fromEntries(more.map((v) => [v.replaceAll('.', '_'), reading(v)])) } : {}),
        },
        ...(numeric(seconds) === undefined ? {} : { time_limit: numeric(seconds)! }),
      };
    }
    return {
      name: name.trim(),
      objective: objective.trim(),
      version,
      query: where(partition),
      predictions,
      levels: levels(),
      options: { objects: { minimum_overlap: overlap }, confidence: { level: confidence / 100, resamples, seed } },
      gates: gates
        .filter((g) => numeric(g.minimum) !== undefined || numeric(g.maximum) !== undefined)
        .map((g): Loose<Gate> => ({ metric: g.metric, minimum: numeric(g.minimum), maximum: numeric(g.maximum), fewest: g.fewest, basis: g.interval ? 'interval' : 'estimate' })),
    };
  }
  async function start(): Promise<void> {
    const d = definition();
    if (d && (await data.evaluate.create(d))) done();
  }
  const ready = $derived(name.trim() !== '' && version !== '' && (from === 'file' ? file !== null : choice.ready && (choice.rules.length > 0 || score.trim() !== '' || decision.trim() !== '')));
</script>

<form
  class="flex max-w-4xl flex-col gap-3 p-4"
  onsubmit={(e) => {
    e.preventDefault();
    void start();
  }}
  data-testid="study-form"
>
  <label class="flex items-center gap-2"><span class="w-32 shrink-0">Name</span><input class="ov-select flex-1" bind:value={name} data-testid="study-name" /></label>
  <label class="flex items-center gap-2"><span class="w-32 shrink-0">What it should show</span><input class="ov-select flex-1" bind:value={objective} /></label>
  <div class="flex items-center gap-2">
    <span class="w-32 shrink-0">On</span>
    <select class="ov-select" bind:value={version} aria-label="Version" data-testid="study-version">
      <option value="">a frozen version…</option>
      {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id}>{v.id} · {v.message}</option>{/each}
    </select>
    <select class="ov-select" bind:value={partition} aria-label="Partition" data-testid="study-partition">
      <option value="">all samples</option>
      {#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}
    </select>
    {#if use}<span class="text-muted-foreground">{use.samples} samples</span>{/if}
  </div>
  {#each use?.warnings ?? [] as w, i (i)}<p class="text-warning">{w}</p>{/each}

  <fieldset class="flex flex-col gap-2 ov-part">
    <legend class="px-1 font-semibold">What is evaluated</legend>
    <select class="ov-select self-start" bind:value={from} aria-label="Where the predictions come from"><option value="workflow">a workflow</option><option value="file">a file with predictions</option></select>
    {#if from === 'file'}
      <div class="flex items-center gap-2">
        <Button size="xs" variant="outline" onclick={async () => (file = (await data.api.pickFile('Predictions', ['jsonl', 'json'])) ?? file)}>Choose…</Button><span class="truncate">{file ?? ''}</span>
      </div>
    {:else}
      <WorkflowForm {data} {choice} {types} />
      <div class="grid gap-2 md:grid-cols-2">
        <label class="flex items-center gap-2" title="One number per image: higher is more likely defective"><span class="w-28 shrink-0">Score</span><input class="ov-select flex-1 font-mono" bind:value={score} placeholder="output or output.field" data-testid="study-score" /></label>
        <label class="flex items-center gap-2" title="A text or yes/no that says what happens to the part"><span class="w-28 shrink-0">Decision</span><input class="ov-select flex-1 font-mono" bind:value={decision} placeholder="output or output.field" data-testid="study-decision" /></label>
        <label class="flex items-center gap-2"><span class="w-28 shrink-0">Also read</span><input class="ov-select flex-1 font-mono" bind:value={values} placeholder="outputs, with commas" /></label>
        <label class="flex items-center gap-2"><span class="w-28 shrink-0">A run takes at most</span><input class="ov-select w-16" bind:value={seconds} /> s</label>
      </div>
    {/if}
  </fieldset>

  <details class="ov-part">
    <summary class="cursor-pointer font-semibold">What counts as right</summary>
    <div class="mt-2 flex flex-wrap items-center gap-3">
      <label>A thing is found from an overlap of <input type="number" min="0.05" max="1" step="any" class="ov-select w-16" bind:value={overlap} /></label>
      <label>intervals of <input type="number" min="50" max="99.9" step="any" class="ov-select w-16" bind:value={confidence} /> %</label>
      <label>from <input type="number" min="0" step="100" class="ov-select w-20" bind:value={resamples} /> resamples</label>
    </div>
  </details>

  <details class="ov-part" data-testid="study-conditions">
    <summary class="cursor-pointer font-semibold">Under changed conditions</summary>
    <p class="my-2 text-muted-foreground">Every image is tried as it is and changed step by step. Changed images are no further samples.</p>
    <div class="flex flex-col gap-2">
      <select class="ov-select self-start" bind:value={transformation} onchange={() => ((parameters = {}), (varied = ''))} aria-label="What is changed" data-testid="study-transformation">
        <option value="">nothing</option>
        {#each transformations as t (t.id)}<option value={t.id}>{t.title}</option>{/each}
      </select>
      {#if changed}
        <p class="text-muted-foreground">{changed.description}</p>
        <div class="flex items-center gap-2">
          <select class="ov-select" bind:value={varied} aria-label="What is varied" data-testid="study-varied"><option value="">varied…</option>{#each changed.parameters as p (p.id)}<option value={p.id}>{p.name}{p.unit ? ` [${p.unit}]` : ''}</option>{/each}</select>
          <input class="ov-select flex-1" bind:value={steps} placeholder="values, with commas" aria-label="Values" data-testid="study-steps" />
          <label>seed <input type="number" class="ov-select w-16" bind:value={seed} /></label>
        </div>
        <div class="max-w-md"><Parameters fields={changed.parameters.filter((p) => p.id !== varied)} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} /></div>
      {/if}
    </div>
  </details>

  <fieldset class="flex flex-col gap-2 ov-part">
    <legend class="px-1 font-semibold">What must hold</legend>
    <p class="text-muted-foreground">Passing this is evidence on these samples. It releases nothing for production.</p>
    {#each gates as g, i (i)}
      <div class="flex flex-wrap items-center gap-2">
        <input class="ov-select w-56 font-mono" list="study-metrics" bind:value={g.metric} aria-label="Metric" data-testid="gate-metric" />
        <input class="ov-select w-16" bind:value={g.minimum} placeholder="at least" aria-label="At least" data-testid="gate-minimum" />
        <input class="ov-select w-16" bind:value={g.maximum} placeholder="at most" aria-label="At most" data-testid="gate-maximum" />
        <label>from <input type="number" min="1" class="ov-select w-14" bind:value={g.fewest} /> parts</label>
        <label class="flex items-center gap-1"><input type="checkbox" bind:checked={g.interval} />the whole interval must</label>
        <Button size="xs" variant="ghost" onclick={() => (gates = gates.filter((_, j) => j !== i))}>Remove</Button>
      </div>
    {/each}
    <datalist id="study-metrics">{#each METRICS as [id, title] (id)}<option value={id}>{title}</option>{/each}</datalist>
    <Button class="self-start" size="xs" variant="outline" onclick={() => (gates = [...gates, { metric: METRICS[0]![0]!, minimum: '', maximum: '', fewest: 30, interval: false }])} data-testid="gate-add">Add a requirement</Button>
  </fieldset>
  <Button class="self-start" size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="study-start">Evaluate</Button>
</form>
