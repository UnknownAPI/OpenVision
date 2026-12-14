<script lang="ts">
  // A model made of an experiment: where it comes from, how it was proven,
  // what is known of it, and who released it.
  import { Select } from '$lib/components/ui/select';
  import type { Trained } from '$lib/bindings/training/Trained';
  import { Button } from '$lib/components/ui/button';
  import More from '$lib/data/More.svelte';
  import Facts from '$lib/data/Facts.svelte';
  import { number, titled } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';
  import { size } from './show';

  let { data, model }: { data: DataModel; model: Trained } = $props();
  const train = $derived(data.train);
  const v = $derived(model.verification);
  const partitions = $derived(data.overview!.header.partitions);
  const runs = $derived(model.workflow !== null);
  let partition = $state('');
  let note = $state('');

  async function look(study: string): Promise<void> {
    await data.follow('evaluate', () => {
      data.evaluate.part = 'study';
      return data.evaluate.open(study);
    });
  }
  async function release(): Promise<void> {
    const independent = model.evidence.some((e) => e.trained_with === 0 && e.chosen_with === 0);
    const doubt = independent ? '' : ' No study of this model is independent of its training data.';
    if (await data.app.backend.confirm(`Release ${model.model} ${model.version}?${doubt} Workflows that name an exact version are not changed.`, { action: 'Release' })) await train.decide('approve', note);
  }
  async function remove(): Promise<void> {
    if (await data.app.backend.confirm(`Delete model ${model.id} and its files? This cannot be undone.`, { action: 'Delete', danger: true })) await train.removeModel(model.id);
  }
</script>

<div class="flex max-w-5xl flex-col gap-4" data-testid="model">
  <header class="flex flex-wrap items-center gap-2">
    <h2 class="text-sm font-semibold">{model.model} {model.version}</h2>
    <span class="font-mono text-muted-foreground">{model.id}</span>
    <span class="ov-key" data-testid="model-stage">{model.stage}</span>
    <span class="ml-auto flex gap-1">
      <Button size="xs" variant="outline" disabled={!runs} onclick={() => train.openWorkflow()} data-testid="model-open">Open workflow</Button>
      <Button size="xs" variant="outline" disabled={!model.resource} onclick={() => train.manage()} data-testid="model-manage">Show in Model Manager</Button>
      {#if model.stage !== 'approved'}<More testid="model-more"><button class="text-destructive" onclick={remove} data-testid="model-delete">Delete…</button></More>{/if}
    </span>
  </header>
  <p>
    {titled(model.task)}{model.variant ? `, ${model.variant}` : ''}, {size(model.bytes)}. Exported from <button class="underline" onclick={() => train.open(model.from.experiment)}>{model.from.experiment}</button>, {model.from.checkpoint}{model.from.epoch === null ? '' : ` (epoch ${model.from.epoch})`}, initialized with {model.from.initialization}, trained on {model.from.dataset.name} {model.from.dataset.version}.
    <span class="text-muted-foreground" title={model.sha256}>Checksum <span class="font-mono text-[11px] select-all">{model.sha256.slice(0, 19)}</span>…</span>
  </p>

  <section data-testid="model-proof">
    <h3 class="pb-1 font-semibold">Runtime verification</h3>
    {#if v}
      <p class:text-destructive={!v.passed}>{v.passed ? 'Passed' : 'Failed'}: {v.runtime} on {v.provider ?? 'CPU'}, {v.pictures} prepared images and {v.from_files} through the complete workflow{v.milliseconds === null ? '' : `; ${number(v.milliseconds)} ms each on this computer`}.</p>
      <Facts columns={['Output', 'Maximum difference', 'Tolerance', 'Value range']} rows={Object.entries(v.outputs).map(([k, o]) => [k, number(o.largest), o.allowed === null ? '—' : number(o.allowed), number(o.scale)])} />
      {#each v.problems as p, i (i)}<p class="ov-text text-destructive">{p}</p>{/each}
      {#each v.notes as p, i (i)}<p class="ov-text text-muted-foreground">{p}</p>{/each}
    {:else}<p class="text-muted-foreground">Not verified: no installed runtime can load this model.</p>{/if}
    <Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => train.verify()} data-testid="model-verify">Verify</Button>
  </section>

  {#if model.variant === null}
    <section class="flex items-center gap-2" data-testid="model-variants">
      <span class="font-semibold">Optimized variants</span>
      {#each ['fp16', 'int8'] as kind (kind)}<Button size="xs" variant="outline" disabled={data.busy !== null || !runs} onclick={() => train.variant(kind)} data-testid="model-{kind}">{kind.toUpperCase()}</Button>{/each}
      <span class="text-muted-foreground">A variant is a separate model. Evaluate it to measure the effect on accuracy.</span>
    </section>
  {/if}

  <section class="flex flex-col gap-2" data-testid="model-evidence">
    <h3 class="font-semibold">Evaluations</h3>
    {#each model.evidence as e (e.study)}
      <p>
        <button class="underline" onclick={() => look(e.study)} data-testid="evidence-{e.study}">{e.study}</button>: {e.samples} samples of {e.version} ({Object.entries(e.partitions).map(([k, n]) => `${n} ${k}`).join(', ')}), {e.model_only ? 'Model only' : 'Complete inspection'}.
        {#if e.trained_with > 0 || e.chosen_with > 0}<span class="text-warning">Not independent: {e.trained_with} of these samples were used for training and {e.chosen_with} for checkpoint selection.</span>{/if}
      </p>
    {:else}<p class="text-muted-foreground">No evaluations yet.</p>{/each}
    <div class="flex items-center gap-2">
      <Select bind:value={partition} aria-label="Partition to evaluate on" data-testid="model-partition"><option value="">Select a partition</option>{#each partitions as p (p.id)}<option value={p.id}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}</Select>
      <Button size="xs" variant="outline" disabled={partition === '' || data.busy !== null || !runs} onclick={() => train.evaluate(partition)} data-testid="model-evaluate">Evaluate</Button>
      <span class="text-muted-foreground">To evaluate a complete inspection that uses this model, open the Evaluate tab.</span>
    </div>
  </section>

  <section class="flex flex-col gap-2 ov-part">
    <h3 class="font-semibold">Release</h3>
    {#each model.history as h, i (i)}<p class="text-muted-foreground">{h.at.slice(0, 16).replace('T', ' ')} {h.stage} by {h.by.name}{h.note ? `: ${h.note}` : ''}</p>{/each}
    <div class="flex items-center gap-2">
      <input class="ov-field flex-1" bind:value={note} placeholder="Reason" aria-label="Reason" data-testid="model-note" />
      {#if model.stage !== 'approved'}<Button size="xs" onclick={release} data-testid="model-approve">Approve for production</Button>{/if}
      {#if model.stage === 'approved'}<Button size="xs" variant="outline" onclick={() => train.decide('retire', note)} data-testid="model-retire">Retire model</Button>{/if}
    </div>
    <p class="text-muted-foreground">Approval is recorded with the model. It does not change any workflow or running inspection.</p>
  </section>
</div>
