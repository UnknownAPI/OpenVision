<script lang="ts">
  // Writes samples for other programs, and training data with a contract
  // that says exactly what is in it. Nothing is trained here.
  import { Select } from '$lib/components/ui/select';
  import type { Exported } from '$lib/bindings/data/Exported';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { Prepared } from '$lib/bindings/data/Prepared';
  import type { Purpose } from '$lib/bindings/data/Purpose';
  import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import Parameters from './Parameters.svelte';
  import { titled } from './show';

  let { data }: { data: DataModel } = $props();
  const overview = $derived(data.overview!);
  const formats = $derived(data.contributions.filter((c) => c.format?.exports));
  const PURPOSES: Purpose[] = ['evaluation', 'training', 'tuning', 'threshold_selection', 'reference_preparation'];
  const TASKS: TrainingTask[] = ['classification', 'detection', 'rotated_detection', 'semantic_segmentation', 'instance_segmentation', 'keypoints', 'text', 'anomaly'];

  let format = $state('openvision.format.coco');
  let parameters = $state.raw<Record<string, FieldValue>>({});
  let images = $state(true);
  let unconfirmed = $state(false);
  let purpose = $state<Purpose>('evaluation');
  let exported = $state.raw<Exported | null>(null);
  const contribution = $derived(formats.find((f) => f.id === format));

  async function write(): Promise<void> {
    const target = await data.api.pickTarget(`${overview.header.name || 'dataset'}-${data.version ?? 'draft'}`);
    if (target === null) return;
    exported = await data.long('Writing', { op: 'export', format, target, query: data.query as Loose<typeof data.query>, parameters, images, unconfirmed, purpose, ...(data.version ? { version: data.version } : {}) });
  }

  let task = $state<TrainingTask>('classification');
  let prepared = $state.raw<Prepared | null>(null);
  const of = (partition: string) => ({ condition: { is: 'partition' as const, partition } });
  let train = $state('train');
  let validation = $state('validation');
  async function prepare(): Promise<void> {
    const target = await data.api.pickTarget(`${overview.header.name || 'dataset'}-${task}`);
    if (target === null || data.version === null) return;
    prepared = await data.long('Preparing', {
      op: 'prepare_training',
      task,
      version: data.version,
      target,
      training: of(train),
      ...(validation ? { validation: of(validation) } : {}),
      test: overview.header.partitions.filter((p) => p.role === 'test').map((p) => p.id),
    });
  }
</script>

<div class="flex max-w-3xl flex-col gap-3" data-testid="setup-export-view">
  <Section title="Export samples" summary="{data.total} samples match the current filter">
    <label class="ov-row"><span>Format</span><Select bind:value={format} data-testid="export-format">{#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}</Select></label>
    {#if contribution}<p class="ov-text py-1 text-muted-foreground">{contribution.description}</p><Parameters fields={contribution.parameters} values={parameters} onchange={(id, v) => (parameters = Object.fromEntries(Object.entries({ ...parameters, [id]: v }).filter((e): e is [string, FieldValue] => e[1] !== null)))} />{/if}
    <label class="ov-row" title="Recorded with the partitions that are exported; a locked partition is only exported for evaluation"><span>Purpose</span><Select bind:value={purpose} data-testid="export-purpose">{#each PURPOSES as p (p)}<option value={p}>{titled(p)}</option>{/each}</Select></label>
    <label class="flex items-center gap-1.5 pt-1"><input type="checkbox" bind:checked={images} />Include images</label>
    <label class="flex items-center gap-1.5 pb-1"><input type="checkbox" bind:checked={unconfirmed} />Include unconfirmed annotations</label>
    <Button class="self-start" size="xs" disabled={data.busy !== null || data.total === 0} onclick={write} data-testid="export-do">Export to new folder…</Button>
    {#if exported}
      <div data-testid="export-report">
        <p>{exported.samples} samples with {exported.annotations} annotations in {exported.files} files: {exported.target}</p>
        {#if exported.losses.length > 0}<p>Not representable in this format:</p><ul class="max-h-40 overflow-y-auto border p-1 rounded-md">{#each exported.losses as l, i (i)}<li class="ov-text"><span class="font-mono text-muted-foreground">{l.place}</span> {l.message}</li>{/each}</ul>{/if}
      </div>
    {/if}
  </Section>
  <Section title="Export training data" summary={data.version ?? ''} note="Files for an external training program, with a manifest of the frozen version, class indices and partitions. Locked partitions are listed but never exported.">
    {#if data.version === null}<p class="text-warning" data-testid="training-needs-version">Select a frozen version first.</p>{/if}
      <label class="ov-row"><span>Task</span><Select bind:value={task} data-testid="training-task">{#each TASKS as t (t)}<option value={t}>{titled(t)}</option>{/each}</Select></label>
      <label class="ov-row"><span>Training</span><Select bind:value={train}>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</Select></label>
      <label class="ov-row"><span>Validation</span><Select bind:value={validation}><option value="">None</option>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</Select></label>
    <Button class="mt-1 self-start" size="xs" disabled={data.version === null || data.busy !== null} onclick={prepare} data-testid="training-do">Export to new folder…</Button>
    {#if prepared}
      {@const c = prepared.contract}
      <div data-testid="training-report">
        <p>{c.training.samples} training samples{c.validation ? `, ${c.validation.samples} validation samples` : ''}, {c.classes.length} classes, written as {c.written_as}: {prepared.export.target}</p>
        {#each c.warnings as w, i (i)}<p>{w}</p>{/each}
      </div>
    {/if}
  </Section>
</div>
