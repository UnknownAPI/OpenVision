<script lang="ts">
  // Concept A, Workbench. One sidebar whose subject is chosen on the rail,
  // editors as tabs that can stand beside each other, properties of what is
  // chosen, and a lower panel that is closed until something calls for it.
  import { untrack } from 'svelte';
  import Files from '@lucide/svelte/icons/files';
  import Blocks from '@lucide/svelte/icons/blocks';
  import Images from '@lucide/svelte/icons/images';
  import Play from '@lucide/svelte/icons/play';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Search from '@lucide/svelte/icons/search';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import X from '@lucide/svelte/icons/x';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import Explorer from '../shared/Explorer.svelte';
  import Groups from '../shared/Groups.svelte';
  import Problems from '../shared/Problems.svelte';
  import Props from '../shared/Props.svelte';
  import Samples from '../shared/Samples.svelte';
  import Tasks from '../shared/Tasks.svelte';
  import Timings from '../shared/Timings.svelte';
  import Tray from '../shared/Tray.svelte';
  import { graph } from '../shared/graph.svelte';
  import { problems } from '../shared/wrong.svelte';
  import { nameOf, OUTCOMES, runs } from '../shared/runs.svelte';
  import { shell } from '../shared/shell.svelte';

  const SIDES = [['project', 'Project', Files], ['nodes', 'Nodes', Blocks], ['pictures', 'Pictures', Images]] as const;
  let side = $state<'project' | 'nodes' | 'pictures' | null>('project');
  let wide = $state(248);
  let props = $state(true);
  let lower = $state<'problems' | 'timings' | null>(null);
  $effect(() => {
    untrack(() => (shell.extra = [
      ...SIDES.map(([id, name]) => ({ id: `side-${id}`, name: `Show ${name.toLowerCase()}`, group: 'View', run: () => { side = id; } })),
      { id: 'problems', name: 'Show problems', group: 'View', run: () => { lower = 'problems'; } },
      { id: 'timings', name: 'Show timings of the last run', group: 'View', run: () => { lower = 'timings'; } },
      { id: 'props', name: 'Show or hide properties', group: 'View', run: () => { props = !props; } },
    ]));
    return () => { shell.extra = []; };
  });
  function size(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const go = (m: PointerEvent) => { const w = m.clientX - 44; if (w < 130) side = null; else wide = Math.min(460, Math.max(190, w)); };
    el.addEventListener('pointermove', go);
    el.addEventListener('pointerup', () => el.removeEventListener('pointermove', go), { once: true });
  }
  const outcome = $derived(OUTCOMES[runs.current.outputs.outcome]);
</script>

