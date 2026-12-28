<script lang="ts">
  // Evaluate needs no form to give its first answer: the open workflow on the
  // pictures kept for the test, or on all of them. The answer is a sentence,
  // then the mistakes as pictures, each with a way to where it is fixed. The
  // bounds of the workflow are drawn with every picture on them and can be
  // pulled here: the mistakes move as they are.
  import { bound, kindOf } from '../live/engine';
  import { classOf, live, nameOf, say } from '../live/live.svelte';
  import Pull from '../live/Pull.svelte';
  import { data } from './data.svelte';
  import Dots from './Dots.svelte';
  import Pic from './Pic.svelte';
  import Options from './Options.svelte';

  type Kind = 'right' | 'missed' | 'alarm' | 'wrong' | 'none' | 'unlabelled' | 'waiting';
  let all = $state(!data.divided);
  let fixing = $state<string | null>(null);
  let details = $state(false);
  const on = $derived(all || !data.divided ? 'all' : 'test');
  const set = $derived(on === 'test' ? data.of('test') : data.samples);
  const rows = $derived(set.map((s) => {
    const [label, says] = [live.label(s), data.says(s)];
    const kind: Kind = !live.outcome(s).now ? 'waiting' : !label ? 'unlabelled' : !says ? 'none' : says === label.id ? 'right' : label.accepts ? 'alarm' : classOf(says)?.accepts ? 'missed' : 'wrong';
    return { s, label, says, kind };
  }));
  const of = (k: Kind) => rows.filter((r) => r.kind === k);
  const measured = $derived(rows.filter((r) => r.label && r.kind !== 'waiting'));
  const faults = $derived(measured.filter((r) => !r.label!.accepts));
  const found = $derived(faults.filter((r) => r.says && !classOf(r.says)?.accepts));
  const wanted = $derived(live.wanted?.name ?? 'accepted');
  const GROUPS: [Kind, string, string][] = [
    ['missed', 'Missed', 'A fault that the workflow accepts.'],
    ['alarm', 'False alarms', `A ${'good'} part that the workflow turns down.`],
    ['wrong', 'Called another fault', 'Turned down, but as something else than it is.'],
    ['none', 'No answer', 'The workflow could not say. That is not the same as turning a part down.'],
  ];
  /** The bounds the workflow draws: every node that says whether a number lies between two. */
  const lines = $derived(live.doc.filter((n) => n.kind === 'range').flatMap((n) => {
    const from = n.inputs.value;
    const src = from && 'from' in from ? live.node(from.from) : undefined;
    if (!from || !('from' in from) || !src) return [];
    const now = (live.hand?.doc ?? live.doc).find((x) => x.id === n.id) ?? n;
    const at = (doc: typeof n, id: string) => { const b = bound(doc, kindOf(doc).inputs.find((p) => p.id === id)!); return b && 'const' in b ? (b.const as number) : 0; };
    const dots = set.flatMap((s) => { const v = live.valueOn(s, from.from, from.out); return typeof v === 'number' ? [{ sample: s, v, color: live.label(s)?.color, label: live.label(s)?.name }] : []; });
    return [{ n, what: `${src.title} › ${kindOf(src).outputs.find((p) => p.id === from.out)?.name}`, dots, kept: { least: at(n, 'least'), most: at(n, 'most') }, least: at(now, 'least'), most: at(now, 'most') }];
  }));
  const since = $derived(live.prior && !live.hand ? { fixed: set.filter((s) => live.outcome(s).fixed), broken: set.filter((s) => live.outcome(s).broken) } : null);
  const table = $derived(data.labels.map((l) => ({ l, cells: [...data.labels.map((c) => measured.filter((r) => r.label!.id === l.id && r.says === c.id).length), measured.filter((r) => r.label!.id === l.id && !r.says).length] })));
</script>

