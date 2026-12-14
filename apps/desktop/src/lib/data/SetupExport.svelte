<script lang="ts">
  // Writes samples for other programs, and training data with a contract
  // that says exactly what is in it. Nothing is trained here.
  import type { Exported } from '$lib/bindings/data/Exported';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { Prepared } from '$lib/bindings/data/Prepared';
  import type { Purpose } from '$lib/bindings/data/Purpose';
  import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import Parameters from './Parameters.svelte';
  import { words } from './show';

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

<div class="flex max-w-3xl flex-col gap-4" data-testid="setup-export-view">
  <section class="flex flex-col gap-2 border p-3 rounded-lg">
    <h2 class="font-semibold">Write the {data.total} samples the filter finds</h2>
    <label class="flex items-center gap-2"><span class="w-32">Format</span><select class="ov-select" bind:value={format} data-testid="export-format">{#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}</select></label>
    {#if contribution}<p class="text-muted-foreground">{contribution.description}</p><Parameters fields={contribution.parameters} values={parameters} onchange={(id, v) => (parameters = Object.fromEntries(Object.entries({ ...parameters, [id]: v }).filter((e): e is [string, FieldValue] => e[1] !== null)))} />{/if}
    <label class="flex items-center gap-2"><span class="w-32">It is for</span><select class="ov-select" bind:value={purpose} data-testid="export-purpose">{#each PURPOSES as p (p)}<option value={p}>{words(p)}</option>{/each}</select></label>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={images} />with the images</label>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={unconfirmed} />also what no person confirmed</label>
    <Button class="self-start" size="xs" disabled={data.busy !== null || data.total === 0} onclick={write} data-testid="export-do">Write to a new folder…</Button>
    {#if exported}
      <div data-testid="export-report">
        <p>{exported.samples} samples with {exported.annotations} annotations in {exported.files} files: {exported.target}</p>
        {#if exported.losses.length > 0}<p>What the format could not say:</p><ul class="max-h-40 overflow-y-auto border p-1 rounded-md">{#each exported.losses as l, i (i)}<li class="ov-text"><span class="font-mono text-muted-foreground">{l.place}</span> {l.message}</li>{/each}</ul>{/if}
      </div>
    {/if}
  </section>
  <section class="flex flex-col gap-2 border p-3 rounded-lg">
    <h2 class="font-semibold">Training data</h2>
    <p class="text-muted-foreground">Files for a training program, with a contract: the frozen version, the classes and their numbers, what is in which part. Locked partitions are only named, never written.</p>
    {#if data.version === null}<p data-testid="training-needs-version">Choose a frozen version at the top first.</p>{/if}
    <div class="flex flex-wrap gap-2">
      <label>task <select class="ov-select" bind:value={task} data-testid="training-task">{#each TASKS as t (t)}<option value={t}>{words(t)}</option>{/each}</select></label>
      <label>training <select class="ov-select" bind:value={train}>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select></label>
      <label>validation <select class="ov-select" bind:value={validation}><option value="">none</option>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select></label>
    </div>
    <Button class="self-start" size="xs" disabled={data.version === null || data.busy !== null} onclick={prepare} data-testid="training-do">Prepare in a new folder…</Button>
    {#if prepared}
      {@const c = prepared.contract}
      <div data-testid="training-report">
        <p>{c.training.samples} samples to train with{c.validation ? `, ${c.validation.samples} to validate` : ''}, {c.classes.length} classes, written as {c.written_as}: {prepared.export.target}</p>
        {#each c.warnings as w, i (i)}<p>{w}</p>{/each}
      </div>
    {/if}
  </section>
</div>