<div class="a">
  <header>
    <strong>Parts line</strong>
    <button class="icon" title="Undo (Ctrl Z)" aria-label="Undo" disabled={!graph.past.length} onclick={graph.undo}><Undo2 /></button>
    <button class="icon" title="Redo (Ctrl Y)" aria-label="Redo" disabled={!graph.future.length} onclick={graph.redo}><Redo2 /></button>
    <button class="find" onclick={() => (shell.palette = true)}><Search size={13} /><span class="grow">Find anything</span><span class="key">Ctrl K</span></button>
    <button class="btn" title="The picture the workflow runs on" onclick={() => (side = 'pictures')}>{nameOf(runs.sample)}</button>
    <button class="btn main" disabled={problems.stops > 0} title={problems.stops ? 'Something keeps it from running' : 'Run (F5)'}><Play />Run</button>
    <button class="icon" class:on={props} title="Properties" aria-label="Properties" onclick={() => (props = !props)}><PanelRight /></button>
  </header>
  <nav aria-label="Sidebar">
    {#each SIDES as [id, name, Icon] (id)}
      <button class="rail" class:on={side === id} title={name} aria-label={name} aria-pressed={side === id} onclick={() => (side = side === id ? null : id)} data-testid="rail-{id}"><Icon size={19} strokeWidth={1.6} /></button>
    {/each}
    <span class="grow"></span>
    <button class="rail" title="Light or dark" aria-label="Light or dark" onclick={() => (shell.theme = shell.theme === 'dark' ? 'light' : 'dark')}><SunMoon size={18} strokeWidth={1.6} /></button>
  </nav>
  {#if side}
    <aside class="left" style:width="{wide}px">
      <div class="head">{SIDES.find((s) => s[0] === side)![1]}</div>
      <div class="fill">{#if side === 'project'}<Explorer />{:else if side === 'nodes'}<Tray />{:else}<Samples onopen={() => shell.open('picture')} />{/if}</div>
      <div class="edge" role="separator" aria-orientation="vertical" onpointerdown={size}></div>
    </aside>
  {/if}
  <main>
    <div class="fill"><Groups /></div>
    {#if lower}
      <section class="lower">
        <div class="tabs">
          <button class:on={lower === 'problems'} onclick={() => (lower = 'problems')}>Problems</button>
          <button class:on={lower === 'timings'} onclick={() => (lower = 'timings')}>Timings</button>
          <span class="grow"></span><button class="icon" aria-label="Close" onclick={() => (lower = null)}><X /></button>
        </div>
        <div class="fill">{#if lower === 'problems'}<Problems />{:else}<Timings />{/if}</div>
      </section>
    {/if}
  </main>
  {#if props}<aside class="right"><Props ask="Choose a node to see what it reads, its settings and what it gave." /></aside>{/if}
  <footer>
    <button onclick={() => (lower = lower === 'problems' ? null : 'problems')} class:bad={problems.stops > 0} data-testid="status-problems"><CircleX size={13} />{problems.list.length} {problems.list.length === 1 ? 'problem' : 'problems'}</button>
    <button onclick={() => (lower = lower === 'timings' ? null : 'timings')}>{nameOf(runs.sample)}: <b class={outcome[1]}>{outcome[0]}</b></button>
    <span class="grow cut quiet" role="status">{graph.said}</span>
    <Tasks />
  </footer>
</div>

<style>
  .a { display: grid; grid-template: 'h h h h' 40px 'n s m r' minmax(0, 1fr) 'f f f f' 26px / 44px auto minmax(0, 1fr) auto; height: 100%; background: var(--surface); }
  header { grid-area: h; display: flex; align-items: center; gap: 6px; padding: 0 8px 0 14px; border-bottom: 1px solid var(--line); background: var(--app); }
  header strong { margin-right: 8px; white-space: nowrap; }
  .icon:disabled { opacity: 0.35; }
  .find { display: flex; align-items: center; gap: 8px; width: min(420px, 34vw); margin: 0 auto; height: 26px; padding: 0 8px; border-radius: var(--r-2); border: 1px solid var(--line); background: var(--surface); color: var(--text-3); }
  .find:hover { border-color: var(--line-2); }
  nav { grid-area: n; display: flex; flex-direction: column; background: var(--app); border-right: 1px solid var(--line); }
  .rail { height: 44px; display: grid; place-items: center; color: var(--text-3); border-left: 2px solid transparent; }
  .rail:hover { color: var(--text); }
  .rail.on { color: var(--text); border-color: var(--accent); }
  aside { position: relative; display: flex; flex-direction: column; min-height: 0; }
  .left { grid-area: s; border-right: 1px solid var(--line); }
  .right { grid-area: r; width: 272px; border-left: 1px solid var(--line); }
  .fill { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .fill > :global(*) { min-height: 0; }
  main { grid-area: m; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .edge { position: absolute; right: -4px; top: 0; bottom: 0; width: 8px; cursor: col-resize; z-index: 5; touch-action: none; }
  .lower { height: 210px; border-top: 1px solid var(--line); display: flex; flex-direction: column; animation: up var(--m-panel) var(--ease-out); }
  .tabs { display: flex; align-items: center; gap: 14px; padding: 0 4px 0 12px; height: 32px; color: var(--text-3); }
  .tabs .on { color: var(--text); font-weight: 600; }
  footer { grid-area: f; display: flex; align-items: center; gap: 4px; padding: 0 8px; border-top: 1px solid var(--line); background: var(--app); color: var(--text-2); }
  footer > button { display: flex; align-items: center; gap: 5px; height: 22px; padding: 0 8px; border-radius: var(--r-1); white-space: nowrap; }
  footer > button:hover { background: var(--hover); }
  @keyframes up { from { translate: 0 12px; opacity: 0; } }
</style>
