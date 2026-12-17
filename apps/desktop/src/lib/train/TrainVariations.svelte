<script lang="ts">
  // Variations of the training pictures. Every step is a transformation an
  // extension contributes; what it may not do to these parts is said here.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Augmentation } from '$lib/bindings/data/Augmentation';
  import type { Step } from '$lib/bindings/data/Step';
  import { Button } from '$lib/components/ui/button';
  import Parameters from '$lib/data/Parameters.svelte';
  import { withValue } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, value, onchange }: { data: DataModel; value: Augmentation | undefined; onchange: (value: Augmentation | undefined) => void } = $props();
  const known = $derived(data.contributions.filter((c) => c.kind === 'transformation'));
  const steps = $derived(value?.recipe.steps ?? []);

  function change(next: Step[]): void {
    const recipe = value?.recipe ?? { steps: [], seed: 1, forbidden: [], directional: [], required: [] };
    onchange(next.length === 0 ? undefined : { copies: value?.copies ?? 1, recipe: { ...recipe, steps: next } });
  }
  const set = (i: number, step: Step) => change(steps.map((s, j) => (j === i ? step : s)));
  /** `-5 to 5`, or nothing for a value that stays the same. */
  function range(i: number, id: string, text: string): void {
    const { [id]: _, ...ranges } = steps[i]!.ranges ?? {};
    const found = /^\s*(-?[\d.]+)\s*(?:to|–|\.\.)\s*(-?[\d.]+)\s*$/.exec(text);
    const both = found ? ([Number(found[1]), Number(found[2])] as [number, number]) : null;
    set(i, { ...steps[i]!, ranges: both ? { ...ranges, [id]: both } : ranges });
  }
</script>

<details data-testid="train-variations">
  <summary class="flex items-center gap-2 py-1">Data augmentation<span class="ml-auto text-muted-foreground">{steps.length === 0 ? 'None' : `${steps.length} ${steps.length === 1 ? 'step' : 'steps'}, ${value!.copies} variants per image`}</span></summary>
  <div class="mt-1 flex flex-col gap-2">
    <p class="text-muted-foreground">Applied to training images only, never to validation or test data. Use only variations that can occur in production; a mirrored part may be a different part.</p>
    {#each steps as s, i (i)}
      {@const t = known.find((k) => k.id === s.transformation)}
      <div class="flex flex-col gap-1 rounded-md bg-muted p-2">
        <div class="flex items-center gap-2">
          <span class="font-medium">{t?.title ?? s.transformation}</span>
          <label class="flex items-center gap-1.5 text-muted-foreground">Probability <NumberField min={0.01} max={1} step={0.05} class="w-20" label="Probability of {t?.title ?? s.transformation}" value={s.probability ?? 1} onchange={(n) => set(i, { ...s, probability: n })} /></label>
          <Button class="ml-auto" size="xs" variant="ghost" onclick={() => change(steps.filter((_, j) => j !== i))}>Remove</Button>
        </div>
        {#if t}
          <div class="grid gap-1 md:grid-cols-2">
            <Parameters fields={t.parameters} values={s.parameters} onchange={(id, v) => set(i, { ...s, parameters: withValue(s.parameters, id, v) })} />
            {#each t.parameters.filter((p) => p.kind === 'number') as p (p.id)}
              {@const now = s.ranges?.[p.id]}
              <label class="ov-row" title="A random value from this range is used for every image"><span class="truncate">{p.name}, random range</span><input class="ov-field" value={now ? `${now[0]} to ${now[1]}` : ''} placeholder="e.g. -5 to 5" onchange={(e) => range(i, p.id, e.currentTarget.value)} data-testid="variation-{i}-{p.id}" /></label>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
    <div class="flex flex-wrap items-center gap-3">
      <Select value="" aria-label="Add augmentation" data-testid="train-variation-add" onchange={(e) => {
          if (e.currentTarget.value) change([...steps, { transformation: e.currentTarget.value, parameters: {} }]);
          e.currentTarget.value = '';
        }}>
        <option value="">Add augmentation</option>{#each known as k (k.id)}<option value={k.id} title={k.description}>{k.title}</option>{/each}
      </Select>
      {#if value}
        <label>Variants per image <NumberField min={1} max={50} whole class="w-16" value={value.copies} onchange={(n) => onchange({ ...value, copies: n })} testid="train-copies" /></label>
        <label>Seed <NumberField whole class="w-16" value={value.recipe.seed} onchange={(n) => onchange({ ...value, recipe: { ...value.recipe, seed: n } })} /></label>
      {/if}
    </div>
  </div>
</details>
