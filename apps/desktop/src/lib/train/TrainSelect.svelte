<script lang="ts">
  // Chooses the samples a person looks at next. How they are rated comes
  // from selectors extensions contribute; what is locked or kept for tests
  // is never among them.
  import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
  import type { Spread } from '$lib/bindings/training/Spread';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { TrainAsk } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import Parameters from '$lib/data/Parameters.svelte';
  import { withValue } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';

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
  let study = $state('');
  let wrong = $state<ResultFilter['is'][]>(['missed', 'false_finding', 'wrong_label']);

  const selector = $derived(train.selectors.find((s) => s.id === by));
  const usual = $derived(Object.fromEntries((selector?.parameters ?? []).map((p) => [p.id, p.default])));
  const needsModel = $derived(selector?.needs.some((n) => n !== 'vectors') ?? false);
  const needsSecond = $derived(selector?.needs.includes('second_opinion') ?? false);
  const ready = $derived(budget > 0 && (!needsModel || first !== '') && (!needsSecond || second !== ''));
  const WRONG: [ResultFilter['is'], string][] = [
    ['missed', 'missed something'],
    ['false_finding', 'found what is not there'],
    ['wrong_label', 'said the wrong class'],
    ['false_acceptance', 'accepted a bad part'],
    ['false_rejection', 'rejected a good part'],
    ['wrong_text', 'read something else'],
    ['undecided', 'did not decide'],
  ];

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
  <p class="text-muted-foreground">Which samples teach a model the most is a guess a comparison with random ones has to confirm. Locked samples and parts kept for tests are never chosen.</p>
  <label class={row}><span class={label}>How many</span><input type="number" min="1" class="ov-select w-20" bind:value={budget} data-testid="select-budget" /></label>
  <label class={row}><span class={label}>Among</span>
    <select class="ov-select" bind:value={among} data-testid="select-among">
      <option value="">all samples that are not annotated</option><option value="filter">what the filter under “Samples” finds</option>
      {#each partitions.filter((p) => !p.locked && p.role !== 'test') as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
    </select>
  </label>
  <label class={row}><span class={label}>Rated by</span>
    <select class="ov-select" bind:value={by} onchange={() => (parameters = {})} data-testid="select-by"><option value="">nothing: at random</option>{#each train.selectors as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</select>
  </label>
  {#if selector}
    <p class="ov-text text-muted-foreground">{selector.description} {selector.limitations.join(' ')}</p>
    <Parameters fields={selector.parameters} values={parameters} {usual} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
  {/if}
  <label class={row}><span class={label}>The model asked</span>
    <select class="ov-select" bind:value={first} data-testid="select-model"><option value="">{needsModel ? 'choose one…' : 'none'}</option>{#each models as m (m.id)}<option value={m.id}>{m.id} · {m.model} {m.version}</option>{/each}</select>
  </label>
  {#if needsSecond}
    <label class={row}><span class={label}>And another one</span><select class="ov-select" bind:value={second} data-testid="select-second"><option value="">choose one…</option>{#each models.filter((m) => m.id !== first) as m (m.id)}<option value={m.id}>{m.id} · {m.model} {m.version}</option>{/each}</select></label>
  {/if}
  <label class={row}><span class={label}>Unlike each other</span>
    <select class="ov-select" bind:value={spread} data-testid="select-spread"><option value="">not looked at</option><option value="farthest">as far apart as possible</option><option value="groups">one of every group of alike ones</option></select>
  </label>
  <label class={row}><span class={label}>Nearly the same ones</span><input type="checkbox" bind:checked={repeats} />may be chosen, too</label>
  {#if data.evaluate.list.studies.length > 0}
    <label class={row}><span class={label}>Only what went wrong</span><select class="ov-select" bind:value={study} data-testid="select-study"><option value="">—</option>{#each data.evaluate.list.studies as s (s.id)}<option value={s.id}>in {s.id} · {s.definition.name}</option>{/each}</select></label>
    {#if study}
      <div class="flex flex-wrap gap-3 pl-36">{#each WRONG as [is, title] (is)}<label class="flex items-center gap-1"><input type="checkbox" checked={wrong.includes(is)} onchange={(e) => (wrong = e.currentTarget.checked ? [...wrong, is] : wrong.filter((w) => w !== is))} />{title}</label>{/each}</div>
    {/if}
  {/if}
  <div class="flex gap-3"><label>Seed <input type="number" class="ov-select w-16" bind:value={seed} /></label><label class="flex flex-1 items-center gap-1">Name <input class="ov-select flex-1" bind:value={name} /></label></div>
  <Button class="self-start" size="sm" type="submit" disabled={!ready || data.busy !== null} data-testid="select-do">Choose</Button>
</form>
