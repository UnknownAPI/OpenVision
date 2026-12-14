<script lang="ts">
  // One experiment: what it is, how far it is and what came of it. What is
  // done is counted; what is left is an estimate and said to be one.
  import type { Checkpoint } from '$lib/bindings/training/Checkpoint';
  import type { ExperimentDetail } from '$lib/bindings/training/ExperimentDetail';
  import { Button } from '$lib/components/ui/button';
  import Facts from '$lib/data/Facts.svelte';
  import { field, number, words } from '$lib/data/show';
  import PlotView from '$lib/panels/PlotView.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { working } from '$lib/state/train.svelte';
  import { curvePlots, duration, size, sweepValues } from './show';

  let { data, detail }: { data: DataModel; detail: ExperimentDetail } = $props();
  const train = $derived(data.train);
  const e = $derived(detail.experiment);
  const s = $derived(detail.state);
  const p = $derived(s.progress);
  const architecture = $derived(train.backends.flatMap((b) => b.architectures).find((a) => a.id === e.definition.architecture));
  const plots = $derived(curvePlots(train.curves));
  const done = $derived(s.checkpoints.length > 0 && !working(s.status));

  let checkpoint = $state('');
  let identity = $state('');
  let version = $state('');
  const exported = () =>
    train.export({ ...(checkpoint ? { checkpoint } : {}), ...(identity.trim() ? { model: identity.trim() } : {}), ...(version.trim() ? { version: version.trim() } : {}) });

  let vary = $state<{ path: string; values: string }[]>([{ path: 'parameters.learning_rate', values: '' }]);
  let draw = $state('');
  function sweep(): void {
    const parts = vary.map((v) => ({ path: v.path.trim(), values: sweepValues(v.values) })).filter((v) => v.path !== '' && v.values.length > 0);
    if (parts.length > 0) void train.sweep({ vary: parts, ...(Number(draw) > 0 ? { draw: Number(draw) } : {}) });
  }
  const sure = (question: string) => data.app.backend.confirm(question);
  async function forget(c: Checkpoint): Promise<void> {
    if (await sure(`Delete the checkpoint ${c.file}? This cannot be undone.`)) await train.deleteCheckpoint(c.file);
  }
  async function remove(): Promise<void> {
    if (await sure(`Delete the experiment ${e.id} with its checkpoints? This cannot be undone. Models made of it stay.`)) await train.remove(e.id);
  }
</script>

