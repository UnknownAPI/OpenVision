<script lang="ts">
  // Concept C, Stages. The window follows the work: pictures, inspection,
  // check, tuning. Each stage lays out what it needs and nothing else; the
  // picture that is looked at goes with the person from one to the next.
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Search from '@lucide/svelte/icons/search';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { untrack } from 'svelte';
  import Explorer from '../shared/Explorer.svelte';
  import GraphView from '../shared/GraphView.svelte';
  import Groups from '../shared/Groups.svelte';
  import Picture from '../shared/Picture.svelte';
  import Problems from '../shared/Problems.svelte';
  import Props from '../shared/Props.svelte';
  import Samples from '../shared/Samples.svelte';
  import Study from '../shared/Study.svelte';
  import Tasks from '../shared/Tasks.svelte';
  import Tray from '../shared/Tray.svelte';
  import { graph } from '../shared/graph.svelte';
  import { problems } from '../shared/wrong.svelte';
  import { nameOf, OUTCOMES, runs } from '../shared/runs.svelte';
  import { shell } from '../shared/shell.svelte';

  const STAGES: { id: string; name: string; kinds: string[] }[] = [
    { id: 'pictures', name: 'Pictures', kinds: ['data', 'calibration'] },
    { id: 'inspection', name: 'Inspection', kinds: ['workflow', 'model'] },
    { id: 'check', name: 'Check', kinds: ['study'] },
    { id: 'tune', name: 'Tune', kinds: ['experiment'] },
  ];
  const homeOf = (id: string) => STAGES.find((s) => s.kinds.includes(shell.thing(id).kind))?.id ?? 'inspection';
  let stage = $state('inspection');
  let adding = $state(false);
  let share = $state(0.4);
  let body: HTMLElement | undefined = $state();
  let seen = shell.tab;
  $effect(() => { const t = shell.tab; untrack(() => { if (t && t !== seen) stage = homeOf(t); seen = t; }); });
  const outcome = $derived(OUTCOMES[runs.current.outputs.outcome]);
  function size(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const go = (m: PointerEvent) => { const r = body!.getBoundingClientRect(); share = Math.min(0.75, Math.max(0.2, (m.clientX - r.left) / r.width)); };
    el.addEventListener('pointermove', go);
    el.addEventListener('pointerup', () => el.removeEventListener('pointermove', go), { once: true });
  }
  function follow(s: string) { void runs.show(s); stage = 'inspection'; }
</script>

<div class="c">
  <header>
    <strong>Parts line</strong>
    <nav aria-label="Stages">
      {#each STAGES as s, i (s.id)}{#if i}<span class="quiet">›</span>{/if}<button class:on={stage === s.id} aria-current={stage === s.id ? 'step' : undefined} onclick={() => (stage = s.id)} data-testid="stage-{s.id}">{s.name}</button>{/each}
    </nav>
    <span class="grow"></span>
    <button class="icon" aria-label="Undo" disabled={!graph.past.length} onclick={graph.undo}><Undo2 /></button>
    <button class="icon" aria-label="Redo" disabled={!graph.future.length} onclick={graph.redo}><Redo2 /></button>
    <button class="icon" title="Find anything (Ctrl K)" aria-label="Find anything" onclick={() => (shell.palette = true)}><Search /></button>
    <button class="icon" aria-label="Light or dark" onclick={() => (shell.theme = shell.theme === 'dark' ? 'light' : 'dark')}><SunMoon /></button>
    <button class="btn main" disabled={problems.stops > 0}><Play />Run</button>
  </header>
  <main bind:this={body}>
    {#if stage === 'inspection'}
      <section style:flex="0 0 {share * 100}%" class="pic">
        <div class="verdict"><b class={outcome[1]}>{outcome[0]}</b><span class="cut grow">{nameOf(runs.sample)}</span></div>
        <div class="fill"><Picture /></div>
        <div class="why"><Problems /></div>
      </section>
      <div class="edge" role="separator" aria-orientation="vertical" onpointerdown={size}></div>
      <section class="grow graph">
        <GraphView start="end" />
        <button class="btn add" onclick={() => (adding = !adding)} aria-expanded={adding} data-testid="rail-nodes"><Plus />Add a node</button>
        {#if adding}<div class="float tray"><Tray /></div>{/if}
        {#if graph.selected.size}<div class="float props"><Props /></div>{/if}
      </section>
    {:else}
      <aside><Explorer only={STAGES.find((s) => s.id === stage)!.kinds} /></aside>
      <section class="grow col">
        {#if stage === 'pictures'}<Samples onopen={follow} />{:else if stage === 'check'}<Study onopen={follow} />{:else}<Groups start={[['tune'], ['picture']]} />{/if}
      </section>
    {/if}
  </main>
  <div class="films"><Samples strip /></div>
  <footer><span class="quiet grow cut" role="status">{graph.said}</span><Tasks /></footer>
</div>

<style>
  .c { display: grid; grid-template-rows: 46px minmax(0, 1fr) auto 26px; height: 100%; background: var(--surface); }
  header { display: flex; align-items: center; gap: 4px; padding: 0 10px 0 16px; border-bottom: 1px solid var(--line); background: var(--app); }
  nav { display: flex; align-items: center; gap: 6px; margin-left: 26px; }
  nav button { padding: 0 10px; height: 28px; border-radius: var(--r-2); color: var(--text-2); }
  nav button:hover { background: var(--hover); }
  nav button.on { background: var(--active); color: var(--text); font-weight: 600; }
  .icon:disabled { opacity: 0.35; }
  main { display: flex; min-height: 0; min-width: 0; }
  .pic { display: flex; flex-direction: column; min-width: 0; }
  .fill { flex: 1; min-height: 0; }
  .verdict { display: flex; gap: 10px; align-items: baseline; padding: 8px 14px; }
  .verdict b { font-size: var(--t-4); }
  .why { max-height: 132px; overflow: auto; border-top: 1px solid var(--line); flex: none; }
  .edge { width: 1px; background: var(--line); cursor: col-resize; position: relative; touch-action: none; }
  .edge::after { content: ''; position: absolute; inset: 0 -4px; z-index: 4; }
  .graph { position: relative; }
  .add { position: absolute; left: 12px; top: 12px; z-index: 6; }
  .tray { position: absolute; left: 12px; top: 46px; bottom: 12px; width: 244px; padding-top: 8px; z-index: 6; animation: in var(--m-menu) var(--ease-out); }
  .props { position: absolute; right: 12px; top: 12px; width: 268px; max-height: calc(100% - 24px); overflow: auto; z-index: 6; }
  aside { width: 232px; border-right: 1px solid var(--line); padding-top: 8px; flex: none; }
  .col { display: flex; flex-direction: column; min-height: 0; }
  .films { border-top: 1px solid var(--line); overflow: hidden; }
  footer { display: flex; align-items: center; padding: 0 8px 0 14px; border-top: 1px solid var(--line); background: var(--app); }
  @keyframes in { from { translate: 0 -6px; opacity: 0; } }
</style>
