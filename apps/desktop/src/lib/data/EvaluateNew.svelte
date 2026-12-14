<script lang="ts">
  // Says what a study is about. Nothing here can give a workflow what it
  // is compared with: the service refuses it.
  import X from '@lucide/svelte/icons/x';
  import { Suggest } from '$lib/components/ui/field';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { untrack } from 'svelte';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { Gate } from '$lib/bindings/data/Gate';
  import type { Level } from '$lib/bindings/data/Level';
  import type { Predictions } from '$lib/bindings/data/Predictions';
  import type { StudyDefinition } from '$lib/bindings/data/StudyDefinition';
  import type { UseReport } from '$lib/bindings/data/UseReport';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import { formatType, type TypeMap } from '$lib/types';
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
    ['acceptance.false_acceptance', 'False acceptance rate'],
    ['acceptance.false_rejection', 'False rejection rate'],
    ['acceptance.defect_recall', 'Defect detection rate'],
    ['objects.recall', 'Object recall'],
    ['objects.precision', 'Object precision'],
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
      { name: 'unchanged', recipe: { steps: [], seed } },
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
  /** What a reading can be taken from: the outputs the workflow declares, and their fields. */
  const readings = $derived((choice.face?.outputs ?? []).flatMap((o) => [{ value: o.id, text: formatType(o.type, types) }, ...o.fields.map((f) => ({ value: `${o.id}.${f}`, text: `Field of ${o.id}` }))]));
  const conditions = $derived(Math.max(0, levels().length - 1));
  const criteria = $derived(gates.filter((g) => numeric(g.minimum) !== undefined || numeric(g.maximum) !== undefined).length);
  /** What still has to be said before it can start. */
  const missing = $derived(
    name.trim() === '' ? 'Enter a name' : version === '' ? 'Select a dataset version' : from === 'file' ? (file === null ? 'Choose a prediction file' : '') : !choice.use ? 'Choose a workflow' : !choice.ready ? 'Assign every required workflow input' : choice.rules.length === 0 && score.trim() === '' && decision.trim() === '' ? 'Map an output, or select a score or decision' : '',
  );
  const plan = $derived.by(() => {
    const samples = use?.samples ?? 0;
    const runs = from === 'workflow' && conditions > 0 ? `, ${samples * (conditions + 1)} runs in ${conditions + 1} conditions` : '';
    return `${samples} ${samples === 1 ? 'sample' : 'samples'}${runs}${criteria > 0 ? `, ${criteria} acceptance ${criteria === 1 ? 'criterion' : 'criteria'}` : ''}`;
  });
  const ready = $derived(name.trim() !== '' && version !== '' && (from === 'file' ? file !== null : choice.ready && (choice.rules.length > 0 || score.trim() !== '' || decision.trim() !== '')));
</script>

<form
  class="flex max-w-3xl flex-col gap-3 p-4"
  onsubmit={(e) => {
    e.preventDefault();
    void start();
  }}
  data-testid="study-form"
