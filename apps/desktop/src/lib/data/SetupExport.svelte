<script lang="ts">
  // Writes samples for other programs, and training data with a contract
  // that says exactly what is in it. Nothing is trained here.
  import { Select } from '$lib/components/ui/select';
  import type { Purpose } from '$lib/bindings/data/Purpose';
  import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import Parameters from './Parameters.svelte';
  import { titled, withValue } from './show';

  let { data, part }: { data: DataModel; part: 'samples' | 'training' } = $props();
  const overview = $derived(data.overview!);
  const form = $derived(data.forms.export);
  const now = $derived(form.set.now);
  const formats = $derived(data.contributions.filter((c) => c.format?.exports));
  const contribution = $derived(formats.find((f) => f.id === now.format));
  const PURPOSES: Purpose[] = ['evaluation', 'training', 'tuning', 'threshold_selection', 'reference_preparation'];
  const TASKS: TrainingTask[] = ['classification', 'detection', 'rotated_detection', 'semantic_segmentation', 'instance_segmentation', 'keypoints', 'text', 'anomaly'];
</script>

<div class="flex max-w-3xl flex-col gap-3" data-testid="setup-export-view">
  {#if part === 'samples'}
  <Section title="Export samples" summary="{data.total} samples match the current filter">
    <label class="ov-row"><span>Format</span><Select bind:value={now.format} data-testid="export-format">{#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}</Select></label>
    {#if contribution}<p class="ov-text py-1 text-muted-foreground">{contribution.description}</p><Parameters fields={contribution.parameters} values={now.parameters} onchange={(id, v) => (now.parameters = withValue(now.parameters, id, v))} />{/if}
    <label class="ov-row" title="Recorded with the partitions that are exported; a locked partition is only exported for evaluation"><span>Purpose</span><Select bind:value={now.purpose} data-testid="export-purpose">{#each PURPOSES as p (p)}<option value={p}>{titled(p)}</option>{/each}</Select></label>
    <label class="flex items-center gap-1.5 pt-1"><input type="checkbox" bind:checked={now.images} />Include images</label>
    <label class="flex items-center gap-1.5 pb-1"><input type="checkbox" bind:checked={now.unconfirmed} />Include unconfirmed annotations</label>
    <Button class="self-start" size="xs" disabled={data.busy !== null || data.total === 0} onclick={() => form.write()} data-testid="export-do">Export to new folder…</Button>
    {#if form.exported}
      {@const exported = form.exported}
      <div data-testid="export-report">
        <p>{exported.samples} samples with {exported.annotations} annotations in {exported.files} files: {exported.target}</p>
        {#if exported.losses.length > 0}<p>Not representable in this format:</p><ul class="max-h-40 overflow-y-auto border p-1 rounded-md">{#each exported.losses as l, i (i)}<li class="ov-text"><span class="font-mono text-muted-foreground">{l.place}</span> {l.message}</li>{/each}</ul>{/if}
      </div>
    {/if}
  </Section>
  {:else}
  <Section title="Export training data" summary={data.version ?? ''} note="Files for an external training program, with a manifest of the frozen version, class indices and partitions. Locked partitions are listed but never exported.">
    {#if data.version === null}<p class="text-warning" data-testid="training-needs-version">Select a frozen version first.</p>{/if}
      <label class="ov-row"><span>Task</span><Select bind:value={now.task} data-testid="training-task">{#each TASKS as t (t)}<option value={t}>{titled(t)}</option>{/each}</Select></label>
      <label class="ov-row"><span>Training</span><Select bind:value={now.train}>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</Select></label>
      <label class="ov-row"><span>Validation</span><Select bind:value={now.validation}><option value="">None</option>{#each overview.header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</Select></label>
    <Button class="mt-1 self-start" size="xs" disabled={data.version === null || data.busy !== null} onclick={() => form.prepare()} data-testid="training-do">Export to new folder…</Button>
    {#if form.prepared}
      {@const prepared = form.prepared}
      {@const c = prepared.contract}
      <div data-testid="training-report">
        <p>{c.training.samples} training samples{c.validation ? `, ${c.validation.samples} validation samples` : ''}, {c.classes.length} classes, written as {c.written_as}: {prepared.export.target}</p>
        {#each c.warnings as w, i (i)}<p>{w}</p>{/each}
      </div>
    {/if}
  </Section>
  {/if}
</div>
