<script lang="ts">
  // The open workflows, only there when there is more than one. A tab is taken
  // along by the hand to another place in the row.
  import Columns2 from '@lucide/svelte/icons/columns-2';
  import X from '@lucide/svelte/icons/x';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import { withKeys } from './commands';
  import { tabPlace } from './drops';
  import type { Workbench } from './workbench.svelte';

  let { bench }: { bench: Workbench } = $props();
  const name = (model: AppModel) => fileName(model.doc?.path ?? null).replace(/\.ovflow\.json$/, '');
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
<div class="ov-sheet row" role="tablist" aria-label="Open workflows" data-testid="document-tabs" bind:this={row} onpointermove={move} onpointerup={up} onpointercancel={up} onkeydown={key}>
  {#each bench.documents as model (model)}
    {@const on = model === bench.active}
    <div class="one ov-place" use:carry.takes={tabPlace(model)} class:on class:there={bench.panes.includes(model)} class:carried={model === carried}>
      <button
        class="name"
        role="tab"
        aria-selected={on}
        tabindex={on ? 0 : -1}
        title={model.doc?.path ?? 'Not saved yet'}
        onpointerdown={(event) => down(event, model)}
        onauxclick={(event) => event.button === 1 && void bench.close(model)}
        onclick={() => bench.show(model)}
      >
        <span class="truncate">{name(model)}</span>{#if folder(model)}<span class="truncate text-muted-foreground">{folder(model)}</span>{/if}
        {#if model.running}<span class="dot running" title="Running"></span>{:else if model.doc?.dirty}<span class="dot" title="Not saved"></span>{/if}
      </button>
      <button class="close" title={withKeys(bench.shell, 'file.close', 'Close')} aria-label="Close {name(model)}" onclick={() => void bench.close(model)}><X size={12} /></button>
    </div>
  {/each}
  <button class="beside" title={bench.panes.length === 2 ? 'One workflow (Ctrl+\\)' : 'Two workflows beside each other (Ctrl+\\)'} aria-label="Two workflows beside each other" aria-pressed={bench.panes.length === 2} onclick={() => bench.split()} data-testid="split"><Columns2 size={14} /></button>
</div>

<style>
  .row {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: var(--radius-xl);
    max-width: 100%;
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
  .name {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    padding-left: 10px;
    font-size: 12px;
    text-align: left;
  }
  .dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--primary);
  }
  .dot.running {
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
