<script lang="ts">
  // The overlay layers: the run values drawn over the picture, top of the list
  // on top. A layer is one line: whether it is drawn, its colour, its name.
  // How it is drawn, its group and its opacity are one click away.
  // Presentation only (`viewer/layers.ts`): nothing here changes the workflow
  // or is saved with it.
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import ArrowUp from '@lucide/svelte/icons/arrow-up';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import Lock from '@lucide/svelte/icons/lock';
  import LockOpen from '@lucide/svelte/icons/lock-open';
  import Type from '@lucide/svelte/icons/type';
  import X from '@lucide/svelte/icons/x';
  import type { LineStyle } from '$lib/bindings/LineStyle';
  import type { AppModel } from '$lib/state/app.svelte';
  import { filterLayers, groupsOf } from '$lib/viewer/layers';

  let { model, picked = [] }: { model: AppModel; picked?: readonly string[] } = $props();
  let filter = $state('');
  /** The layer whose details are open. */
  let open = $state<string | null>(null);
  // Listed top first, as they are stacked on the image.
  const listed = $derived(filterLayers([...model.layers].reverse(), filter));
  const groups = $derived(groupsOf(model.layers));
  const number = (event: Event) => Number((event.currentTarget as HTMLInputElement).value);
</script>

<div class="px-2 py-1.5 text-[11px]" data-testid="overlay-layers">
  <div class="flex h-6 items-center gap-1">
    <span class="mr-auto pl-1 text-xs font-semibold">Overlays</span>
    <input
      type="range"
      min="0"
      max="1"
      step="0.05"
      class="w-20"
      value={model.overlayOpacity}
      oninput={(e) => (model.overlayOpacity = number(e))}
      aria-label="Opacity of all overlays"
      title="Opacity of every layer"
    />
    <button
      class="tool"
      class:off={model.overlayLabelsHidden}
      aria-label="Labels of all overlays"
      aria-pressed={!model.overlayLabelsHidden}
      title="The text of the shapes (labels, names of axes) on every layer, also on the overlays of the selected node"
      onclick={() => (model.overlayLabelsHidden = !model.overlayLabelsHidden)}
      data-testid="layers-hide-labels"><Type class="size-3.5" /></button
    >
    <button
      class="tool"
      class:off={model.overlaysHidden}
      aria-label="All overlays"
      aria-pressed={!model.overlaysHidden}
      title="Every overlay; each layer keeps its own visibility"
      onclick={() => (model.overlaysHidden = !model.overlaysHidden)}
      data-testid="layers-hide-all">{#if model.overlaysHidden}<EyeOff class="size-3.5" />{:else}<Eye class="size-3.5" />{/if}</button
    >
  </div>
  {#if model.layers.length > 3}
    <input class="my-1 h-6 w-full rounded-md bg-field px-2" placeholder="Find a layer" bind:value={filter} aria-label="Filter layers" data-testid="layers-filter" />
  {/if}
  {#if groups.length > 0}
    <div class="flex flex-wrap items-center gap-1 px-1 py-1" data-testid="layer-groups">
      {#each groups as group (group)}
        {@const shown = !model.hiddenGroups.includes(group)}
        <button
          class="flex items-center gap-1 rounded-full bg-field px-2 py-0.5"
          class:opacity-50={!shown}
          aria-label="Show group {group}"
          aria-pressed={shown}
          title="Shows or hides every layer of the group"
          onclick={() => model.toggleGroup(group)}
          data-testid="group-{group}">{#if shown}<Eye class="size-3" />{:else}<EyeOff class="size-3" />{/if}{group}</button
        >
      {/each}
    </div>
  {/if}
  {#if model.layers.length === 0}
    <div class="px-1 pb-1 text-muted-foreground">What the selected node found is drawn. An output stays drawn with “Overlay” in the properties.</div>
  {/if}
  {#each listed as layer, index (layer.key)}
    {@const on = layer.visible && (model.overlayAlone === null || model.overlayAlone === layer.key)}
    <div class="layer" class:picked={picked.includes(layer.key)} data-testid="layer-{layer.key}">
      <div class="flex h-7 items-center gap-1">
        <button
          class="tool"
          class:off={!on}
          aria-label="Show {layer.key}"
          aria-pressed={layer.visible}
          title={model.overlayAlone === layer.key ? 'Alone for now: Alt and a click bring the others back' : 'Drawn or not. Alt and a click: this one alone, for now'}
          onclick={(e) => {
            if (e.altKey) model.overlayAlone = model.overlayAlone === layer.key ? null : layer.key;
            else if (model.overlayAlone !== null) model.overlayAlone = null;
            else model.setLayer(layer.key, { visible: !layer.visible });
          }}>{#if on}<Eye class="size-3.5" />{:else}<EyeOff class="size-3.5" />{/if}</button
        >
        <input
          type="color"
          class="size-4 shrink-0 cursor-pointer rounded-sm border-0 bg-transparent p-0"
          value={layer.style.color}
          oninput={(e) => model.setLayer(layer.key, { style: { color: e.currentTarget.value } })}
          aria-label="Colour of {layer.key}"
        />
        <button
          class="flex min-w-0 flex-1 items-center gap-1 self-stretch pl-1 text-left"
          class:opacity-50={!on || model.hiddenGroups.includes(layer.group)}
          title="{layer.key}: how it is drawn"
          aria-label="More about {layer.key}"
          aria-expanded={open === layer.key}
          onclick={() => (open = open === layer.key ? null : layer.key)}
        >
          <span class="min-w-0 truncate font-mono">{layer.key}</span>
          <ChevronRight class="size-3 shrink-0 text-muted-foreground transition-transform {open === layer.key ? 'rotate-90' : ''}" />
        </button>
        <button class="tool quiet" disabled={index === 0} onclick={() => model.moveLayer(layer.key, 1)} aria-label="Raise {layer.key}" title="Draw above the layer over it"><ArrowUp class="size-3" /></button>
        <button class="tool quiet" disabled={index === listed.length - 1} onclick={() => model.moveLayer(layer.key, -1)} aria-label="Lower {layer.key}" title="Draw below the layer under it"
          ><ArrowDown class="size-3" /></button
        >
        <button
          class="tool"
          class:quiet={!layer.locked}
          onclick={() => model.setLayer(layer.key, { locked: !layer.locked })}
          aria-label="{layer.locked ? 'Unlock' : 'Lock'} {layer.key}"
          aria-pressed={layer.locked}
          title={layer.locked ? 'Locked: drawn, but a click does not pick it' : 'Lock: a click will not pick it'}
          >{#if layer.locked}<Lock class="size-3" />{:else}<LockOpen class="size-3" />{/if}</button
        >
        <button class="tool quiet" onclick={() => model.removeLayer(layer.key)} aria-label="Remove layer {layer.key}" title="Stop drawing this value"><X class="size-3" /></button>
      </div>
      {#if open === layer.key}
        <div class="grid grid-cols-[4rem_1fr] items-center gap-x-2 gap-y-1 pt-0.5 pr-1 pb-2 pl-8 text-muted-foreground">
          <span>Opacity</span>
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            value={layer.style.opacity}
            oninput={(e) => model.setLayer(layer.key, { style: { opacity: number(e) } })}
            aria-label="Opacity of {layer.key}"
          />
          <span>Line</span>
          <span class="flex gap-1">
            <input
              type="number"
              class="h-6 w-12 rounded-md bg-field px-1.5 text-foreground"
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
              class="ov-select h-6 flex-1"
              value={layer.style.line ?? 'solid'}
              onchange={(e) => model.setLayer(layer.key, { style: { line: e.currentTarget.value as LineStyle } })}
              aria-label="Line style of {layer.key}"
              title="How lines are stroked; a style the workflow sets wins"
            >
              <option value="solid">solid</option>
              <option value="dashed">dashed</option>
              <option value="dotted">dotted</option>
            </select>
          </span>
          <span>Shapes</span>
          <span class="flex gap-3 text-foreground">
            <label class="flex items-center gap-1" title="Fill closed shapes; a fill the workflow sets wins">
              <input type="checkbox" checked={layer.style.fill ?? false} onchange={(e) => model.setLayer(layer.key, { style: { fill: e.currentTarget.checked } })} aria-label="Fill {layer.key}" />filled
            </label>
            <label class="flex items-center gap-1" title="The text of this layer: its labels and names of axes">
              <input type="checkbox" checked={layer.style.labels ?? true} onchange={(e) => model.setLayer(layer.key, { style: { labels: e.currentTarget.checked } })} aria-label="Labels of {layer.key}" />labels
            </label>
          </span>
          <span>Group</span>
          <input
            class="h-6 min-w-0 rounded-md bg-field px-1.5 text-foreground"
            placeholder="none"
            value={layer.group}
            onchange={(e) => model.setLayer(layer.key, { group: e.currentTarget.value })}
            aria-label="Group of {layer.key}"
            title="Layers of one group are shown and hidden together"
          />
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .layer {
    border-radius: var(--radius-md);
    padding: 0 2px;
  }
  .layer:hover {
    background: color-mix(in oklch, var(--accent) 60%, transparent);
  }
  .layer.picked {
    background: color-mix(in oklch, var(--primary) 14%, transparent);
  }
  .tool {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: calc(var(--spacing) * 5.5);
    border-radius: 6px;
  }
  .tool:hover {
    background: var(--accent);
  }
  .tool:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -1px;
  }
  .tool.off {
    color: var(--muted-foreground);
    opacity: 0.7;
  }
  .tool.quiet {
    color: var(--muted-foreground);
    opacity: 0;
  }
  .layer:hover .tool.quiet,
  .layer:focus-within .tool.quiet {
    opacity: 1;
  }
  .layer .tool.quiet:disabled {
    opacity: 0.25;
  }
</style>
