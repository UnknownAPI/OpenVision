<script lang="ts">
  // One experiment: what it is, how far it is and what came of it. What is
  // done is counted; what is left is an estimate and said to be one.
  import { Select } from '$lib/components/ui/select';
  import type { Checkpoint } from '$lib/bindings/training/Checkpoint';
  import type { ExperimentDetail } from '$lib/bindings/training/ExperimentDetail';
  import { Button } from '$lib/components/ui/button';
  import More from '$lib/data/More.svelte';
  import Facts from '$lib/data/Facts.svelte';
  import { field, number, titled, words } from '$lib/data/show';
  import PlotView from '$lib/panels/PlotView.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { working } from '$lib/state/train.svelte';
  import TrainLog from './TrainLog.svelte';
  import { curvePlots, duration, size, sweepValues } from './show';

  let { data, detail }: { data: DataModel; detail: ExperimentDetail } = $props();
  const train = $derived(data.train);
  const e = $derived(detail.experiment);
  const s = $derived(detail.state);
  const p = $derived(s.progress);
  const architecture = $derived(train.backends.flatMap((b) => b.architectures).find((a) => a.id === e.definition.architecture));
  const plots = $derived(curvePlots(train.curves));
  /** While it goes on the epochs to come have their place already: no curve moves when a number arrives. */
  const span = $derived(working(s.status) && p?.epochs ? { min: 0, max: p.epochs } : undefined);
  const best = $derived(s.checkpoints.find((c) => c.best && c.epoch !== null));
  const marks = $derived(best ? [{ x: best.epoch!, label: 'Best' }] : []);
  /** By number: what it is on each part. */
  const parts = $derived(Object.keys(s.metrics).sort());
  const ids = $derived([...new Set(parts.flatMap((x) => Object.keys(s.metrics[x] ?? {})))].sort((x, y) => Number(y === 'loss') - Number(x === 'loss') || x.localeCompare(y)));
  function said(part: string, id: string): string {
    const v = s.metrics[part]?.[id];
    return v === undefined ? '—' : v === null ? 'undefined' : number(v);
  }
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
  const sure = (question: string) => data.app.backend.confirm(question, { action: 'Delete', danger: true });
  async function forget(c: Checkpoint): Promise<void> {
    if (await sure(`Delete the checkpoint ${c.file}? This cannot be undone.`)) await train.deleteCheckpoint(c.file);
  }
  async function remove(): Promise<void> {
    if (await sure(`Delete the experiment ${e.id} with its checkpoints? This cannot be undone. Models exported from it are kept.`)) await train.remove(e.id);
  }
</script>

