<script lang="ts">
  // The Dataset Studio as it could be: Set up first, the help that was the
  // Proposals tab inside Label, Quality as a report that fills itself, and
  // Train and Evaluate answering before they ask. It works on the same
  // labels, workflow and models as the live graph (live/live.svelte.ts): a
  // label accepted here is the one the graph is measured against.
  import { onMount, untrack } from 'svelte';
  import { DATASET, live } from './live/live.svelte';
  import Check from './data/Check.svelte';
  import { TABS, data } from './data/data.svelte';
  import Evaluate from './data/Evaluate.svelte';
  import Find from './data/Find.svelte';
  import { opts } from './data/opt.svelte';
  import Label from './data/Label.svelte';
  import Setup from './data/Setup.svelte';
  import Train from './data/Train.svelte';

  let about = $state(false);
  const VIEWS = { setup: Setup, label: Label, check: Check, train: Train, evaluate: Evaluate };
  const View = $derived(VIEWS[data.tab]);
  // One line says what happened last, whichever of the two said it.
  let line = $state('');
  $effect(() => { const s = live.said; untrack(() => { if (s) line = s; }); });
  // What this page said before it was left is old news when it is opened again.
  let opened = true;
  $effect(() => { const s = data.said; untrack(() => { if (s && !opened) line = s; opened = false; }); });
  onMount(() => {
    void live.load();
    // A dataset that cannot be labelled yet opens where that is put right.
    if (!data.steps.pictures || !data.steps.classes) data.tab = 'setup';
    const down = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      // Any setting, from anywhere, also while something is typed.
      if (mod && k === 'k') { e.preventDefault(); e.stopPropagation(); opts.finding = !opts.finding; return; }
      if ((e.target as Element).closest?.('input, textarea')) return;
      if (mod && k === 'z' && !e.shiftKey) { e.preventDefault(); e.stopPropagation(); live.undo(); }
      else if (mod && (k === 'y' || (k === 'z' && e.shiftKey))) { e.preventDefault(); e.stopPropagation(); live.redo(); }
    };
    addEventListener('keydown', down, true);
    return () => removeEventListener('keydown', down, true);
  });
</script>

<div class="dp">
  <header>
    <b class="cut">{data.filled ? DATASET : 'A new dataset'}</b>
    <div class="tabs" role="tablist" aria-label="Dataset">
      {#each TABS as [id, name] (id)}
        {@const n = data.waiting(id)}
        <button role="tab" aria-selected={data.tab === id} class:on={data.tab === id} data-testid="tab-{id}" onclick={() => (data.tab = id)}>{name}{#if n}<span class="n" title={id === 'setup' ? 'Steps that are open' : id === 'label' ? 'Pictures without a label' : 'Things to look at'}>{n}</span>{/if}</button>
      {/each}
    </div>
    <span class="grow cut said quiet" role="status" data-testid="said">{line}</span>
    <button class="btn" title="Any setting of the dataset, by a word in it" data-testid="find-open" onclick={() => (opts.finding = true)}>Find a setting<span class="key">Ctrl K</span></button>
    <button class="icon" aria-label="Undo" title="Undo (Ctrl Z)" disabled={!live.past.length} onclick={live.undo}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m9 14-5-5 5-5" /><path d="M4 9h10a6 6 0 0 1 0 12h-3" /></svg></button>
    <button class="icon" aria-label="Redo" title="Redo (Ctrl Y)" disabled={!live.future.length} onclick={live.redo}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m15 14 5-5-5-5" /><path d="M20 9H10a6 6 0 0 0 0 12h3" /></svg></button>
    <button class="btn" aria-expanded={about} data-testid="about" onclick={() => (about = !about)}>This page</button>
  </header>
  <div class="view" role="tabpanel">{#if live.ready}<View />{:else}<p class="quiet wait">Reading the pictures…</p>{/if}</div>
  <Find />
  {#if about}
    <div class="float about" role="dialog" aria-label="This page">
      <div class="head"><span class="grow">This page</span><button class="icon" aria-label="Close" onclick={() => (about = false)}>✕</button></div>
      <p><b>Real:</b> the eleven pictures and their labels, which are the example's dataset file (rendered plates). The labels, the workflow and the models are the ones of the Live graph page: what is done here is there, and the other way round.</p>
      <p><b>Played:</b> everything computed, by small stand-ins in the page. Nothing is written to a file. The dataset here says what a part is, not where something is on it, so drawing shapes is not in this page, nor is the list of samples with its fields.</p>
      <p><b>The folded groups:</b> every other option of the application's Dataset Studio, 69 in all, each beside what it belongs to. They can be set, say what is set and go back to how they started. Their buttons carry nothing out, they are not in this page's Undo, and "Find a setting" stands for the application's command palette.</p>
      <p class="quiet">To see how a dataset begins:</p>
      <div class="acts"><button class="btn" data-testid="empty" onclick={() => { data.empty(); about = false; }}>Start an empty dataset</button><button class="btn" data-testid="example" onclick={() => { data.example(); about = false; }}>The example again</button></div>
    </div>
  {/if}
</div>

<style>
  .dp { position: relative; display: grid; grid-template-rows: 48px minmax(0, 1fr); height: 100%; }
  header { display: flex; align-items: center; gap: 10px; padding: 0 14px 0 20px; }
  header > b { font-size: var(--t-3); flex: none; max-width: 200px; }
  .tabs { display: flex; gap: 2px; padding: 3px; border-radius: 12px; background: var(--field); flex: none; margin-left: 8px; }
  .tabs button { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 14px; border-radius: 9px; color: var(--text-2); transition: background var(--m-press) var(--ease-out), color var(--m-press) var(--ease-out); }
  .tabs button:hover { color: var(--text); } .tabs button.on { background: var(--raised); color: var(--text); font-weight: 600; box-shadow: var(--shadow-1); }
  .n { min-width: 17px; padding: 0 5px; border-radius: 9px; background: var(--chosen); color: var(--accent); font-size: var(--t-1); font-weight: 600; line-height: 17px; text-align: center; }
  .said { text-align: right; padding: 0 6px; }
  .view { min-height: 0; overflow-y: auto; } .wait { padding: 40px; }
  .about { position: absolute; right: 14px; top: 46px; width: 380px; padding: 0 6px 12px; z-index: 5; } .about p { padding: 0 10px 8px; } .acts { display: flex; gap: 8px; padding: 0 10px; }
  .dp :global(.dot) { display: inline-block; flex: none; width: 8px; height: 8px; border-radius: 50%; margin-right: 6px; }
  .dp :global(.dot.ring) { background: none; box-shadow: inset 0 0 0 2px var(--c); }
  .dp :global(h2) { margin: 0; }
</style>
