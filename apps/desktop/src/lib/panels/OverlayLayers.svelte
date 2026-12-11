<script lang="ts">
  // The overlay layer manager: the run values drawn over the image, in
  // drawing order (top of the list is drawn last, on top), with visibility,
  // style, group and lock. Presentation only (`viewer/layers.ts`): nothing
  // here changes the workflow or is saved with it.
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import ArrowUp from '@lucide/svelte/icons/arrow-up';
  import Lock from '@lucide/svelte/icons/lock';
  import LockOpen from '@lucide/svelte/icons/lock-open';
  import X from '@lucide/svelte/icons/x';
  import type { LineStyle } from '$lib/bindings/LineStyle';
  import type { AppModel } from '$lib/state/app.svelte';
  import { filterLayers, groupsOf } from '$lib/viewer/layers';

  let { model, picked = [] }: { model: AppModel; picked?: readonly string[] } = $props();
  let filter = $state('');
  // Listed top first, as they are stacked on the image.
  const listed = $derived(filterLayers([...model.layers].reverse(), filter));
  const groups = $derived(groupsOf(model.layers));
  const number = (event: Event) => Number((event.currentTarget as HTMLInputElement).value);
</script>

<div class="border-b bg-panel px-2 py-1 text-[11px]" data-testid="overlay-layers">
  <div class="flex flex-wrap items-center gap-x-2 gap-y-1 pb-1">
    <span class="font-semibold">Overlay layers</span>
    <label class="flex items-center gap-1" title="Hides every overlay; each layer keeps its own visibility">
      <input type="checkbox" checked={model.overlaysHidden} onchange={(e) => (model.overlaysHidden = e.currentTarget.checked)} data-testid="layers-hide-all" />
      hide all
    </label>
    <label class="flex items-center gap-1" title="Draws the shapes without their text (labels, axis names) on every layer, also the selected node's overlays">
      <input type="checkbox" checked={model.overlayLabelsHidden} onchange={(e) => (model.overlayLabelsHidden = e.currentTarget.checked)} data-testid="layers-hide-labels" />
      no labels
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
    {#if model.layers.length > 3}
      <input class="h-5 w-24 rounded border bg-background px-1" placeholder="filter" bind:value={filter} aria-label="Filter layers" data-testid="layers-filter" />
    {/if}
  </div>
  {#if groups.length > 0}
    <div class="flex flex-wrap items-center gap-2 pb-1" data-testid="layer-groups">
      <span class="text-muted-foreground">groups</span>
      {#each groups as group (group)}
        <label class="flex items-center gap-1" title="Shows or hides every layer of the group">
          <input
            type="checkbox"
            checked={!model.hiddenGroups.includes(group)}
            onchange={() => model.toggleGroup(group)}
            aria-label="Show group {group}"
            data-testid="group-{group}"
          />
          {group}
        </label>
      {/each}
    </div>
  {/if}
  {#if model.layers.length === 0}
    <div class="text-muted-foreground">
      The selected node's overlays are drawn. Add a layer with the eye button of an output in the inspector.
    </div>
  {/if}
  {#each listed as layer, index (layer.key)}
    <div class="border-t py-0.5 first-of-type:border-t-0" class:bg-accent={picked.includes(layer.key)} data-testid="layer-{layer.key}">
     <div class="flex items-center gap-1.5">
      <input
        type="checkbox"
        checked={layer.visible}
        onchange={(e) => model.setLayer(layer.key, { visible: e.currentTarget.checked })}
        aria-label="Show {layer.key}"
      />
      <span class="min-w-0 flex-1 truncate font-mono" class:opacity-50={model.hiddenGroups.includes(layer.group)} title={layer.key}>{layer.key}</span>
      <button
        onclick={() => model.setLayer(layer.key, { locked: !layer.locked })}
        aria-label="{layer.locked ? 'Unlock' : 'Lock'} {layer.key}"
        aria-pressed={layer.locked}
        title={layer.locked ? 'Locked: drawn, but a click does not pick it' : 'Lock: a click will not pick it'}
        >{#if layer.locked}<Lock class="size-3" />{:else}<LockOpen class="size-3 opacity-50" />{/if}</button
      >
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
     <div class="flex flex-wrap items-center gap-1.5 pl-5">
      <input
        class="h-5 w-16 rounded border bg-background px-1"
        placeholder="group"
        value={layer.group}
        onchange={(e) => model.setLayer(layer.key, { group: e.currentTarget.value })}
        aria-label="Group of {layer.key}"
        title="Layers of one group are shown and hidden together"
      />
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
      <select
        class="ov-select h-5"
        value={layer.style.line ?? 'solid'}
        onchange={(e) => model.setLayer(layer.key, { style: { line: e.currentTarget.value as LineStyle } })}
        aria-label="Line style of {layer.key}"
        title="How lines are stroked; a style the workflow sets wins"
      >
        <option value="solid">solid</option>
        <option value="dashed">dashed</option>
        <option value="dotted">dotted</option>
      </select>
      <label class="flex items-center gap-0.5" title="Fill closed shapes; a fill the workflow sets wins">
        <input
          type="checkbox"
          checked={layer.style.fill ?? false}
          onchange={(e) => model.setLayer(layer.key, { style: { fill: e.currentTarget.checked } })}
          aria-label="Fill {layer.key}"
        />fill
      </label>
      <label class="flex items-center gap-0.5" title="Draw this layer's text: its labels and axis names">
        <input
          type="checkbox"
          checked={layer.style.labels ?? true}
          onchange={(e) => model.setLayer(layer.key, { style: { labels: e.currentTarget.checked } })}
          aria-label="Labels of {layer.key}"
        />labels
      </label>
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
     </div>
    </div>
  {/each}
</div>
