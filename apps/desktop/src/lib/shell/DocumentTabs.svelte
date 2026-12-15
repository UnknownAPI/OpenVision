<script lang="ts">
  // The open workflows, in the bar at the top of the window. The name of the one
  // shown opens what can be done with its file; a tab is taken along by the hand
  // to another place in the row.
  import Columns2 from '@lucide/svelte/icons/columns-2';
  import FlaskConical from '@lucide/svelte/icons/flask-conical';
  import X from '@lucide/svelte/icons/x';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import { withKeys } from './commands';
  import { tabPlace } from './drops';
  import FileMenu from './FileMenu.svelte';
  import type { Workbench } from './workbench.svelte';

  let { bench }: { bench: Workbench } = $props();
  const name = (model: AppModel) => (model.experimentOf ? fileName(model.experimentOf).replace(/\.ovexp\.json$/, '') : fileName(model.doc?.path ?? null).replace(/\.ovflow\.json$/, ''));
  /** Two files of one name are told apart by their folder. */
  const folder = (model: AppModel) => {
    const same = bench.documents.filter((other) => name(other) === name(model)).length > 1;
    return same ? (model.doc?.path?.split(/[\\/]/).at(-2) ?? '') : '';
  };

  let row: HTMLElement;
  let carried = $state.raw<AppModel | null>(null);
  let from = 0;
  let held: AppModel | null = null;
  function down(event: PointerEvent, model: AppModel) {
    if (event.button === 1) event.preventDefault();
    if (event.button !== 0) return;
    held = model;
    from = event.clientX;
    bench.show(model);
  }
  function move(event: PointerEvent) {
    if (!held || (carried === null && Math.abs(event.clientX - from) < 5)) return;
    if (carried === null) row.setPointerCapture(event.pointerId);
    carried = held;
    const middles = [...row.querySelectorAll<HTMLElement>('[role=tab]')].map((tab) => tab.getBoundingClientRect()).map((box) => box.x + box.width / 2);
    const here = bench.documents.indexOf(held);
    const to = middles.filter((middle, i) => i !== here && middle < event.clientX).length;
    if (to !== here) bench.move(held, to);
  }
  function up() {
    held = null;
    carried = null;
  }
  function key(event: KeyboardEvent) {
    const by = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (by === 0) return;
    event.preventDefault();
    bench.turn(by);
    requestAnimationFrame(() => row.querySelector<HTMLElement>('[aria-selected=true]')?.focus());
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="row" role="tablist" aria-label="Open workflows" data-testid="document-tabs" bind:this={row} onpointermove={move} onpointerup={up} onpointercancel={up} onkeydown={key}>
  {#each bench.documents as model (model)}
    {@const on = model === bench.active}
    <div class="one ov-place" use:carry.takes={tabPlace(model)} class:on class:there={bench.panes.includes(model)} class:carried={model === carried}>
      {#if on}
        <FileMenu {model} tab folder={folder(model)} onpointerdown={(event) => down(event, model)} />
      {:else}
        <button
          class="ov-tab-name"
          role="tab"
          aria-selected="false"
          tabindex="-1"
          title={model.experimentOf ? `Experiment, kept in ${model.experimentOf}` : (model.doc?.path ?? 'Not saved yet')}
          onpointerdown={(event) => down(event, model)}
          onauxclick={(event) => event.button === 1 && void bench.close(model)}
          onclick={() => bench.show(model)}
        >
          {#if model.experimentOf}<FlaskConical class="size-3.5 shrink-0 text-primary" aria-label="Experiment" />{/if}
          <span class="truncate">{name(model)}</span>{#if folder(model)}<span class="truncate text-muted-foreground">{folder(model)}</span>{/if}
          {#if model.running}<span class="ov-dot running" title="Running"></span>{:else if model.doc?.dirty}<span class="ov-dot" title="Not saved"></span>{/if}
        </button>
      {/if}
      {#if bench.documents.length > 1}<button class="close" title={withKeys(bench.shell, 'file.close', 'Close')} aria-label="Close {name(model)}" onclick={() => void bench.close(model)}><X size={12} /></button>{/if}
    </div>
  {/each}
  {#if bench.documents.length > 1}<button class="beside" title={bench.panes.length === 2 ? 'Close split view (Ctrl+\\)' : 'Split view (Ctrl+\\)'} aria-label="Split view" aria-pressed={bench.panes.length === 2} onclick={() => bench.split()} data-testid="split"><Columns2 size={14} /></button>{/if}
</div>

<style>
  .row {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: var(--radius-xl);
    min-width: 0;
    touch-action: none;
  }
  .one {
    flex: 0 1 auto;
    min-width: 64px;
    max-width: 220px;
    display: flex;
    align-items: center;
    height: 28px;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
    transition: background var(--motion-press) var(--ease), color var(--motion-press) var(--ease);
  }
  .one:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .one.there {
    color: var(--foreground);
  }
  .one.on {
    background: var(--field);
    color: var(--foreground);
    font-weight: 600;
  }
  .one.carried {
    box-shadow: var(--shadow-small);
  }
  .row :global(.ov-tab-name) {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    padding: 0 6px 0 10px;
    font-size: var(--text-xs);
    text-align: left;
  }
  .row :global(.ov-dot) {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--primary);
  }
  .row :global(.ov-dot.running) {
    background: var(--success);
  }
  .close {
    flex: none;
    display: flex;
    padding: 4px;
    margin-right: 4px;
    border-radius: 6px;
    opacity: 0;
  }
  .one:hover .close,
  .one.on .close,
  .close:focus-visible {
    opacity: 0.7;
  }
  .close:hover {
    opacity: 1 !important;
    background: var(--accent);
  }
  .beside {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    margin-left: auto;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .beside:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .beside[aria-pressed='true'] {
    color: var(--primary);
  }
</style>
