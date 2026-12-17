<script lang="ts">
  // The workbench (concept A) as the owner asked for it on 2026-12-14: rounder,
  // smoother, few lines. The graph is the ground; a panel with its subjects
  // in one row (Views), other documents, the properties and the tools lie on it as sheets.
  import { untrack } from 'svelte';
  import Play from '@lucide/svelte/icons/play';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Search from '@lucide/svelte/icons/search';
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import X from '@lucide/svelte/icons/x';
  import Folder from '@lucide/svelte/icons/folder';
  import Blocks from '@lucide/svelte/icons/blocks';
  import Images from '@lucide/svelte/icons/images';
  import GitBranch from '@lucide/svelte/icons/git-branch';
  import Bug from '@lucide/svelte/icons/bug';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import History from '@lucide/svelte/icons/history';
  import Puzzle from '@lucide/svelte/icons/puzzle';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import Explorer from '../shared/Explorer.svelte';
  import Groups from '../shared/Groups.svelte';
  import Problems from '../shared/Problems.svelte';
  import Props from '../shared/Props.svelte';
  import Samples from '../shared/Samples.svelte';
  import Tasks from '../shared/Tasks.svelte';
  import Timings from '../shared/Timings.svelte';
  import Tray from '../shared/Tray.svelte';
  import Views, { type View } from '../shared/Views.svelte';
  import { graph } from '../shared/graph.svelte';
  import { problems } from '../shared/wrong.svelte';
  import { nameOf, OUTCOMES, runs } from '../shared/runs.svelte';
  import { shell } from '../shared/shell.svelte';

  // A view more is a line more. The last five stand for what may come; only their
  // place is drawn, not what they hold, and none of them is decided.
  const SIDES: View[] = [
    { id: 'project', name: 'Project', icon: Folder, says: '' },
    { id: 'nodes', name: 'Nodes', icon: Blocks, says: '' },
    { id: 'pictures', name: 'Pictures', icon: Images, says: '' },
    { id: 'git', name: 'Git', icon: GitBranch, news: 3, says: 'Files changed since the last commit.' },
    { id: 'debug', name: 'Debug', icon: Bug, says: 'Where a run is paused, and the values there.' },
    { id: 'checks', name: 'Checks', icon: ListChecks, says: 'Suites of the project and what they said last.' },
    { id: 'recordings', name: 'Recordings', icon: History, says: 'Runs that were recorded.' },
    { id: 'extensions', name: 'Extensions', icon: Puzzle, says: 'What brings the nodes.' },
  ];
  let kept = $state(['project', 'nodes', 'pictures', 'git']);
  const EDGE = 10;
  const PROPS = 280;
  let side = $state<string | null>('project');
  let last = $state('project');
  $effect(() => { if (side) last = side; });
  const about = $derived(SIDES.find((v) => v.id === side));
  let wide = $state(264);
  let props = $state(true);
  let lower = $state<'problems' | 'timings' | null>(null);
  $effect(() => {
    untrack(() => (shell.extra = [
      ...SIDES.map(({ id, name }, i) => ({ id: `side-${id}`, name: `Show ${name.toLowerCase()}`, group: 'View', keys: `Ctrl ${i + 1}`, run: () => { side = id; } })),
      { id: 'problems', name: 'Show problems', group: 'View', run: () => { lower = 'problems'; } },
      { id: 'timings', name: 'Show timings of the last run', group: 'View', run: () => { lower = 'timings'; } },
      { id: 'props', name: 'Show or hide properties', group: 'View', run: () => { props = !props; } },
    ]));
    return () => { shell.extra = []; };
  });
  function size(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const go = (m: PointerEvent) => { const w = m.clientX - EDGE; if (w < 150) side = null; else wide = Math.min(460, Math.max(232, w)); };
    el.addEventListener('pointermove', go);
    el.addEventListener('pointerup', () => el.removeEventListener('pointermove', go), { once: true });
  }
  function key(e: KeyboardEvent) {
    const v = e.ctrlKey && !e.altKey && !e.shiftKey ? SIDES[Number(e.key) - 1] : undefined;
    if (v) { e.preventDefault(); side = v.id; }
  }
  const outcome = $derived(OUTCOMES[runs.current.outputs.outcome]);
</script>

