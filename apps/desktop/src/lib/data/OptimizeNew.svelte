<script lang="ts">
  // Says what a search may vary and what is to become better. It starts
  // from a study, so the workflow, its inputs and how it is judged are the
  // ones already looked at. A locked partition is refused by the service.
  import X from '@lucide/svelte/icons/x';
  import { Suggest } from '$lib/components/ui/field';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Aim } from '$lib/bindings/optimization/Aim';
  import type { Definition } from '$lib/bindings/optimization/Definition';
  import type { Over } from '$lib/bindings/optimization/Over';
  import type { Values } from '$lib/bindings/optimization/Values';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import { placeKey, setting, usualValues } from '$lib/state/optimize.svelte';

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
    ['acceptance.false_acceptance', 'False acceptance rate'],
    ['acceptance.false_rejection', 'False rejection rate'],
    ['objects.average_precision', 'Average precision'],
    ['objects.recall', 'Object recall'],
    ['objects.precision', 'Object precision'],
    ['labels.accuracy', 'Classification accuracy'],
    ['time.median', 'Median run time'],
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
  const samples = $derived(data.overview!.header.partitions.find((p) => p.id === partition)?.name ?? '');
  let wanted = $state('');
  const found = $derived(optimize.adjustable.filter((a) => wanted.trim().toLowerCase().split(/\s+/).every((w) => `${a.name} ${placeKey(a.at)} ${a.description}`.toLowerCase().includes(w))));
  const missing = $derived(name.trim() === '' ? 'Enter a name' : partition === '' ? 'No unlocked partition to search on' : optimize.parameters.length === 0 ? 'Select at least one parameter to vary' : wrong ? `${wrong.id}: the end must be above the beginning.` : '');
  const ready = $derived(name.trim() !== '' && partition !== '' && optimize.parameters.length > 0 && !wrong && objectives.length > 0 && trials > 0);
</script>

<form
  class="flex max-w-3xl flex-col gap-3 p-4"
  onsubmit={(e) => {
    e.preventDefault();
    void start();
  }}
  data-testid="optimize-form"
