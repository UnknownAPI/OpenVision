<script lang="ts">
  // Set up comes first: three steps, each said in one line once it is done.
  // A dataset without pictures or without a class opens here, and Label sends
  // here instead of showing an empty canvas.
  import { LABELS, MISSING, SAMPLES, live, nameOf } from '../live/live.svelte';
  import { data } from './data.svelte';
  import Options from './Options.svelte';
  import { opts } from './opt.svelte';
  import Pic from './Pic.svelte';

  let name = $state('');
  const SHARES: [number, string][] = [[0.2, 'A fifth'], [0.25, 'A quarter'], [0.34, 'A third']];
  const would = $derived(data.dividing());
  const parts = $derived(data.divided ? live.parts : would);
  const groups = $derived([...data.labels.map((l) => ({ id: l.id, name: l.name, color: l.color })), { id: '', name: 'No label', color: 'var(--text-3)' }]
    .map((g) => ({ ...g, of: data.samples.filter((s) => (live.labels[s] ?? '') === g.id) })).filter((g) => g.of.length));
  const tests = $derived(data.samples.filter((s) => parts[s] === 'test').length);
  const offered = $derived(LABELS.slice(0, 4).filter((l) => !data.classes.includes(l.id)));
  function add() { if (data.name(name)) name = ''; }
</script>