>
  <div class="flex flex-col gap-1">
    <label class="ov-row"><span>Name</span><input class="ov-field" bind:value={name} placeholder="e.g. Line 2, spring release" data-testid="study-name" /></label>
    <label class="ov-row"><span>Purpose</span><input class="ov-field" bind:value={objective} placeholder="Optional: the question this study answers" /></label>
    <div class="ov-row">
      <span>Dataset</span>
      <div class="flex min-w-0 flex-wrap items-center gap-2">
        <Select bind:value={version} aria-label="Version" data-testid="study-version">
          <option value="">Select a version</option>
          {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id} title={v.message}>{v.id}{v.message ? ` · ${v.message}` : ''}</option>{/each}
        </Select>
        <Select bind:value={partition} aria-label="Partition" data-testid="study-partition">
          <option value="">All samples</option>
          {#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}
        </Select>
        {#if use}<span class="text-muted-foreground">{use.samples} samples</span>{/if}
      </div>
    </div>
    {#each use?.warnings ?? [] as w, i (i)}<p class="ov-text text-warning">{w}</p>{/each}
  </div>

  <Section title="Evaluation subject">
    <div class="ov-pick self-start" role="group" aria-label="Evaluation subject">
      <button type="button" aria-pressed={from === 'workflow'} onclick={() => (from = 'workflow')} data-testid="study-from-workflow">Workflow</button>
      <button type="button" aria-pressed={from === 'file'} title="Predictions computed elsewhere" onclick={() => (from = 'file')} data-testid="study-from-file">Prediction file</button>
    </div>
    {#if from === 'file'}
      <div class="flex items-center gap-2 pt-1">
        <Button size="xs" variant="outline" onclick={async () => (file = (await data.api.pickFile('Predictions', ['jsonl', 'json'])) ?? file)}>Choose file…</Button><span class="truncate text-muted-foreground" title={file}>{file ?? 'No file selected'}</span>
      </div>
    {:else}
      <div class="pt-1"><WorkflowForm {data} {choice} {types} /></div>
      {#if choice.face}
        <label class="ov-row" title="One score per image; higher means more likely defective"><span>Score</span><Suggest class="w-full font-mono" offers={readings} bind:value={score} label="Score" placeholder="None" testid="study-score" /></label>
        <label class="ov-row" title="Text or Boolean that determines the inspection outcome"><span>Decision</span><Suggest class="w-full font-mono" offers={readings} bind:value={decision} label="Decision" placeholder="None" testid="study-decision" /></label>
        <details>
          <summary class="py-1 text-muted-foreground">More options{values.trim() || numeric(seconds) !== undefined ? ' (modified)' : ''}</summary>
          <label class="ov-row"><span>Additional outputs</span><input class="ov-field font-mono" bind:value={values} placeholder="Output names, separated by commas" /></label>
          <div class="ov-row"><span>Timeout per run</span><NumberField optional min={0} unit="s" class="w-28" label="Timeout per run" placeholder="none" value={numeric(seconds) ?? null} onchange={(n) => (seconds = n === null ? '' : String(n))} /></div>
        </details>
      {/if}
    {/if}
  </Section>

  <Section title="Matching and confidence" folds open={false} summary="IoU ≥ {overlap} · {confidence} % confidence">
    <div class="ov-row" title="A predicted object counts as found from this intersection over union"><span>Minimum overlap (IoU)</span><NumberField min={0.05} max={1} step={0.05} class="w-28" label="Minimum overlap" bind:value={overlap} /></div>
    <div class="ov-row"><span>Confidence level</span><NumberField min={50} max={99.9} unit="%" class="w-28" label="Confidence level" bind:value={confidence} /></div>
    <div class="ov-row" title="Resamples of the bootstrap that estimates confidence intervals"><span>Bootstrap resamples</span><NumberField min={0} step={100} class="w-28" label="Bootstrap resamples" bind:value={resamples} /></div>
  </Section>

  <Section title="Robustness" folds open={false} testid="study-conditions" summary={changed ? `${changed.title}: ${conditions} ${conditions === 1 ? 'condition' : 'conditions'}` : 'Not tested'} note="Each image is evaluated unchanged and under each perturbation. Perturbed images are not counted as additional samples.">
    <div class="ov-row">
      <span>Perturbation</span>
      <Select bind:value={transformation} onchange={() => ((parameters = {}), (varied = ''))} aria-label="Perturbation" data-testid="study-transformation">
        <option value="">None</option>
        {#each transformations as t (t.id)}<option value={t.id} title={t.description}>{t.title}</option>{/each}
      </Select>
    </div>
    {#if changed}
      <div class="ov-row">
        <span>Varied parameter</span>
        <Select bind:value={varied} aria-label="Varied parameter" data-testid="study-varied"><option value="">Select a parameter</option>{#each changed.parameters as p (p.id)}<option value={p.id} title={p.description}>{p.name}{p.unit ? ` [${p.unit}]` : ''}</option>{/each}</Select>
      </div>
      <label class="ov-row"><span>Values</span><input class="ov-field" bind:value={steps} placeholder="Separated by commas, e.g. 5, 10, 20" aria-label="Values" data-testid="study-steps" /></label>
      <Parameters fields={changed.parameters.filter((p) => p.id !== varied)} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
      <div class="ov-row" title="The same seed gives the same perturbed images"><span>Random seed</span><NumberField whole class="w-28" label="Random seed" bind:value={seed} /></div>
    {/if}
  </Section>

  <Section title="Acceptance criteria" summary={criteria > 0 ? `${criteria} set` : 'None'} note="Meeting the criteria is evidence for these samples only. It does not approve anything for production.">
    {#each gates as g, i (i)}
      <div class="flex flex-wrap items-center gap-2 rounded-md bg-muted p-2">
        <Suggest class="w-56" offers={METRICS.map(([value = '', text = value]) => ({ value, text }))} bind:value={g.metric} label="Metric" testid="gate-metric" />
        <label class="flex items-center gap-1">≥ <input class="ov-field w-16" bind:value={g.minimum} placeholder="min" aria-label="At least" data-testid="gate-minimum" /></label>
        <label class="flex items-center gap-1">≤ <input class="ov-field w-16" bind:value={g.maximum} placeholder="max" aria-label="At most" data-testid="gate-maximum" /></label>
        <label class="flex items-center gap-1" title="The criterion is not met with fewer independent parts than this">Minimum parts <NumberField min={1} whole class="w-16" label="Minimum parts" bind:value={g.fewest} /></label>
        <label class="flex items-center gap-1.5" title="The confidence interval, not only the estimate, must meet the limit"><input type="checkbox" bind:checked={g.interval} />Entire confidence interval</label>
        <button type="button" class="ov-quiet ml-auto" aria-label="Remove criterion" title="Remove criterion" onclick={() => (gates = gates.filter((_, j) => j !== i))}><X class="size-3.5" /></button>
      </div>
    {/each}
    <Button class="self-start" size="xs" variant="outline" onclick={() => (gates = [...gates, { metric: METRICS[0]![0]!, minimum: '', maximum: '', fewest: 30, interval: false }])} data-testid="gate-add">Add criterion</Button>
  </Section>

  <div class="ov-actions">
    <span class="min-w-0 flex-1 {missing ? 'text-muted-foreground' : ''}" data-testid="study-plan">{missing || plan}</span>
    <Button size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="study-start">Evaluate</Button>
  </div>
</form>