<div class="flex max-w-5xl flex-col gap-4" data-testid="experiment">
  <header class="flex flex-wrap items-center gap-2">
    <h2 class="ov-title">{e.definition.name}</h2>
    <span class="font-mono text-muted-foreground">{e.id}</span>
    <span class="ov-key" class:text-destructive={s.status === 'failed'} data-testid="experiment-status">{words(s.status)}</span>
    <span class="ml-auto flex flex-wrap gap-1">
      {#if s.status === 'draft'}<Button size="xs" onclick={() => train.start()} data-testid="experiment-start">Train</Button>{/if}
      {#if working(s.status)}<Button size="xs" variant="destructive" disabled={s.status === 'cancelling'} onclick={() => train.cancel(e.id)} data-testid="experiment-cancel">Stop</Button>{/if}
      <More testid="experiment-more">
        <button onclick={() => train.copy()} data-testid="experiment-copy">Duplicate…</button>
        <button onclick={() => train.configuration()} data-testid="experiment-configuration">Export configuration…</button>
        <button onclick={() => train.report([e.id])} data-testid="experiment-report">Export report…</button>
        <button onclick={() => void data.app.bench.assistant.explainTraining(e.id, data.path ? { path: data.path, version: data.version } : null)} data-testid="experiment-ask">Ask the assistant about it</button>
        {#if !working(s.status)}<button class="text-destructive" onclick={remove} data-testid="experiment-delete">Delete…</button>{/if}
      </More>
    </span>
  </header>
  <p class="text-muted-foreground">
    {titled(e.definition.data.task)} with {architecture?.title ?? e.definition.architecture} on {e.definition.data.version}, by {e.by.name}{e.by.agent ? ' (automated)' : ''}{e.origin.experiment ? `, from ${e.origin.experiment}` : ''}{e.origin.changed?.length ? `, changed: ${e.origin.changed.join(', ')}` : ''}.
    {e.definition.description ?? ''}
  </p>

  {#if s.failure}
    <p class="ov-text border border-destructive/40 bg-destructive/10 p-2 text-destructive rounded-md" data-testid="experiment-failure">While {words(s.failure.during)}: {s.failure.message} <span class="font-mono text-2xs">[{s.failure.code}]</span></p>
  {/if}
  {#if train.transfer}
    {@const t = train.transfer}
    <section class="flex flex-col gap-2 rounded-lg bg-warning/10 p-3" data-testid="experiment-transfer">
      <p class="font-semibold">This training runs on a remote computer. Its images will be transferred there.</p>
      <p>{t.pictures} images{t.weights ? ' and the initial weights' : ''}, {size(t.bytes)}, to {t.place}. Test partitions are not transferred.</p>
      <Button class="self-start" size="sm" variant="outline" onclick={() => train.allowTransfer()} data-testid="experiment-transfer-allow">Transfer images and train</Button>
    </section>
  {/if}

  {#if working(s.status) || s.started}
    <section class="flex flex-col gap-1" data-testid="experiment-progress">
      {#if p && working(s.status)}
        <p>
          {words(p.stage)}{#if p.epochs !== null}: epoch {p.epoch ?? 0} of {p.epochs}{/if}{#if p.of > 0}, step {p.done} of {p.of}{/if}
          {#if p.remaining_seconds !== null}<span class="text-muted-foreground"> – about {duration(p.remaining_seconds)} remaining</span>{/if}
        </p>
        {#if p.epochs}<progress class="h-1.5 w-full" max={p.epochs} value={p.epoch ?? 0}></progress>{:else if p.of > 0}<progress class="h-1.5 w-full" max={p.of} value={p.done}></progress>{/if}
      {/if}
      <p class="text-muted-foreground">
        {duration(s.seconds)}{s.effective ? ` on ${s.effective.device} in ${s.effective.precision}` : ''}{s.peak_memory_mb === null ? '' : `, up to ${number(s.peak_memory_mb)} MB of memory`}{s.gpu_memory_mb === null ? '' : `, ${number(s.gpu_memory_mb)} MB of GPU memory`}{s.outcome ? `. ${titled(s.outcome.stopped)}.` : ''}
      </p>
    </section>
  {/if}

  {#if plots.length > 0}
    <section class="grid gap-3 md:grid-cols-2" data-testid="experiment-curves">
      {#each plots as plot (plot.title)}<PlotView {plot} {span} {marks} />{/each}
    </section>
  {:else if architecture && !architecture.learns && s.outcome}
    <p class="text-muted-foreground" data-testid="experiment-no-curves">This method is fitted in one pass. It has no epochs or loss curve.</p>
  {/if}
  {#if Object.keys(s.metrics).length > 0}
    <Facts title="Metrics after the last epoch" testid="experiment-metrics" columns={['', ...parts.map(titled)]} rows={ids.map((id) => [titled(id), ...parts.map((x) => said(x, id))])} />
  {/if}

  {#if s.checkpoints.length > 0}
    <section data-testid="experiment-checkpoints">
      <h3 class="ov-heading pb-1">Checkpoints{s.outcome?.selected_by ? `, best by ${words(s.outcome.selected_by)}` : ''}</h3>
      <table class="text-left tabular-nums">
        <tbody>
          {#each s.checkpoints as c (c.file)}
            <tr class="group/row hover:bg-accent">
              <td class="px-2 font-mono">{c.file}</td>
              <td class="px-2">{c.epoch === null ? '' : `epoch ${c.epoch}`}{c.best ? ' (best)' : ''}</td>
              <td class="px-2">{Object.entries(c.values).map(([k, v]) => `${words(k)} ${v === null ? '—' : number(v)}`).join(', ')}</td>
              <td class="px-2 text-right">{size(c.bytes)}</td>
              <td class="px-2" title={c.sha256}>{c.sha256.slice(0, 15)}…</td>
              <td>
                {#if !working(s.status)}
                  <Button size="xs" variant="ghost" class="opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100" onclick={() => train.copy(c.file)}>Continue training from here…</Button>
                  <Button size="xs" variant="ghost" class="opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100" onclick={() => forget(c)} aria-label="Delete {c.file}">×</Button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if done}
    <section class="flex flex-wrap items-center gap-2 ov-part" data-testid="experiment-export">
      <span class="font-semibold">Export model</span>
      <Select bind:value={checkpoint} aria-label="Checkpoint" data-testid="export-checkpoint"><option value="">Best checkpoint</option>{#each s.checkpoints as c (c.file)}<option value={c.file}>{c.file}</option>{/each}</Select>
      <input class="ov-field w-56 font-mono" bind:value={identity} placeholder="Default: model identifier" aria-label="Model identifier" data-testid="export-identity" />
      <input class="ov-field w-24" bind:value={version} placeholder="Version" aria-label="Model version" />
      <Button size="xs" disabled={data.busy !== null} onclick={exported} data-testid="export-do">Export</Button>
      {#each detail.models as m (m)}<Button size="xs" variant="ghost" onclick={() => train.show(m)}>{m}</Button>{/each}
    </section>
  {/if}

  <details class="ov-part" data-testid="experiment-sweep">
    <summary class="font-semibold">Parameter sweep</summary>
    <div class="mt-2 flex flex-col gap-2">
      {#each vary as v, i (i)}
        <div class="flex gap-2"><input class="ov-field w-64 font-mono" bind:value={v.path} aria-label="Varied parameter" data-testid="sweep-path-{i}" /><input class="ov-field flex-1" bind:value={v.values} placeholder="Values, separated by commas" aria-label="Values" data-testid="sweep-values-{i}" /></div>
      {/each}
      <div class="flex items-center gap-2">
        <Button size="xs" variant="ghost" onclick={() => (vary = [...vary, { path: 'parameters.', values: '' }])}>Add parameter</Button>
        <label class="flex items-center gap-2" title="Leave empty to try every combination">Random combinations <input class="ov-field w-16" bind:value={draw} placeholder="all" /></label>
        <Button size="xs" variant="outline" onclick={sweep} data-testid="sweep-do">Create experiments</Button>
      </div>
    </div>
  </details>
  <details class="ov-part">
    <summary class="font-semibold">Full configuration</summary>
    <div class="mt-2 flex flex-col gap-2">
      <Facts columns={['Parameter', 'Value']} rows={[...Object.entries(e.definition.parameters ?? {}).map(([k, v]) => [k, field(v)]), ['Initial weights', e.definition.initialization?.id ?? '—'], ['Random seed', String(e.definition.seed ?? 0)], ['Input size', `${e.definition.picture?.width ?? '?'} × ${e.definition.picture?.height ?? '?'}`]]} />
      {#if s.data}<p class="text-muted-foreground">{s.data.training} training images, {s.data.validation} validation images; checksum {s.data.checksum.slice(0, 23)}…</p>{/if}
      <p class="ov-text text-muted-foreground">Folder: {detail.folder}</p>
    </div>
  </details>
  <details class="ov-part" open={s.failure !== null} data-testid="experiment-log">
    <summary class="font-semibold">Log{s.problems > 0 ? ` (${s.problems} problems)` : ''}</summary>
    <div class="mt-2"><TrainLog lines={train.log} /></div>
  </details>
</div>
