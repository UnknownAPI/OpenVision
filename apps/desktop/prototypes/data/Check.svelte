<script lang="ts">
  // What used to be Quality, as a report that fills itself: nothing is run by
  // hand. Each finding says in a sentence what is the matter, shows the
  // pictures it is about and carries what can be done about it. What was
  // looked for and not found is one folded line.
  import { live, nameOf } from '../live/live.svelte';
  import { data } from './data.svelte';
  import Pic from './Pic.svelte';
  import Options from './Options.svelte';

  let by = $state<'none' | 'part'>('none');
  let passed = $state(false);
  const findings = $derived(data.findings);
  const rows = $derived([...data.labels.map((l) => ({ id: l.id, name: l.name, color: l.color })), { id: '', name: 'No label', color: 'var(--text-3)' }]
    .map((g) => ({ ...g, of: data.samples.filter((s) => (live.labels[s] ?? '') === g.id) })).filter((g) => g.of.length || g.id));
  const most = $derived(Math.max(1, ...rows.map((r) => r.of.length)));
  const open = (s: string) => { live.show(s); data.tab = 'label'; data.show = 'all'; };
</script>

<div class="check">
  {#if !data.samples.length}
    <p class="quiet">There is nothing to check yet: the dataset has no picture.</p>
  {:else}
    <p class="health" data-testid="health">
      {#if findings.length}<b>{findings.length} {findings.length === 1 ? 'thing' : 'things'} to look at</b><span class="quiet">, {data.passed.length} looked for and not found.</span>
      {:else}<b class="good">Nothing to look at.</b><span class="quiet">{' '}{data.passed.length} things were looked for.</span>{/if}
      <span class="quiet"> Looked at again whenever a label, a picture or the split changes.</span>
    </p>

    <section class="card balance">
      <div class="cardhead"><b>How many of each</b><span class="grow"></span>
        <span class="quiet">Split by</span>
        <div class="pick" role="radiogroup" aria-label="Split the bars by">{#each [['none', 'Nothing'], ['part', 'What is kept for the test']] as [id, name] (id)}<button role="radio" aria-checked={by === id} class:on={by === id} disabled={id === 'part' && !data.divided} onclick={() => (by = id as typeof by)}>{name}</button>{/each}</div>
      </div>
      {#each rows as r (r.id)}
        {@const test = r.of.filter((s) => data.part(s) === 'test').length}
        <div class="lane"><span class="cut"><i class="dot" style:background={r.color}></i>{r.name}</span>
          <span class="track"><i style:width="{((r.of.length - (by === 'part' ? test : 0)) / most) * 100}%" style:background={r.color}></i>{#if by === 'part' && test}<i class="test" style:width="{(test / most) * 100}%" style:--c={r.color}></i>{/if}</span>
          <span>{r.of.length}{#if by === 'part' && data.divided}<span class="quiet">{', '}{test} kept</span>{/if}</span></div>
      {/each}
    </section>

    {#each findings as f (f.id)}
      <section class="card finding" class:grave={f.grave === 2} data-testid="finding-{f.id}">
        <div class="cardhead"><i class="sign"></i><b>{f.title}</b></div>
        <p class="says">{f.says}</p>
        {#if f.pictures?.length}<div class="pics">{#each f.pictures as s (s)}<button class="p" title="Open {nameOf(s)} in Label" onclick={() => open(s)}><Pic sample={s} w={92} /><span class="cut">{nameOf(s)}</span></button>{/each}</div>{/if}
        {#each f.pairs ?? [] as p (p.a + p.b)}
          <div class="pair">
            {#each [p.a, p.b] as s (s)}<button class="p" title="Open {nameOf(s)} in Label" onclick={() => open(s)}><Pic sample={s} w={150} value={data.look(s)} /><span class="cut"><i class="dot" style:background={live.label(s)?.color}></i>{nameOf(s)}, labelled {live.label(s)?.name}</span></button>{/each}
            <span class="quiet">{p.far} apart</span>
          </div>
        {/each}
        {#if f.fixes.length}<div class="fixes">{#each f.fixes as x (x.label)}<button class="btn" class:main={x.main} onclick={x.act}>{x.label}</button>{/each}</div>{/if}
      </section>
    {/each}

    <section class="card">
      <button class="fold" aria-expanded={passed} data-testid="passed" onclick={() => (passed = !passed)}><b class="good">✓</b><span class="grow">{data.passed.length} looked for and not found</span><span class="quiet">{passed ? '−' : '+'}</span></button>
      {#if passed}{#each data.passed as p (p)}<p class="pass">{p}</p>{/each}{/if}
    </section>
    <Options group="check" />
  {/if}
</div>

<style>
  .check { max-width: 900px; padding: 18px 28px 40px; display: grid; gap: 10px; }
  .health { font-size: var(--t-3); padding: 0 2px 4px; }
  .card { padding: 12px 16px 14px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); display: grid; gap: 8px; }
  .cardhead { display: flex; align-items: center; gap: 8px; font-size: var(--t-3); }
  .sign { width: 8px; height: 8px; border-radius: 50%; background: var(--warn); } .grave .sign { background: var(--bad); }
  .says { color: var(--text-2); max-width: 640px; }
  .pics, .pair, .fixes { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .p { display: grid; gap: 3px; padding: 4px; border-radius: 10px; font-size: var(--t-1); text-align: left; max-width: 160px; } .p:hover { background: var(--hover); }
  .lane { display: grid; grid-template-columns: 110px 1fr 90px; align-items: center; gap: 10px; }
  .track { display: flex; gap: 2px; height: 12px; } .track i { border-radius: 3px; opacity: 0.75; transition: width var(--m-place) var(--ease-out); } .track i.test { background: none; box-shadow: inset 0 0 0 2px var(--c); opacity: 1; }
  .fold { display: flex; align-items: center; gap: 8px; width: 100%; text-align: left; border-radius: var(--r-1); } .pass { color: var(--text-2); padding-left: 20px; }
</style>