<div class="evaluate">
  {#if !data.samples.length}
    <p class="quiet">There is nothing to evaluate yet: the dataset has no picture.</p>
  {:else}
    <div class="ask">
      <span>The open workflow on</span>
      <div class="pick" role="radiogroup" aria-label="The pictures it is measured on">
        <button role="radio" aria-checked={on === 'test'} class:on={on === 'test'} disabled={!data.divided} data-testid="on-test" onclick={() => (all = false)}>what is kept for the test{data.divided ? `, ${data.of('test').length}` : ''}</button>
        <button role="radio" aria-checked={on === 'all'} class:on={on === 'all'} data-testid="on-all" onclick={() => (all = true)}>all {data.samples.length} pictures</button>
      </div>
      {#if !data.divided}<span class="quiet">Nothing is kept for the test yet. <button class="link" onclick={() => (data.tab = 'setup')}>Divide</button></span>{/if}
    </div>

    <section class="card" data-testid="headline">
      <p class="big">{#if live.hand}<span class="tag">As it would be</span>{/if}{measured.filter((r) => r.kind === 'right').length} of {measured.length} right.
        {#if faults.length}{' '}Found {found.length} of {faults.length} parts that are not {wanted}{#if measured.some((r) => r.label!.accepts)}, with {of('alarm').length} {of('alarm').length === 1 ? 'false alarm' : 'false alarms'}{/if}.{/if}</p>
      <p class="quiet">{#if measured.length}With {measured.length} pictures, one picture is {Math.round(100 / measured.length)} points of that{on === 'all' ? ', and these are pictures that were worked with' : ''}.{/if}{#if of('unlabelled').length}{' '}{of('unlabelled').length} without a label are not counted.{/if}{#if of('waiting').length}{' '}Waiting for {of('waiting').length}.{/if}</p>
      {#if since && (since.fixed.length || since.broken.length)}
        <p data-testid="since"><span class="quiet">Since the last change ({live.prior?.what}):</span>{#if since.fixed.length}{' '}<b class="good">fixed {since.fixed.map(nameOf).join(', ')}</b>{/if}{#if since.broken.length}{' '}<b class="bad">broke {since.broken.map(nameOf).join(', ')}</b>{/if}</p>
      {/if}
    </section>

    {#each GROUPS as [kind, name, means] (kind)}
      {@const these = of(kind)}
      {#if these.length}
        <section class="card" data-testid="group-{kind}">
          <div class="cardhead"><b>{name}</b><span class="count">{these.length}</span><span class="quiet">{means}</span></div>
          <div class="tiles">
            {#each these as r (r.s)}
              <div class="tile" data-testid="mistake-{r.s}">
                <Pic sample={r.s} w={170} />
                <b class="cut">{nameOf(r.s)}</b>
                <span class="cut"><i class="dot" style:background={r.label?.color}></i>Labelled {r.label?.name}</span>
                <span class="cut">{#if r.says}<i class="dot ring" style:--c={classOf(r.says)?.color}></i>Says {say(r.says)}{:else}<span class="quiet">Says nothing</span>{/if}</span>
                {#if fixing === r.s}
                  <span class="classes">{#each data.labels.filter((l) => l.id !== r.label?.id) as l (l.id)}<button class="chip" onclick={() => { data.label(r.s, l.id); fixing = null; }}><i class="dot" style:background={l.color}></i>{l.name}</button>{/each}</span>
                {:else}
                  <span class="acts"><a class="link" href="#/live" onclick={() => live.show(r.s)}>Open in the workflow</a><button class="link" onclick={() => (fixing = r.s)}>The label is wrong</button></span>
                {/if}
              </div>
            {/each}
          </div>
        </section>
      {/if}
    {/each}
    {#if measured.length && measured.every((r) => r.kind === 'right')}<section class="card"><b class="good">No mistake on these pictures.</b></section>{/if}

    {#if lines.length}
      <section class="card" data-testid="bounds">
        <div class="cardhead"><b>Where the workflow draws its lines</b><span class="quiet">Each dot is a picture, in the colour of its label. Pull a bound: the mistakes above move with it.</span></div>
        {#each lines as l (l.n.id)}
          <div class="bound" data-testid="bound-{l.n.id}">
            <div class="says"><b class="cut">{l.n.title}</b><span class="quiet cut">{l.what} from</span>
              <span class="pull"><Pull value={l.kept.least} min={0} max={100} label="{l.n.title} at least" onhold={(v) => live.hold(l.n.id, 'least', v)} onkeep={() => live.keep()} ondrop={() => live.drop('value')} /></span><span class="quiet">to</span>
              <span class="pull"><Pull value={l.kept.most} min={0} max={100} label="{l.n.title} at most" onhold={(v) => live.hold(l.n.id, 'most', v)} onkeep={() => live.keep()} ondrop={() => live.drop('value')} /></span></div>
            <Dots of={l.dots} least={l.least} most={l.most} sample={live.sample} onpick={(s) => live.show(s)} />
          </div>
        {/each}
      </section>
    {/if}

    <section class="card">
      <button class="fold" aria-expanded={details} data-testid="details" onclick={() => (details = !details)}><span class="grow"><b>Details</b> <span class="quiet">what each class was called</span></span><span class="quiet">{details ? '−' : '+'}</span></button>
      {#if details}
        <table>
          <thead><tr><th>Labelled</th>{#each data.labels as c (c.id)}<th>says {c.name}</th>{/each}<th>says nothing</th></tr></thead>
          <tbody>{#each table as row (row.l.id)}<tr><th><i class="dot" style:background={row.l.color}></i>{row.l.name}</th>{#each row.cells as n, i (i)}<td class:hit={data.labels[i]?.id === row.l.id && n > 0} class:zero={!n}>{n}</td>{/each}</tr>{/each}</tbody>
        </table>
      {/if}
    </section>
    <Options group="study" /><Options group="results" /><Options group="beyond" />
  {/if}
</div>

<style>
  .evaluate { max-width: 980px; padding: 18px 28px 40px; display: grid; gap: 10px; }
  .ask { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: var(--t-3); } .ask .pick button { padding: 0 14px; white-space: nowrap; } .ask .pick button:disabled { opacity: 0.5; }
  .card { padding: 12px 16px 14px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); display: grid; gap: 8px; }
  .big { font-size: 18px; font-weight: 600; line-height: 1.35; } .tag { font-size: var(--t-1); font-weight: 600; color: var(--accent); margin-right: 8px; vertical-align: 2px; }
  .cardhead { display: flex; align-items: baseline; gap: 8px; font-size: var(--t-3); flex-wrap: wrap; } .cardhead .quiet { font-size: var(--t-2); }
  .count { padding: 0 7px; border-radius: 9px; background: var(--field); font-size: var(--t-1); font-weight: 600; }
  .tiles { display: flex; flex-wrap: wrap; gap: 10px; }
  .tile { display: grid; gap: 2px; width: 170px; } .tile b { margin-top: 3px; }
  .acts, .classes { display: flex; gap: 10px; flex-wrap: wrap; margin-top: 2px; }
  .link { color: var(--accent); text-decoration: none; border-radius: var(--r-1); } .link:hover { text-decoration: underline; }
  .chip { display: inline-flex; align-items: center; height: 22px; padding: 0 8px; border-radius: 11px; background: var(--field); } .chip:hover { background: var(--active); }
  .bound { display: grid; gap: 4px; padding-top: 6px; } .says { display: flex; align-items: center; gap: 8px; } .pull { width: 64px; flex: none; }
  .fold { display: flex; align-items: center; gap: 8px; width: 100%; text-align: left; border-radius: var(--r-1); font-size: var(--t-3); }
  table { border-collapse: collapse; justify-self: start; } th, td { padding: 4px 12px; text-align: right; font-weight: 400; } thead th { color: var(--text-3); font-size: var(--t-1); } tbody th { text-align: left; }
  td.hit { color: var(--good); font-weight: 600; } td.zero { color: var(--text-3); } td:not(.hit):not(.zero) { color: var(--bad); font-weight: 600; }
</style>
