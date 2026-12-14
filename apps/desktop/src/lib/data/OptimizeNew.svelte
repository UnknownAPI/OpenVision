<script lang="ts">
  // Says what a search may vary and what is to become better. It starts
  // from a study, so the workflow, its inputs and how it is judged are the
  // ones already looked at. A locked partition is refused by the service.
  import type { Aim } from '$lib/bindings/optimization/Aim';
  import type { Definition } from '$lib/bindings/optimization/Definition';
  import type { Over } from '$lib/bindings/optimization/Over';
  import type { Values } from '$lib/bindings/optimization/Values';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { placeKey, setting, usualValues } from '$lib/state/optimize.svelte';
  import { words } from './show';

  let { data, done }: { data: DataModel; done: () => void } = $props();
  const optimize = $derived(data.optimize);
  const study = $derived(optimize.about!);
  const asked = $derived(study.query?.condition);
  const open = $derived(data.overview!.header.partitions.filter((p) => !p.locked));

  let name = $state('');
  let partition = $state('');
  $effect(() => {
    // That of the study, if it may be looked at again and again.
    const same = asked?.is === 'partition' && open.some((p) => p.id === asked.partition) ? asked.partition : '';
    partition = same || (open[0]?.id ?? '');
  });

  const METRICS: [string, string][] = [
    ['acceptance.false_acceptance', 'defective parts accepted'],
    ['acceptance.false_rejection', 'good parts rejected'],
    ['objects.average_precision', 'things found, over all thresholds'],
    ['objects.recall', 'things found'],
    ['objects.precision', 'found things that are there'],
    ['labels.accuracy', 'right labels'],
    ['time.median', 'time of a run'],
  ];
  let objectives = $state<{ metric: string; aim: Aim; over: string }[]>([{ metric: METRICS[0]![0], aim: 'better', over: 'worst' }]);
  const several = $derived((study.levels?.length ?? 0) > 1);

  let trials = $state(30);
  let strategy = $state('openvision.search.bayesian');
  let seed = $state(1);
  let invalid = $state(5);
  let minutes = $state('');
  let patience = $state('');
  const chosen = $derived(optimize.strategies.find((s) => s.id === strategy));

  const at = (key: string) => optimize.parameters.find((p) => placeKey(p.at) === key);
  function bound(id: string, values: Values, part: 'minimum' | 'maximum', text: string): void {
    const n = Number(text);
    if (text.trim() !== '' && Number.isFinite(n) && 'minimum' in values) optimize.change(id, { ...values, [part]: n });
  }
  const positive = (text: string) => (text.trim() !== '' && Number(text) > 0 ? Number(text) : undefined);

  function definition(): Loose<Definition> {
    const over = (o: string): Over => (several ? (o === 'mean' ? { is: 'mean', weights: {} } : { is: o as 'first' | 'worst' | 'spread' }) : { is: 'first' });
    return {
      name: name.trim(),
      evaluation: { ...study, name: name.trim(), query: { condition: { is: 'partition', partition } } },
      parameters: optimize.parameters,
      objectives: objectives.map((o) => ({ metric: o.metric.trim(), aim: o.aim, over: over(o.over) })),
      invalid_share: invalid / 100,
      search: { strategy, seed },
      budget: {
        trials,
        ...(positive(minutes) ? { seconds: 60 * positive(minutes)! } : {}),
        ...(positive(patience) ? { patience: Math.round(positive(patience)!) } : {}),
      },
    } as Loose<Definition>;
  }
  async function start(): Promise<void> {
    if (await optimize.create(definition())) done();
  }
  const wrong = $derived(optimize.parameters.find((p) => 'minimum' in p.values && !(p.values.maximum > p.values.minimum)));
  const ready = $derived(name.trim() !== '' && partition !== '' && optimize.parameters.length > 0 && !wrong && objectives.length > 0 && trials > 0);
</script>

<form
  class="flex max-w-4xl flex-col gap-3 p-4"
  onsubmit={(e) => {
    e.preventDefault();
    void start();
  }}
  data-testid="optimize-form"