>
  <p class="ov-text text-muted-foreground">Evaluates the workflow of “{study.name}” with different parameter values. The workflow file is not changed, and locked partitions are never used.</p>
  <div class="flex flex-col gap-1">
    <label class="ov-row"><span>Name</span><input class="ov-field" bind:value={name} data-testid="optimize-name" /></label>
    <div class="ov-row">
      <span>Dataset</span>
      <div class="flex items-center gap-2">
        <Select bind:value={partition} aria-label="Partition" data-testid="optimize-partition">{#each open as p (p.id)}<option value={p.id}>{p.name}</option>{:else}<option value="">No unlocked partition</option>{/each}</Select>
        <span class="text-muted-foreground">of {study.version}</span>
      </div>
    </div>
  </div>

  <Section title="Search space" tone={wrong ? 'destructive' : ''} summary="{optimize.parameters.length} of {optimize.adjustable.length} parameters">
    {#if optimize.adjustable.length > 8}<input class="ov-field mb-1 w-full" type="search" placeholder="Find a parameter" aria-label="Find a parameter" bind:value={wanted} />{/if}
    <div class="max-h-80 overflow-y-auto">
      {#each found as a (placeKey(a.at))}
        {@const key = placeKey(a.at)}
        {@const p = at(key)}
        <div class="grid min-h-8 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 rounded-md px-1 {p ? 'bg-muted' : ''}" data-testid="vary-{key}">
          <label class="flex min-w-0 items-center gap-2" title="{a.description}\n{key}">
            <input type="checkbox" checked={p !== undefined} disabled={usualValues(a) === null} onchange={(e) => optimize.vary(a, e.currentTarget.checked)} />
            <span class="truncate">{a.name}</span><span class="truncate text-[11px] text-muted-foreground">{key}</span>
          </label>
          <div class="flex items-center gap-1.5">
            {#if p && 'minimum' in p.values}
              {@const v = p.values}
              <input class="ov-field w-20 text-right font-mono" value={v.minimum} aria-label="{a.name} from" onchange={(e) => bound(p.id, v, 'minimum', e.currentTarget.value)} data-testid="vary-from" />
              –
              <input class="ov-field w-20 text-right font-mono" value={v.maximum} aria-label="{a.name} to" onchange={(e) => bound(p.id, v, 'maximum', e.currentTarget.value)} data-testid="vary-to" />
              {'unit' in v ? (v.unit ?? '') : ''}
            {:else if p && p.values.are === 'choice'}
              <span>{p.values.values.map(setting).join(', ')}</span>
            {/if}
            <span class="text-muted-foreground" title="Value in the workflow">current {setting(a.value)}</span>
          </div>
        </div>
      {:else}
        <p class="text-muted-foreground">{optimize.adjustable.length > 0 ? 'No matching parameter.' : 'This workflow has no tunable parameters.'}</p>
      {/each}
    </div>
    {#if wrong}<p class="text-destructive" role="alert">{wrong.id}: the end must be above the beginning.</p>{/if}
  </Section>

  <Section title="Objectives" summary={objectives.length > 1 ? `${objectives.length} objectives` : ''}>
    {#each objectives as o, i (i)}
      <div class="flex flex-wrap items-center gap-2">
        <Suggest class="w-56" offers={METRICS.map(([value = '', text = value]) => ({ value, text }))} bind:value={o.metric} label="Metric" testid="objective-metric" />
        <Select value={typeof o.aim === 'string' ? o.aim : 'better'} onchange={(e) => (o.aim = e.currentTarget.value as Aim)} aria-label="Aim"><option value="better" title="In the direction that is better for this metric">Improve</option><option value="lowest">Minimize</option><option value="highest">Maximize</option></Select>
        {#if several}
          <Select bind:value={o.over} aria-label="Conditions"><option value="worst">Worst condition</option><option value="mean" title="Can hide a poor condition">Average over conditions</option><option value="first">Unchanged images only</option><option value="spread">Variation between conditions</option></Select>
        {/if}
        {#if objectives.length > 1}<button type="button" class="ov-quiet ml-auto" aria-label="Remove objective" title="Remove objective" onclick={() => (objectives = objectives.filter((_, j) => j !== i))}><X class="size-3.5" /></button>{/if}
      </div>
    {/each}
    <Button class="self-start" size="xs" variant="outline" onclick={() => (objectives = [...objectives, { metric: 'time.median', aim: 'better', over: 'first' }])} data-testid="objective-add">Add objective</Button>
    {#if objectives.length > 1 && chosen && !chosen.several_objectives}<p class="text-warning">{chosen.name} optimizes the first objective only; the others are recorded.</p>{/if}
    {#each study.gates ?? [] as g, i (i)}<p class="text-muted-foreground">Constraint from the study: {g.metric}{g.minimum !== undefined ? ` ≥ ${g.minimum}` : ''}{g.maximum !== undefined ? ` ≤ ${g.maximum}` : ''}</p>{/each}
  </Section>

  <Section title="Budget" summary="{trials} trials{positive(minutes) ? `, up to ${minutes} min` : ''}">
    <div class="ov-row" title="Each trial evaluates the entire partition"><span>Trials</span><NumberField min={1} class="w-28" label="Trials" bind:value={trials} testid="optimize-trials" /></div>
    <div class="ov-row"><span>Time limit</span><NumberField optional min={0} unit="min" class="w-28" label="Time limit" placeholder="none" value={positive(minutes) ?? null} onchange={(n) => (minutes = n === null ? '' : String(n))} /></div>
    <div class="ov-row" title="Stops after this many trials without improvement"><span>Early stopping</span><NumberField optional whole min={1} unit="trials" class="w-28" label="Early stopping" placeholder="off" value={positive(patience) ?? null} onchange={(n) => (patience = n === null ? '' : String(n))} /></div>
  </Section>

  <Section title="Search strategy" folds open={false} summary={chosen?.name ?? ''}>
    <div class="ov-row"><span>Method</span><Select bind:value={strategy} aria-label="Method" data-testid="optimize-strategy">{#each optimize.strategies as s (s.id)}<option value={s.id} title={s.description}>{s.name}</option>{/each}</Select></div>
    {#if chosen}<p class="ov-text text-muted-foreground">{chosen.description} {chosen.limitations.join(' ')}</p>{/if}
    <div class="ov-row" title="The same seed repeats the same search"><span>Random seed</span><NumberField whole class="w-28" label="Random seed" bind:value={seed} /></div>
    <div class="ov-row" title="A trial with more failed runs than this is discarded"><span>Maximum failed runs</span><NumberField min={0} max={100} unit="%" class="w-28" label="Maximum failed runs" bind:value={invalid} /></div>
  </Section>

  <div class="ov-actions">
    <span class="min-w-0 flex-1" class:text-muted-foreground={missing !== ''}>{missing || `${trials} trials on ${samples}, varying ${optimize.parameters.length} ${optimize.parameters.length === 1 ? 'parameter' : 'parameters'}`}</span>
    <Button size="sm" variant="ghost" onclick={() => optimize.cancelDraft()}>Cancel</Button>
    <Button size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="optimize-start">Start search</Button>
  </div>
</form>