<svelte:window onkeydown={key} />
<div class="a">
  <main><Groups left={side ? wide + 2 * EDGE : 10} right={props ? PROPS + 2 * EDGE : 10} bottom={66} /></main>

  {#if side}
    <aside class="sheet left" style:width="{wide}px" aria-label="Project">
      <header><strong class="grow cut">Parts line</strong>
        <button class="icon" title="Light or dark" aria-label="Light or dark" onclick={() => (shell.theme = shell.theme === 'dark' ? 'light' : 'dark')}><SunMoon /></button>
        <button class="icon" title="Put the panel away" aria-label="Put the panel away" onclick={() => (side = null)}><PanelLeft /></button>
      </header>
      <Views views={SIDES} {side} {wide} bind:kept onchoose={(id) => (side = id)} />
      <div class="fill">{#if side === 'project'}<Explorer />{:else if side === 'nodes'}<Tray />{:else if side === 'pictures'}<Samples onopen={() => shell.open('picture')} />{:else}<p class="quiet later">{about?.says} Not drawn in the prototype.</p>{/if}</div>
      <div class="edge" role="separator" aria-orientation="vertical" onpointerdown={size}></div>
    </aside>
  {/if}

  {#if props}
    <aside class="sheet right" aria-label="Properties">
      <header>
        <button class="btn grow" title="The picture the workflow runs on" onclick={() => (side = 'pictures')}><span class="cut grow">{nameOf(runs.sample)}</span><ChevronDown /></button>
        <button class="btn main" disabled={problems.stops > 0} title={problems.stops ? 'Something keeps it from running' : 'Run (F5)'}><Play />Run</button>
        <button class="icon" title="Put the panel away" aria-label="Properties" onclick={() => (props = false)}><PanelRight /></button>
      </header>
      <div class="fill"><Props ask="Choose a node to see what it reads, its settings and what it gave." /></div>
    </aside>
  {/if}

  <div class="low" style:left="{side ? wide + 2 * EDGE : 10}px" style:right="{props ? PROPS + 2 * EDGE : 10}px">
    {#if lower}
      <section class="sheet lower" aria-label={lower === 'problems' ? 'Problems' : 'Timings'}>
        <header>
          <div class="pick"><button class:on={lower === 'problems'} onclick={() => (lower = 'problems')}>Problems</button><button class:on={lower === 'timings'} onclick={() => (lower = 'timings')}>Timings</button></div>
          <span class="grow"></span><button class="icon" aria-label="Close" onclick={() => (lower = null)}><X /></button>
        </header>
        <div class="fill">{#if lower === 'problems'}<Problems />{:else}<Timings />{/if}</div>
      </section>
    {/if}
    <div class="sheet tools" role="toolbar" aria-label="Workflow">
      {#if !side}<button class="icon" title="Show the panel" aria-label="Show the panel" onclick={() => (side = last)}><PanelLeft /></button>{/if}
      <button class="icon" title="Undo (Ctrl Z)" aria-label="Undo" disabled={!graph.past.length} onclick={graph.undo}><Undo2 /></button>
      <button class="icon" title="Redo (Ctrl Y)" aria-label="Redo" disabled={!graph.future.length} onclick={graph.redo}><Redo2 /></button>
      <button class="icon" title="Find anything (Ctrl K)" aria-label="Find anything" onclick={() => (shell.palette = true)}><Search /></button>
      <button class="told" onclick={() => (lower = lower ? null : 'problems')} aria-expanded={lower !== null} data-testid="status-problems">
        <i class="light {outcome[1]}"></i><b class={outcome[1]}>{outcome[0]}</b><span class="quiet">{problems.list.length === 0 ? 'no problems' : `${problems.list.length} ${problems.list.length === 1 ? 'problem' : 'problems'}`}</span>
      </button>
      <Tasks calm />
      {#if !props}<button class="btn main" disabled={problems.stops > 0} title="Run (F5)"><Play />Run</button><button class="icon" title="Properties" aria-label="Properties" onclick={() => (props = true)}><PanelRight /></button>{/if}
    </div>
  </div>
  <span class="said" role="status">{graph.said}</span>
</div>

<style>
  .a { position: relative; height: 100%; background: var(--canvas); overflow: hidden; }
  main { position: absolute; inset: 0; }
  aside { position: absolute; z-index: 10; top: 10px; bottom: 10px; display: flex; flex-direction: column; min-height: 0; }
  .left { left: 10px; animation: from-left var(--m-panel) var(--ease-out); }
  .right { right: 10px; width: 280px; animation: from-right var(--m-panel) var(--ease-out); }
  header { display: flex; align-items: center; gap: 6px; padding: 8px 8px 8px 12px; flex: none; }
  .left header { padding: 8px 8px 6px 16px; } strong { font-size: 14px; }
  .later { padding: 6px 16px; }
  .btn.grow { min-width: 0; } .btn.grow :global(svg) { color: var(--text-3); }
  .fill { flex: 1; min-height: 0; display: flex; flex-direction: column; } .fill > :global(*) { min-height: 0; }
  .edge { position: absolute; right: -8px; top: 20px; bottom: 20px; width: 12px; cursor: col-resize; touch-action: none; }
  .icon:disabled { opacity: 0.35; }
  .low { position: absolute; z-index: 9; bottom: 10px; display: flex; flex-direction: column; align-items: center; gap: 8px; pointer-events: none; } .low > * { pointer-events: auto; }
  .tools { display: flex; align-items: center; gap: 2px; height: 46px; padding: 0 9px; white-space: nowrap; }
  .told { display: flex; align-items: center; gap: 7px; height: 30px; padding: 0 12px; margin: 0 4px; border-radius: 10px; background: var(--field); transition: background var(--m-press) var(--ease-out); } .told:hover { background: var(--active); }
  .light { width: 8px; height: 8px; border-radius: 50%; background: currentColor; }
  .lower { width: min(680px, 100%); max-height: 260px; display: flex; flex-direction: column; overflow: hidden; animation: up var(--m-panel) var(--ease-out); }
  .lower .fill { flex: 0 1 auto; overflow-y: auto; } .lower .fill > :global(*) { height: auto; }
  .said { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  @keyframes up { from { translate: 0 14px; opacity: 0; } }
  @keyframes from-left { from { translate: -14px 0; opacity: 0; } }
  @keyframes from-right { from { translate: 14px 0; opacity: 0; } }
</style>
