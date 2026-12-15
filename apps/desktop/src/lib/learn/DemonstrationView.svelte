<script lang="ts">
  // What one value does to a picture, carried out by the same nodes as any
  // inspection. The workflow one has open has no part in it.
  import { Slider } from '$lib/components/ui/field';
  import { onDestroy } from 'svelte';
  import type { Demonstration } from '$lib/bindings/Demonstration';
  import type { DemonstrationShown } from '$lib/backend/api';
  import type { Preview } from '$lib/backend/preview';
  import { toBackendError } from '$lib/backend/api';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, id, demo, unavailable }: { model: AppModel; id: string; demo: Demonstration; unavailable: string | null } = $props();

  let value = $state(0);
  let shown = $state.raw<DemonstrationShown | null>(null);
  let problem = $state<string | null>(null);
  let before: HTMLCanvasElement | undefined = $state();
  let after: HTMLCanvasElement | undefined = $state();
  let begun = false;
  let gone = false;
  onDestroy(() => (gone = true));

  // One at a time, and always the last one asked for: what is shown belongs to
  // the value that stands beside it.
  let working = false;
  async function show() {
    if (working) return;
    working = true;
    try {
      for (let asked: number | null = null; asked !== value && !gone; ) {
        asked = value;
        const made = await model.backend.demonstrate(id, asked);
        const pictures = await Promise.all([made.before, made.after].map((image) => model.backend.fetchLearning(image.handle, 640)));
        if (gone) return;
        shown = made;
        problem = null;
        paint(before, pictures[0]!);
        paint(after, pictures[1]!);
      }
    } catch (e) {
      problem = toBackendError(e).message;
    } finally {
      working = false;
    }
  }
  function paint(canvas: HTMLCanvasElement | undefined, p: Preview) {
    if (!canvas || typeof ImageData === 'undefined') return;
    canvas.width = p.width;
    canvas.height = p.height;
    canvas.getContext('2d')?.putImageData(new ImageData(new Uint8ClampedArray(p.pixels), p.width, p.height), 0, 0);
  }
  $effect(() => {
    if (begun || unavailable) return;
    begun = true;
    value = demo.start;
    void show();
  });
</script>

<div class="rounded-lg bg-field p-2" role="group" aria-label="Try it: {demo.name}" data-testid="demonstration">
  {#if unavailable}
    <p class="text-muted-foreground">Not available here: {unavailable}</p>
  {:else}
    <canvas bind:this={after} class="mx-auto block w-full max-w-[30rem] rounded-md" aria-label="The result"></canvas>
    <label class="mt-2 flex items-center gap-2">
      <span class="shrink-0">{demo.name}</span>
      <Slider class="min-w-0 flex-1 accent-primary" min={demo.from} max={demo.to} step={demo.step} bind:value oninput={show} data-testid="demonstration-value" />
      <output class="min-w-12 shrink-0 text-right whitespace-nowrap tabular-nums">{value}{demo.unit ? ` ${demo.unit}` : ''}</output>
    </label>
    {#if shown}
      <dl class="mt-1 grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 text-[11px]" data-testid="demonstration-values">
        {#each Object.entries(shown.values) as [name, said] (name)}<dt class="text-muted-foreground">{name}</dt><dd class="tabular-nums">{said}</dd>{/each}
      </dl>
    {/if}
    {#if problem}<p class="mt-1 text-destructive" role="alert">{problem}</p>{/if}
    <p class="mt-1">{demo.look}</p>
    <details class="mt-1 text-muted-foreground"><summary>Input image</summary><canvas bind:this={before} class="mx-auto mt-1 block w-full max-w-[30rem] rounded-md" aria-label="Input image"></canvas>Synthetic image. The result is computed by OpenVision nodes.</details>
  {/if}
</div>
