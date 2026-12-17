<script lang="ts">
  // Concept B, Canvas. The graph is the window. Everything else comes to it:
  // the tray and the project float when called, a sheet at the right holds
  // pictures, data and studies, and properties stand by the node chosen.
  import Blocks from '@lucide/svelte/icons/blocks';
  import Files from '@lucide/svelte/icons/files';
  import Image from '@lucide/svelte/icons/image';
  import Images from '@lucide/svelte/icons/images';
  import Maximize2 from '@lucide/svelte/icons/maximize-2';
  import Play from '@lucide/svelte/icons/play';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Search from '@lucide/svelte/icons/search';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import Doc from '../shared/Doc.svelte';
  import Explorer from '../shared/Explorer.svelte';
  import GraphView from '../shared/GraphView.svelte';
  import Problems from '../shared/Problems.svelte';
  import Props from '../shared/Props.svelte';
  import Samples from '../shared/Samples.svelte';
  import Sign from '../shared/Sign.svelte';
  import Tasks from '../shared/Tasks.svelte';
  import Tray from '../shared/Tray.svelte';
  import { graph } from '../shared/graph.svelte';
  import { problems } from '../shared/wrong.svelte';
  import { nameOf, OUTCOMES, runs } from '../shared/runs.svelte';
  import { shell } from '../shared/shell.svelte';

  let left = $state<'nodes' | 'project' | null>(null);
  let over = $state<'pictures' | 'problems' | null>(null);
  let wide = $state(460);
  let whole = $state(false);
  let sheet = $state(true);
  let on = $state('picture');
  const tabs = $derived(shell.tabs.filter((t) => t !== 'inspection'));
  const now = $derived(tabs.includes(on) ? on : tabs[0]);
  // What is opened from anywhere comes to the sheet; the graph is always there.
  $effect(() => { const t = shell.tab; untrack(() => { if (t && t !== 'inspection') { on = t; sheet = true; } else whole = false; }); });
  const outcome = $derived(OUTCOMES[runs.current.outputs.outcome]);
  function size(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const go = (m: PointerEvent) => { wide = Math.min(innerWidth - 420, Math.max(300, innerWidth - 12 - m.clientX)); };
    el.addEventListener('pointermove', go);
    el.addEventListener('pointerup', () => el.removeEventListener('pointermove', go), { once: true });
  }
  const flip = (id: 'nodes' | 'project') => (left = left === id ? null : id);
</script>