<div class="flex max-w-5xl flex-col gap-4" data-testid="experiment">
  <header class="flex flex-wrap items-center gap-2">
    <h2 class="text-sm font-semibold">{e.definition.name}</h2>
    <span class="font-mono">{e.id}</span>
    <span class="border px-1.5 rounded-md" class:text-destructive={s.status === 'failed'} data-testid="experiment-status">{words(s.status)}</span>
    <span class="ml-auto flex flex-wrap gap-1">
      {#if s.status === 'draft'}<Button size="xs" onclick={() => train.start()} data-testid="experiment-start">Train</Button>{/if}
      {#if working(s.status)}<Button size="xs" variant="destructive" disabled={s.status === 'cancelling'} onclick={() => train.cancel(e.id)} data-testid="experiment-cancel">Stop</Button>{/if}
      <Button size="xs" variant="outline" onclick={() => train.copy()} data-testid="experiment-copy">Duplicate…</Button>
      <Button size="xs" variant="outline" onclick={() => train.configuration()} data-testid="experiment-configuration">Configuration…</Button>
      <Button size="xs" variant="outline" onclick={() => train.report([e.id])} data-testid="experiment-report">Report…</Button>
      {#if !working(s.status)}<Button size="xs" variant="ghost" onclick={remove} data-testid="experiment-delete">Delete</Button>{/if}
    </span>
  </header>
  <p class="text-muted-foreground">
    {words(e.definition.data.task)} with {architecture?.title ?? e.definition.architecture} on {e.definition.data.version}, by {e.by.name}{e.by.agent ? ' (a program)' : ''}{e.origin.experiment ? `, from ${e.origin.experiment}` : ''}{e.origin.changed?.length ? ` with another ${e.origin.changed.join(', ')}` : ''}.
    {e.definition.description ?? ''}
  </p>

  {#if s.failure}
    <p class="ov-text border border-destructive/40 bg-destructive/10 p-2 text-destructive rounded-md" data-testid="experiment-failure">While {words(s.failure.during)}: {s.failure.message} <span class="font-mono text-[11px]">[{s.failure.code}]</span></p>
  {/if}
  {#if train.transfer}
    {@const t = train.transfer}
    <section class="flex flex-col gap-2 border border-amber-500/60 p-3 rounded-lg" data-testid="experiment-transfer">
      <p class="font-semibold">This training runs on another computer. Its pictures would leave this one.</p>
      <p>{t.pictures} pictures{t.weights ? ' and the model file it begins with' : ''}, {size(t.bytes)}, to {t.place}. Parts kept for tests are not among them.</p>
      <Button class="self-start" size="sm" variant="outline" onclick={() => train.allowTransfer()} data-testid="experiment-transfer-allow">Send them there and train</Button>
    </section>
  {/if}

  {#if working(s.status) || s.started}
    <section class="flex flex-col gap-1" data-testid="experiment-progress">
      {#if p && working(s.status)}
        <p>
          {words(p.stage)}{#if p.epochs !== null}: epoch {p.epoch ?? 0} of {p.epochs}{/if}{#if p.of > 0}, step {p.done} of {p.of}{/if}
          {#if p.remaining_seconds !== null}<span class="text-muted-foreground"> – about {duration(p.remaining_seconds)} left, as the last epochs went</span>{/if}
        </p>
        {#if p.epochs}<progress class="h-1.5 w-full" max={p.epochs} value={p.epoch ?? 0}></progress>{:else if p.of > 0}<progress class="h-1.5 w-full" max={p.of} value={p.done}></progress>{/if}
      {/if}
      <p class="text-muted-foreground">
        {duration(s.seconds)}{s.effective ? ` on ${s.effective.device} in ${s.effective.precision}` : ''}{s.peak_memory_mb === null ? '' : `, up to ${number(s.peak_memory_mb)} MB of memory`}{s.gpu_memory_mb === null ? '' : `, ${number(s.gpu_memory_mb)} MB of the graphics card`}{s.outcome ? `. ${words(s.outcome.stopped)}.` : ''}
      </p>
    </section>
  {/if}

  {#if plots.length > 0}
    <section class="grid gap-3 md:grid-cols-2" data-testid="experiment-curves">
      {#each plots as plot (plot.title)}<PlotView {plot} />{/each}
    </section>
  {:else if architecture && !architecture.learns && s.outcome}
    <p class="text-muted-foreground" data-testid="experiment-no-curves">This method computes once what it needs: there are no epochs and no loss to show.</p>
  {/if}
  {#if Object.keys(s.metrics).length > 0}
    <Facts title="The last numbers" testid="experiment-metrics" columns={['of', 'number', 'value']} rows={Object.entries(s.metrics).flatMap(([part, all]) => Object.entries(all).map(([k, v]) => [part, words(k), v === null ? 'undefined' : number(v)]))} />
  {/if}

  {#if s.checkpoints.length > 0}
    <section data-testid="experiment-checkpoints">
      <h3 class="pb-1 font-semibold">Checkpoints{s.outcome?.selected_by ? `, the best one by ${words(s.outcome.selected_by)}` : ''}</h3>
      <table class="text-left tabular-nums">
        <tbody>
          {#each s.checkpoints as c (c.file)}
            <tr class="border-b">
              <td class="px-2 font-mono">{c.file}</td>
              <td class="px-2">{c.epoch === null ? '' : `epoch ${c.epoch}`}{c.best ? ' – best' : ''}</td>
              <td class="px-2">{Object.entries(c.values).map(([k, v]) => `${words(k)} ${v === null ? '—' : number(v)}`).join(', ')}</td>
              <td class="px-2 text-right">{size(c.bytes)}</td>
              <td class="px-2" title={c.sha256}>{c.sha256.slice(0, 15)}…</td>
              <td>
                {#if !working(s.status)}
                  <Button size="xs" variant="ghost" onclick={() => train.copy(c.file)}>Go on from it…</Button>
                  <Button size="xs" variant="ghost" onclick={() => forget(c)} aria-label="Delete {c.file}">×</Button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if done}
    <section class="flex flex-wrap items-center gap-2 border p-3 rounded-lg" data-testid="experiment-export">
      <span class="font-semibold">Make a model of</span>
      <select class="ov-select" bind:value={checkpoint} aria-label="Checkpoint" data-testid="export-checkpoint"><option value="">the best checkpoint</option>{#each s.checkpoints as c (c.file)}<option value={c.file}>{c.file}</option>{/each}</select>
      <input class="ov-select w-56 font-mono" bind:value={identity} placeholder="its identity, as usual" aria-label="Identity of the model" data-testid="export-identity" />
      <input class="ov-select w-24" bind:value={version} placeholder="version" aria-label="Version of the model" />
      <Button size="xs" disabled={data.busy !== null} onclick={exported} data-testid="export-do">Export</Button>
      {#each detail.models as m (m)}<Button size="xs" variant="ghost" onclick={() => train.show(m)}>{m}</Button>{/each}
    </section>
  {/if}

  <details class="border p-3 rounded-lg" data-testid="experiment-sweep">
    <summary class="cursor-pointer font-semibold">Try several values</summary>
    <div class="mt-2 flex flex-col gap-2">
      {#each vary as v, i (i)}
        <div class="flex gap-2"><input class="ov-select w-64 font-mono" bind:value={v.path} aria-label="What is varied" data-testid="sweep-path-{i}" /><input class="ov-select flex-1" bind:value={v.values} placeholder="values, with commas" aria-label="Values" data-testid="sweep-values-{i}" /></div>
      {/each}
      <div class="flex items-center gap-2">
        <Button size="xs" variant="ghost" onclick={() => (vary = [...vary, { path: 'parameters.', values: '' }])}>And another</Button>
        <label>draw at random <input class="ov-select w-14" bind:value={draw} placeholder="all" /> combinations</label>
        <Button size="xs" variant="outline" onclick={sweep} data-testid="sweep-do">Write the experiments down</Button>
      </div>
    </div>
  </details>
  <details class="border p-3 rounded-lg">
    <summary class="cursor-pointer font-semibold">Everything that was set</summary>
    <div class="mt-2 flex flex-col gap-2">
      <Facts columns={['parameter', 'value']} rows={[...Object.entries(e.definition.parameters ?? {}).map(([k, v]) => [k, field(v)]), ['begins with', e.definition.initialization?.id ?? '—'], ['seed', String(e.definition.seed ?? 0)], ['picture', `${e.definition.picture?.width ?? '?'} × ${e.definition.picture?.height ?? '?'}`]]} />
      {#if s.data}<p class="text-muted-foreground">{s.data.training} pictures to learn from, {s.data.validation} to validate with; checksum {s.data.checksum.slice(0, 23)}…</p>{/if}
      <p class="ov-text text-muted-foreground">In {detail.folder}</p>
    </div>
  </details>
  <details class="border p-3 rounded-lg" open={s.failure !== null} data-testid="experiment-log">
    <summary class="cursor-pointer font-semibold">Log{s.problems > 0 ? ` (${s.problems} problems)` : ''}</summary>
    <pre class="ov-text mt-2 max-h-72 overflow-auto bg-muted p-2 font-mono text-[11px] whitespace-pre-wrap select-text">{train.log.join('\n') || 'Nothing yet.'}</pre>
  </details>
</div>
