<script lang="ts">
  // The overlay layer manager: the run values drawn over the image, in
  // drawing order (top of the list is drawn last, on top), with visibility
  // and style. Presentation only (`viewer/layers.ts`): nothing here changes
  // the workflow or is saved with it.
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import ArrowUp from '@lucide/svelte/icons/arrow-up';
  import X from '@lucide/svelte/icons/x';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, picked = null }: { model: AppModel; picked?: string | null } = $props();
  // Listed top first, as they are stacked on the image.
  const listed = $derived([...model.layers].reverse());
  const number = (event: Event) => Number((event.currentTarget as HTMLInputElement).value);
</script>

<div class="border-b bg-panel px-2 py-1 text-[11px]" data-testid="overlay-layers">
  <div class="flex items-center gap-2 pb-1">
    <span class="font-semibold">Overlay layers</span>
    <label class="flex items-center gap-1" title="Hides every overlay; each layer keeps its own visibility">
      <input type="checkbox" checked={model.overlaysHidden} onchange={(e) => (model.overlaysHidden = e.currentTarget.checked)} data-testid="layers-hide-all" />
      hide all
    </label>
    <label class="flex items-center gap-1" title="Opacity of every layer">
      opacity
      <input
        type="range"
        min="0"
        max="1"
        step="0.05"
        class="w-20"
        value={model.overlayOpacity}
        oninput={(e) => (model.overlayOpacity = number(e))}
        aria-label="Opacity of all overlays"
      />
    </label>
  </div>
  {#if listed.length === 0}
    <div class="text-muted-foreground">
      The selected node's overlays are drawn. Add a layer with the eye button of an output in the inspector.
    </div>
  {/if}
  {#each listed as layer, index (layer.key)}
    <div class="flex items-center gap-1.5 py-0.5" class:bg-accent={layer.key === picked} data-testid="layer-{layer.key}">
      <input
        type="checkbox"
        checked={layer.visible}
        onchange={(e) => model.setLayer(layer.key, { visible: e.currentTarget.checked })}
        aria-label="Show {layer.key}"
      />
      <span class="min-w-0 flex-1 truncate font-mono" title={layer.key}>{layer.key}</span>
      <input
        type="color"
        class="h-4 w-6 cursor-pointer border-0 bg-transparent p-0"
        value={layer.style.color}
        oninput={(e) => model.setLayer(layer.key, { style: { color: e.currentTarget.value } })}
        aria-label="Colour of {layer.key}"
      />
      <input
        type="number"
        class="h-5 w-10 rounded border bg-background px-1"
        min="0.5"
        max="8"
        step="0.5"
        value={layer.style.width}
        oninput={(e) => {
          const width = number(e);
          if (width >= 0.5 && width <= 8) model.setLayer(layer.key, { style: { width } });
        }}
        title="Line width in screen pixels"
        aria-label="Line width of {layer.key}"
      />
      <input
        type="range"
        min="0"
        max="1"
        step="0.05"
        class="w-14"
        value={layer.style.opacity}
        oninput={(e) => model.setLayer(layer.key, { style: { opacity: number(e) } })}
        aria-label="Opacity of {layer.key}"
      />
      <button class="disabled:opacity-30" disabled={index === 0} onclick={() => model.moveLayer(layer.key, 1)} aria-label="Raise {layer.key}" title="Draw above the layer over it"
        ><ArrowUp class="size-3" /></button
      >
      <button
        class="disabled:opacity-30"
        disabled={index === listed.length - 1}
        onclick={() => model.moveLayer(layer.key, -1)}
        aria-label="Lower {layer.key}"
        title="Draw below the layer under it"><ArrowDown class="size-3" /></button
      >
      <button onclick={() => model.removeLayer(layer.key)} aria-label="Remove layer {layer.key}" title="Stop drawing this value"><X class="size-3" /></button>
    </div>
  {/each}
</div>