<div class="b">
  <div class="all"><GraphView start="end" /></div>
  <div class="float name">
    <button class="row" onclick={() => flip('project')}><span class="quiet">Parts line /</span><strong>Industrial inspection</strong></button>
    <button class="icon" aria-label="Undo" disabled={!graph.past.length} onclick={graph.undo}><Undo2 /></button>
    <button class="icon" aria-label="Redo" disabled={!graph.future.length} onclick={graph.redo}><Redo2 /></button>
  </div>
  {#if left}
    <section class="float left" aria-label={left}>
      <div class="head"><span class="grow">{left === 'nodes' ? 'Nodes' : 'Project'}</span><button class="icon" aria-label="Close" onclick={() => (left = null)}><X /></button></div>
      <div class="fill">{#if left === 'nodes'}<Tray />{:else}<Explorer />{/if}</div>
    </section>
  {/if}
  {#if graph.selected.size > 0}<section class="float props" style:right="{sheet && now ? wide + 24 : 12}px" aria-label="Properties"><Props /></section>{/if}
  {#if sheet && now}
    <section class="float sheet" class:whole style:width={whole ? '' : `${wide}px`} aria-label="Sheet">
      <div class="edge" role="separator" aria-orientation="vertical" onpointerdown={size}></div>
      <div class="tabs" role="tablist">
        {#each tabs as id (id)}<button role="tab" aria-selected={id === now} class:on={id === now} onclick={() => (on = id)}><Sign kind={shell.thing(id).kind} /><span class="cut">{shell.thing(id).name}</span></button>{/each}
        <span class="grow"></span>
        <button class="icon" class:on={whole} aria-label="Whole window" onclick={() => (whole = !whole)}><Maximize2 /></button>
        <button class="icon" aria-label="Close" onclick={() => (sheet = false)}><X /></button>
      </div>
      <div class="fill">{#key now}<Doc id={now} />{/key}</div>
    </section>
  {/if}
  {#if over === 'pictures'}<section class="float over"><Samples strip /></section>{/if}
  {#if over === 'problems'}<section class="float over wrong"><Problems /></section>{/if}
  <div class="float island" role="toolbar" aria-label="Tools">
    <button class="icon" class:on={left === 'nodes'} title="Nodes" aria-label="Nodes" onclick={() => flip('nodes')} data-testid="rail-nodes"><Blocks /></button>
    <button class="icon" class:on={left === 'project'} title="Project" aria-label="Project" onclick={() => flip('project')}><Files /></button>
    <button class="icon" class:on={sheet} title="Picture and data" aria-label="Sheet" onclick={() => (sheet = !sheet)}><Image /></button>
    <button class="icon" class:on={over === 'pictures'} title="Pictures of the dataset" aria-label="Pictures" onclick={() => (over = over === 'pictures' ? null : 'pictures')}><Images /></button>
    <button class="icon" title="Find anything (Ctrl K)" aria-label="Find anything" onclick={() => (shell.palette = true)}><Search /></button>
    <i></i>
    <button class="say" onclick={() => (over = over === 'problems' ? null : 'problems')} data-testid="status-problems">{nameOf(runs.sample)}: <b class={outcome[1]}>{outcome[0]}</b>{#if problems.list.length}<span class="quiet">{problems.list.length}</span>{/if}</button>
    <button class="btn main" disabled={problems.stops > 0}><Play />Run</button>
  </div>
  <div class="corner"><Tasks /><button class="icon" aria-label="Light or dark" onclick={() => (shell.theme = shell.theme === 'dark' ? 'light' : 'dark')}><SunMoon /></button></div>
</div>

<style>
  .b, .all { position: absolute; inset: 0; }
  .b > .float { position: absolute; display: flex; z-index: 10; }
  .icon:disabled { opacity: 0.35; }
  .name { top: 12px; left: 12px; align-items: center; padding: 3px 4px 3px 12px; gap: 2px; }
  .name .row { margin-right: 6px; }
  .left { top: 58px; left: 12px; bottom: 70px; width: 252px; flex-direction: column; animation: in var(--m-panel) var(--ease-out); }
  .head { padding-right: 6px; width: 100%; }
  .fill { flex: 1; min-height: 0; overflow: hidden; border-radius: 0 0 var(--r-3) var(--r-3); position: relative; }
  .props { top: 12px; width: 268px; max-height: calc(100% - 90px); overflow: hidden; }
  .props > :global(.props) { width: 100%; height: auto; }
  .sheet { top: 12px; right: 12px; bottom: 70px; flex-direction: column; }
  .b > .sheet.whole { left: 12px; z-index: 20; }
  .tabs { display: flex; align-items: center; padding: 4px; gap: 2px; }
  .tabs [role='tab'] { display: flex; gap: 6px; align-items: center; padding: 0 9px; height: 26px; border-radius: var(--r-2); color: var(--text-3); min-width: 0; }
  .tabs [role='tab'].on { background: var(--active); color: var(--text); }
  .edge { position: absolute; left: -5px; top: 0; bottom: 0; width: 10px; cursor: ew-resize; z-index: 2; touch-action: none; }
  .b > .over { left: 50%; translate: -50% 0; bottom: 70px; max-width: calc(100% - 24px); z-index: 24; overflow: hidden; }
  .b > .wrong { width: 520px; max-height: 240px; }
  .over > :global(*) { width: 100%; }
  .b > .island { left: 50%; translate: -50% 0; bottom: 14px; padding: 5px; gap: 3px; align-items: center; z-index: 25; }
  .island .icon { width: 32px; height: 32px; }
  .island .btn { height: 32px; }
  .island i { width: 1px; height: 20px; background: var(--line); margin: 0 4px; }
  .say { display: flex; gap: 6px; padding: 0 10px; height: 32px; align-items: center; border-radius: var(--r-2); white-space: nowrap; }
  .say:hover { background: var(--hover); }
  .corner { position: absolute; left: 12px; bottom: 16px; display: flex; align-items: center; z-index: 25; }
  .corner :global(.list) { right: auto; left: 0; }
  @keyframes in { from { translate: -8px 0; opacity: 0; } }
</style>
