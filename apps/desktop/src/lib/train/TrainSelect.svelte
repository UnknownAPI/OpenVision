<script lang="ts">
  // Chooses the samples a person looks at next. How they are rated comes
  // from selectors extensions contribute; what is locked or kept for tests
  // is never among them.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { onDestroy, untrack } from 'svelte';
  import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
  import type { Spread } from '$lib/bindings/training/Spread';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { TrainAsk } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import Parameters from '$lib/data/Parameters.svelte';
  import { withValue } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';
  import { WRONG, WRONG_USUALLY } from './show';

  let { data }: { data: DataModel } = $props();
  type Request = Omit<TrainAsk<'select'>, 'op'>;
  const train = $derived(data.train);
  const models = $derived(train.models.filter((m) => m.workflow !== null));
  const partitions = $derived(data.overview!.header.partitions);

  let budget = $state(20);
  let by = $state('');
  let first = $state('');
  let second = $state('');
  let spread = $state<Spread | ''>('');
  let among = $state('');
  let seed = $state(1);
  let name = $state('');
  let repeats = $state(false);
  let parameters = $state.raw<Record<string, FieldValue>>({});
  // A study that led here says which of its results are meant.
  let study = $state(untrack(() => data.train.wanted?.study ?? ''));
  let wrong = $state<ResultFilter['is'][]>(untrack(() => data.train.wanted?.results ?? WRONG_USUALLY));
  onDestroy(() => (data.train.wanted = null));

  const selector = $derived(train.selectors.find((s) => s.id === by));
  const usual = $derived(Object.fromEntries((selector?.parameters ?? []).map((p) => [p.id, p.default])));
  const needsModel = $derived(selector?.needs.some((n) => n !== 'vectors') ?? false);
  const needsSecond = $derived(selector?.needs.includes('second_opinion') ?? false);
  const ready = $derived(budget > 0 && (!needsModel || first !== '') && (!needsSecond || second !== ''));

  function choose(): void {
    void train.select({
      name: name.trim(),
      budget,
      seed,
      repeats,
      ...(by ? { by, parameters } : {}),
      ...(first ? { asked: { from: 'model', model: first } } : {}),
      ...(second ? { second: { from: 'model', model: second } } : {}),
      ...(spread ? { spread } : {}),
      ...(among === 'filter' ? { query: data.query } : among ? { query: { condition: { is: 'partition', partition: among } } } : {}),
      ...(study ? { hard: { study, results: wrong.map((is) => ({ is })) } } : {}),
    } as unknown as Request);
  }
  const row = 'flex items-center gap-2';
  const label = 'w-36 shrink-0';
</script>

<form
  class="flex max-w-3xl flex-col gap-3"
  onsubmit={(e) => {
    e.preventDefault();
    choose();
  }}
  data-testid="select-form"
>
  <p class="text-muted-foreground">Selects samples expected to improve the model most. Confirm the benefit against a random selection. Locked and test samples are never selected.</p>
  <label class={row}><span class={label}>How many</span><NumberField min={1} class="w-20" bind:value={budget} testid="select-budget" /></label>
  <label class={row}><span class={label}>Among</span>
    <Select bind:value={among} data-testid="select-among">
      <option value="">All unannotated samples</option><option value="filter">Samples matching the current filter</option>
      {#each partitions.filter((p) => !p.locked && p.role !== 'test') as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
    </Select>
  </label>
  <label class={row}><span class={label}>Strategy</span>
    <Select bind:value={by} onchange={() => (parameters = {})} data-testid="select-by"><option value="">Random</option>{#each train.selectors as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</Select>
  </label>
  {#if selector}
    <p class="ov-text text-muted-foreground">{selector.description} {selector.limitations.join(' ')}</p>
    <Parameters fields={selector.parameters} values={parameters} {usual} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
  {/if}
  <label class={row}><span class={label}>Model</span>
    <Select bind:value={first} data-testid="select-model"><option value="">{needsModel ? 'Select a model' : 'none'}</option>{#each models as m (m.id)}<option value={m.id}>{m.id} · {m.model} {m.version}</option>{/each}</Select>
  </label>
  {#if needsSecond}
    <label class={row}><span class={label}>Second model</span><Select bind:value={second} data-testid="select-second"><option value="">Select a model</option>{#each models.filter((m) => m.id !== first) as m (m.id)}<option value={m.id}>{m.id} · {m.model} {m.version}</option>{/each}</Select></label>
  {/if}
  <label class={row}><span class={label}>Diversity</span>
    <Select bind:value={spread} data-testid="select-spread"><option value="">Not considered</option><option value="farthest">Maximize distance</option><option value="groups">One per cluster</option></Select>
  </label>
  <label class={row}><span class={label}>Near-duplicates</span><input type="checkbox" bind:checked={repeats} />Allow</label>
  {#if data.evaluate.list.studies.length > 0}
    <label class={row}><span class={label}>Only failures</span><Select bind:value={study} data-testid="select-study"><option value="">—</option>{#each data.evaluate.list.studies as s (s.id)}<option value={s.id}>in {s.id} · {s.definition.name}</option>{/each}</Select></label>
    {#if study}
      <div class="flex flex-wrap gap-3 pl-36">{#each WRONG as [is, title] (is)}<label class="flex items-center gap-1"><input type="checkbox" checked={wrong.includes(is)} onchange={(e) => (wrong = e.currentTarget.checked ? [...wrong, is] : wrong.filter((w) => w !== is))} />{title}</label>{/each}</div>
    {/if}
  {/if}
  <div class="flex gap-3"><label>Seed <NumberField whole class="w-16" bind:value={seed} /></label><label class="flex flex-1 items-center gap-1">Name <input class="ov-field flex-1" bind:value={name} /></label></div>
  <Button class="self-start" size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="select-do">Choose</Button>
</form>