<div class="setup">
  <section class="step" class:done={data.steps.pictures} data-testid="step-pictures">
    <h2><i>{data.steps.pictures ? '✓' : '1'}</i>Pictures<span class="quiet">{data.steps.pictures ? `${data.samples.length} pictures` : 'none yet'}</span></h2>
    {#if data.steps.pictures}
      <div class="row thumbs">{#each data.samples as s (s)}<span title={nameOf(s)}><Pic sample={s} w={64} /></span>{/each}</div>
      {#if MISSING.length}<p class="warn">The file also names {MISSING.map(nameOf).join(', ')}, without a picture. <button class="link" onclick={() => (data.tab = 'check')}>See it in Check</button></p>{/if}
    {:else}
      <div class="drop">
        <p>Drop pictures or a folder here.</p>
        <button class="btn main" data-testid="add-pictures" onclick={() => data.fill()}>Add the example's {SAMPLES.length} pictures</button>
        <p class="quiet">In the application: a folder, files, or a dataset in another format. This page only has the example's.</p>
      </div>
    {/if}
    <Options group="pictures" />
  </section>

  <section class="step" class:done={data.steps.classes} class:later={!data.steps.pictures} data-testid="step-classes">
    <h2><i>{data.steps.classes ? '✓' : '2'}</i>What a part can be<span class="quiet">{data.steps.classes ? data.labels.map((l) => l.name).join(', ') : 'no class yet'}</span></h2>
    <div class="row classes">
      {#each data.labels as l (l.id)}
        <span class="class" data-testid="class-{l.id}">
          <button class="who" title="{l.name} in full" data-testid="full-{l.id}" onclick={() => { opts.cls = l.id; opts.unfolded = { ...opts.unfolded, class: true }; }}><i class="dot" style:background={l.color}></i>{l.name}</button>
          <button class="accepts" class:on={l.accepts} role="switch" aria-checked={l.accepts} title="Whether a part of this class is one that is accepted" onclick={() => opts.accept(l.id, !l.accepts)}>{l.accepts ? 'accepted' : 'not accepted'}</button>
          <button class="x" aria-label="Take {l.name} away" onclick={() => data.unname(l.id)}>✕</button>
        </span>
      {/each}
      <input class="field" placeholder={data.steps.classes ? 'Name another one' : 'Name the first one, for example Good'} aria-label="Name a class" data-testid="class-name" bind:value={name} onkeydown={(e) => { if (e.key === 'Enter') add(); }} />
      {#if name.trim()}<button class="btn" onclick={add}>Add<span class="key">Enter</span></button>{/if}
    </div>
    {#if offered.length}<p class="quiet">The example's: {#each offered as l (l.id)}<button class="link" data-testid="offer-{l.id}" onclick={() => data.name(l.name)}><i class="dot" style:background={l.color}></i>{l.name}</button>{/each}</p>{/if}
    {#if data.steps.classes && !data.labels.some((l) => l.accepts)}<p class="warn">No class is an accepted part yet. A model that learns what a good part looks like needs one.</p>{/if}
    <Options group="class" />
  </section>

  <section class="step" class:done={data.steps.divided} class:later={!data.steps.pictures} data-testid="step-divide">
    <h2><i>{data.steps.divided ? '✓' : '3'}</i>What is kept for the test<span class="quiet">{data.steps.divided ? `${tests} of ${data.samples.length} pictures, kept away from everything else` : 'nothing yet; this can wait'}</span></h2>
    {#if data.steps.pictures}
      <div class="row">
        <span>{data.divided ? 'Of each class,' : 'Keep of each class'}</span>
        <div class="pick" role="radiogroup" aria-label="How much is kept for the test">{#each SHARES as [v, n] (v)}<button role="radio" aria-checked={data.share === v} class:on={data.share === v} disabled={data.divided} onclick={() => (data.share = v)}>{n}</button>{/each}</div>
        <span class="grow quiet">{data.divided ? 'is kept.' : `which is ${tests} of ${data.samples.length} pictures. Never all of a class.`}</span>
        {#if data.divided}<button class="btn" data-testid="undivide" onclick={() => data.undivide()}>Divide anew</button>
        {:else}<button class="btn main" data-testid="divide" onclick={() => data.divide()}>Divide</button>{/if}
      </div>
      <div class="split" class:would={!data.divided}>
        {#each groups as g (g.id)}
          <div class="lane"><span class="cut"><i class="dot" style:background={g.color}></i>{g.name}</span>
            <span class="cells">{#each g.of as s (s)}<i class:test={parts[s] === 'test'} style:--c={g.color} title="{nameOf(s)}: {parts[s] === 'test' ? 'kept for the test' : 'to work with'}"></i>{/each}</span>
            <span class="quiet">{g.of.filter((s) => parts[s] === 'test').length} of {g.of.length}</span></div>
        {/each}
        <p class="quiet"><i class="key-cell"></i> to work with <i class="key-cell test"></i> kept for the test{#if !data.divided}, as it would be{/if}</p>
      </div>
    {/if}
    <Options group="divide" />
  </section>

  {#if data.steps.pictures && data.steps.classes}<p class="next"><button class="btn main" data-testid="to-label" onclick={() => (data.tab = 'label')}>Label the pictures</button><span class="quiet">{data.unlabelled.length ? `${data.unlabelled.length} have no label yet.` : 'Every picture has a label.'}</span></p>{/if}
  <div class="rest"><Options group="dataset" /></div>
</div>

<style>
  .setup { max-width: 900px; padding: 18px 28px 40px; display: grid; gap: 10px; }
  .step { padding: 14px 18px 16px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); display: grid; gap: 10px; }
  .step.later { opacity: 0.55; }
  h2 { display: flex; align-items: center; gap: 10px; font-size: var(--t-3); font-weight: 600; margin: 0; }
  h2 i { display: grid; place-items: center; width: 20px; height: 20px; border-radius: 50%; background: var(--field); font-style: normal; font-size: var(--t-1); }
  .done h2 i { background: var(--good); color: var(--raised); } h2 span { font-weight: 400; }
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; } .thumbs { gap: 6px; }
  .drop { display: grid; justify-items: center; gap: 8px; padding: 26px; border-radius: var(--r-3); border: 1.5px dashed var(--line-2); text-align: center; }
  .class { display: inline-flex; align-items: center; height: 28px; padding: 0 4px 0 10px; border-radius: 14px; background: var(--field); }
  .accepts { margin-left: 8px; padding: 1px 7px; border-radius: 9px; font-size: var(--t-1); color: var(--text-3); } .accepts:hover { background: var(--hover); } .accepts.on { color: var(--good); }
  .who { display: inline-flex; align-items: center; border-radius: var(--r-1); } .who:hover { color: var(--accent); }
  .rest { padding: 6px 18px 0; } .row :global(.pick > button) { white-space: nowrap; flex: none; }
  .x { width: 20px; height: 20px; border-radius: 50%; color: var(--text-3); font-size: 10px; } .x:hover { background: var(--hover); color: var(--text); }
  .field { width: 250px; }
  .link { display: inline-flex; align-items: center; margin-left: 8px; color: var(--accent); border-radius: var(--r-1); padding: 0 3px; } .link:hover { text-decoration: underline; }
  .split { display: grid; gap: 4px; } .split.would { opacity: 0.7; }
  .lane { display: grid; grid-template-columns: 110px 1fr 60px; align-items: center; gap: 10px; }
  .cells { display: flex; gap: 3px; } .cells i, .key-cell { display: inline-block; width: 22px; height: 12px; border-radius: 3px; background: color-mix(in oklch, var(--c, var(--text-3)) 55%, transparent); }
  .cells i.test, .key-cell.test { background: none; box-shadow: inset 0 0 0 2px var(--c, var(--text-3)); }
  .key-cell { width: 14px; height: 9px; vertical-align: -1px; margin: 0 2px 0 6px; }
  .next { display: flex; align-items: center; gap: 12px; padding: 6px 2px; }
</style>