>
  <p class="text-muted-foreground">The workflow of “{study.name}” is tried with other settings. Its file is not changed, and locked samples are not looked at.</p>
  <label class="flex items-center gap-2"><span class="w-32 shrink-0">Name</span><input class="ov-select flex-1" bind:value={name} data-testid="optimize-name" /></label>
  <label class="flex items-center gap-2">
    <span class="w-32 shrink-0">On</span>
    <select class="ov-select" bind:value={partition} data-testid="optimize-partition">{#each open as p (p.id)}<option value={p.id}>{p.name}</option>{:else}<option value="">no partition that is not locked</option>{/each}</select>
    <span class="text-muted-foreground">of {study.version}</span>
  </label>

  <fieldset class="flex flex-col gap-1 border p-3 rounded-lg">
    <legend class="px-1 font-semibold">What may vary</legend>
    <div class="max-h-72 overflow-y-auto">
      {#each optimize.adjustable as a (placeKey(a.at))}
        {@const key = placeKey(a.at)}
        {@const p = at(key)}
        <div class="flex items-center gap-2 py-0.5" data-testid="vary-{key}">
          <label class="flex min-w-0 flex-1 items-center gap-2" title={a.description}>
            <input type="checkbox" checked={p !== undefined} disabled={usualValues(a) === null} onchange={(e) => optimize.vary(a, e.currentTarget.checked)} />
            <span class="truncate">{a.name} <span class="font-mono text-muted-foreground">{key}</span></span>
          </label>
          <span class="text-muted-foreground">now {setting(a.value)}</span>
          {#if p && 'minimum' in p.values}
            {@const v = p.values}
            <input class="ov-select w-20" value={v.minimum} aria-label="{a.name} from" onchange={(e) => bound(p.id, v, 'minimum', e.currentTarget.value)} data-testid="vary-from" />
            to
            <input class="ov-select w-20" value={v.maximum} aria-label="{a.name} to" onchange={(e) => bound(p.id, v, 'maximum', e.currentTarget.value)} data-testid="vary-to" />
            {'unit' in v ? (v.unit ?? '') : ''}
          {:else if p && p.values.are === 'choice'}
            <span>{p.values.values.map(setting).join(', ')}</span>
          {/if}
        </div>
      {:else}
        <p class="text-muted-foreground">This workflow has no setting that could vary.</p>
      {/each}
    </div>
    {#if wrong}<p class="text-destructive">{wrong.id}: the end must be above the beginning.</p>{/if}
  </fieldset>

  <fieldset class="flex flex-col gap-2 border p-3 rounded-lg">
    <legend class="px-1 font-semibold">What is to become better</legend>
    {#each objectives as o, i (i)}
      <div class="flex flex-wrap items-center gap-2">
        <input class="ov-select w-56 font-mono" list="optimize-metrics" bind:value={o.metric} aria-label="Metric" data-testid="objective-metric" />
        <select class="ov-select" value={typeof o.aim === 'string' ? o.aim : 'better'} onchange={(e) => (o.aim = e.currentTarget.value as Aim)} aria-label="Aim"><option value="better">as good as possible</option><option value="lowest">as low as possible</option><option value="highest">as high as possible</option></select>
        {#if several}
          <select class="ov-select" bind:value={o.over} aria-label="Conditions"><option value="worst">under the worst condition</option><option value="mean">on average (a bad condition may hide)</option><option value="first">as it is</option><option value="spread">as even as possible</option></select>
        {/if}
        {#if objectives.length > 1}<Button size="xs" variant="ghost" onclick={() => (objectives = objectives.filter((_, j) => j !== i))}>Remove</Button>{/if}
      </div>
    {/each}
    <datalist id="optimize-metrics">{#each METRICS as [id, title] (id)}<option value={id}>{title}</option>{/each}</datalist>
    <Button class="self-start" size="xs" variant="outline" onclick={() => (objectives = [...objectives, { metric: 'time.median', aim: 'better', over: 'first' }])} data-testid="objective-add">Also…</Button>
    {#if objectives.length > 1 && chosen && !chosen.several_objectives}<p class="text-amber-600 dark:text-amber-400">{chosen.name} looks only at the first; the others are recorded.</p>{/if}
    {#each study.gates ?? [] as g, i (i)}<p class="text-muted-foreground">Must hold, from the study: {g.metric}{g.minimum !== undefined ? ` ≥ ${g.minimum}` : ''}{g.maximum !== undefined ? ` ≤ ${g.maximum}` : ''}</p>{/each}
  </fieldset>

  <label class="flex items-center gap-2"><span class="w-32 shrink-0">Trials</span><input type="number" min="1" class="ov-select w-20" bind:value={trials} data-testid="optimize-trials" /><span class="text-muted-foreground">every one runs the whole partition</span></label>
  <details class="border p-3 rounded-lg">
    <summary class="cursor-pointer font-semibold">How it searches</summary>
    <div class="mt-2 flex flex-col gap-2">
      <label class="flex items-center gap-2"><span class="w-32 shrink-0">Method</span><select class="ov-select" bind:value={strategy} data-testid="optimize-strategy">{#each optimize.strategies as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</select></label>
      {#if chosen}<p class="text-muted-foreground">{chosen.description}</p>{#each chosen.limitations as l, i (i)}<p class="text-muted-foreground">{l}</p>{/each}{/if}
      <div class="flex flex-wrap items-center gap-3">
        <label>seed <input type="number" class="ov-select w-16" bind:value={seed} /></label>
        <label>at most <input class="ov-select w-16" bind:value={minutes} /> minutes</label>
        <label>until <input class="ov-select w-16" bind:value={patience} /> trials bring nothing better</label>
        <label>at most <input type="number" min="0" max="100" step="any" class="ov-select w-16" bind:value={invalid} /> % runs without a result</label>
      </div>
    </div>
  </details>
  <div class="flex gap-2">
    <Button size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="optimize-start">Search</Button>
    <Button size="sm" variant="ghost" onclick={() => optimize.cancelDraft()}>Cancel</Button>
    {#if optimize.parameters.length > 0}<span class="self-center text-muted-foreground">{optimize.parameters.length} {words(optimize.parameters.length === 1 ? 'setting varies' : 'settings vary')}</span>{/if}
  </div>
</form>
