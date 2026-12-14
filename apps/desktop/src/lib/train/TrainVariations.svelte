<script lang="ts">
  // Variations of the training pictures. Every step is a transformation an
  // extension contributes; what it may not do to these parts is said here.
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
  <summary class="cursor-pointer">Variations of the training pictures ({steps.length === 0 ? 'none' : `${value!.copies} of each`})</summary>
  <div class="mt-1 flex flex-col gap-2">
    <p class="text-muted-foreground">They are more pictures, not more parts, and are never made of what is validated or tested with. Take only what can happen to these parts: a turned or mirrored part may be another one.</p>
    {#each steps as s, i (i)}
      {@const t = known.find((k) => k.id === s.transformation)}
      <div class="flex flex-col gap-1 border p-2 rounded-md">
        <div class="flex items-center gap-2">
          <span class="font-medium">{t?.title ?? s.transformation}</span>
          <label>in <input type="number" min="0.01" max="1" step="any" class="ov-select w-16" value={s.probability ?? 1} onchange={(e) => set(i, { ...s, probability: Number(e.currentTarget.value) })} /> of the cases</label>
          <Button class="ml-auto" size="xs" variant="ghost" onclick={() => change(steps.filter((_, j) => j !== i))}>Remove</Button>
        </div>
        {#if t}
          <div class="grid gap-1 md:grid-cols-2">
            <Parameters fields={t.parameters} values={s.parameters} onchange={(id, v) => set(i, { ...s, parameters: withValue(s.parameters, id, v) })} />
            {#each t.parameters.filter((p) => p.kind === 'number') as p (p.id)}
              {@const now = s.ranges?.[p.id]}
              <label class="flex items-center gap-2"><span class="w-32 shrink-0 truncate">{p.name}, at random</span><input class="ov-select flex-1" value={now ? `${now[0]} to ${now[1]}` : ''} placeholder="from to" onchange={(e) => range(i, p.id, e.currentTarget.value)} data-testid="variation-{i}-{p.id}" /></label>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
    <div class="flex flex-wrap items-center gap-3">
      <select class="ov-select" value="" aria-label="Add a step" data-testid="train-variation-add" onchange={(e) => {
          if (e.currentTarget.value) change([...steps, { transformation: e.currentTarget.value, parameters: {} }]);
          e.currentTarget.value = '';
        }}>
        <option value="">add a step…</option>{#each known as k (k.id)}<option value={k.id} title={k.description}>{k.title}</option>{/each}
      </select>
      {#if value}
        <label>Variations of every picture <input type="number" min="1" max="50" class="ov-select w-16" value={value.copies} onchange={(e) => onchange({ ...value, copies: Math.max(1, Math.round(Number(e.currentTarget.value))) })} data-testid="train-copies" /></label>
        <label>Seed <input type="number" class="ov-select w-16" value={value.recipe.seed} onchange={(e) => onchange({ ...value, recipe: { ...value.recipe, seed: Number(e.currentTarget.value) } })} /></label>
      {/if}
    </div>
  </div>
</details>
