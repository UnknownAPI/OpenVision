<script lang="ts">
  // Labelling, with the help that used to be the Proposals tab. The middle is
  // always pictures. A label is given with a number key or a press; suggested
  // labels are drawn dashed on the same tiles, the few wrong ones are struck,
  // and Enter accepts the rest in one step. Nothing suggested is a label
  // before a person accepted it.
  import { live, nameOf, say } from '../live/live.svelte';
  import { data, type Show, type Source } from './data.svelte';
  import Pic from './Pic.svelte';
  import Options from './Options.svelte';
  import { GROUPS, opts } from './opt.svelte';
  import Pull from '../live/Pull.svelte';

  let asking = $state(false);
  let grid = $state<HTMLDivElement>();
  const shows = $derived<[Show, string, string?][]>([
    ['all', 'All'], ['unlabelled', 'No label'],
    ...data.labels.map((l): [Show, string, string] => [`class:${l.id}`, l.name, l.color]),
    ...(data.source ? [['suggested', 'Suggested'] as [Show, string]] : []),
    ...(data.review.size ? [['review', 'To look at again'] as [Show, string]] : []),
  ]);
  const tiles = $derived(data.samples.filter((s) => data.meets(data.show, s)));
  const sel = $derived(data.samples.includes(live.sample) ? live.sample : (data.samples[0] ?? ''));
  const sg = $derived(data.suggestions);
  const taken = $derived(Object.keys(sg).filter((s) => data.taken(s)));
  const sures = $derived(Object.values(sg).flatMap((x) => (x.sure === undefined ? [] : [x.sure])));
  const bins = $derived(Array.from({ length: 10 }, (_, i) => sures.filter((v) => Math.min(9, Math.floor(v / 10)) === i).length));
  const SOURCES = $derived<{ id: Source; name: string; says: string; n: number; why: string }[]>([
    { id: 'workflow', name: 'The open workflow', says: 'What its Outcome says of each picture.', n: Object.keys(data.suggested('workflow')).length, why: live.doc.some((n) => n.rules) ? '' : 'It says no class.' },
    { id: 'alike', name: 'Look-alikes', says: `The label of the labelled picture that looks most like it, compared as ${data.seenAs.title} shows them.`, n: Object.keys(data.suggested('alike')).length, why: data.samples.some((s) => live.labels[s]) ? '' : 'Label one picture of each class first.' },
  ]);
  const asked = $derived(data.samples.filter((s) => data.also || !live.labels[s]).length);
  const sourceName = $derived(SOURCES.find((s) => s.id === data.source)?.name ?? '');

  function move(by: number) {
    const i = tiles.indexOf(sel);
    const next = tiles[i < 0 ? 0 : Math.max(0, Math.min(tiles.length - 1, i + by))];
    if (next) { live.show(next); grid?.querySelector<HTMLElement>(`[data-sample="${next}"]`)?.scrollIntoView({ block: 'nearest' }); }
  }
  /** How many tiles are in a row of the grid, as it is laid out now. */
  function across(): number {
    const all = [...(grid?.querySelectorAll<HTMLElement>('.tile') ?? [])];
    return Math.max(1, all.filter((t) => t.offsetTop === all[0]?.offsetTop).length);
  }
  function key(e: KeyboardEvent) {
    if ((e.target as Element).closest?.('input, textarea') || e.ctrlKey || e.metaKey || e.altKey) return;
    const k = e.key.toLowerCase();
    const n = Number(e.key);
    if (e.key === 'ArrowRight') move(1); else if (e.key === 'ArrowLeft') move(-1);
    else if (e.key === 'ArrowDown') move(across()); else if (e.key === 'ArrowUp') move(-across());
    else if (n >= 1 && n <= data.labels.length) data.label(sel, data.labels[n - 1]!.id);
    else if (e.key === '0' || e.key === 'Backspace') data.label(sel, null);
    else if (k === 'r') data.mark(sel);
    else if (k === 'a' && sg[sel]) data.accept(sel);
    else if (k === 'x' && sg[sel]) data.no(sel);
    else if (e.key === 'Enter' && data.source && taken.length) data.accept();
    else if (e.key === 'Escape' && (asking || data.source)) { asking = false; data.ask(null); }
    else return;
    e.preventDefault();
  }
  /** The folded options of this tab: one line of them, and one group open at a time. */
  const MORE = ['shown', 'suggest', 'further'];
  const more = $derived(MORE.find((g) => opts.unfolded[g]) ?? null);
</script>

<svelte:window onkeydown={key} />
{#if !data.steps.pictures || !data.steps.classes}
  <div class="first">
    <p class="big">{data.steps.pictures ? 'Name what a part can be first.' : 'There is no picture to label yet.'}</p>
    <p class="quiet">{data.steps.pictures ? 'A label is one of the classes of the dataset, and it has none.' : 'A dataset starts with its pictures.'}</p>
    <button class="btn main" onclick={() => (data.tab = 'setup')}>To Set up</button>
  </div>
{:else}
<div class="label">
  <div class="bar">
    <div class="chips" role="radiogroup" aria-label="Pictures that are shown">
      {#each shows as [id, name, color] (id)}
        {@const n = data.samples.filter((s) => data.meets(id, s)).length}
        <button role="radio" aria-checked={data.show === id} class:on={data.show === id} data-testid="show-{id}" onclick={() => (data.show = id)}>{#if color}<i class="dot" style:background={color}></i>{/if}{name}<span class="quiet">{n}</span></button>
      {/each}
    </div>
    <span class="grow"></span>
    {#if data.source}
      <span class="from">Suggested by <b>{sourceName}</b></span>
      {#if sures.length}
        <span class="hist" aria-hidden="true">{#each bins as b, i (i)}<i class:off={(i + 1) * 10 <= data.floor} style:height="{b ? 4 + (b / Math.max(...bins)) * 14 : 2}px"></i>{/each}</span>
        <span class="quiet">at least</span><span class="pull"><Pull value={data.floor} min={0} max={100} label="Only suggestions at least this alike" onhold={(v) => (data.floor = v)} onkeep={() => {}} ondrop={() => {}} /></span><span class="quiet">alike</span>
      {/if}
      <button class="btn" data-testid="stop-suggesting" onclick={() => data.ask(null)}>Stop<span class="key">Esc</span></button>
    {:else}
      <button class="btn" class:main={data.unlabelled.length > 0} aria-expanded={asking} data-testid="suggest" onclick={() => (asking = !asking)}>Suggest labels</button>
    {/if}
  </div>

  {#if asking && !data.source}
    <div class="sources" data-testid="sources">
      {#each SOURCES as s (s.id)}
        <button class="source" disabled={!s.n} data-testid="source-{s.id}" onclick={() => { asking = false; data.ask(s.id); }}>
          <b>{s.name}</b><span class="quiet">{s.says}</span>
          <span class={s.n ? 'accent' : 'quiet'}>{s.n ? `Has a suggestion for ${s.n} of ${asked} pictures` : s.why || `Has nothing to suggest for these ${asked} pictures`}</span>
        </button>
      {/each}
      <div class="scope">
        <button class="switch" role="switch" aria-checked={data.also} aria-label="Also where my label says something else" data-testid="also" onclick={() => (data.also = !data.also)}><i></i></button>
        <span>Also where my label says something else<br /><span class="quiet">They are shown beside the label. Nothing replaces a label by itself.</span></span>
      </div>
      <p class="quiet more">In the application also: a workflow file, a model file, pointing at a thing to outline it, and the shapes of one picture carried to the others. <button class="more-link" data-testid="more-suggest" onclick={() => { asking = false; opts.go('O21'); }}>More about where suggestions come from</button></p>
    </div>
  {/if}

  <div class="body">
    <div class="grid" bind:this={grid} role="listbox" aria-label="Pictures">
      {#each tiles as s (s)}
        {@const l = live.label(s)}
        {@const x = sg[s]}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="tile" class:on={s === sel} class:takes={x && data.taken(s)} class:left={x && !data.taken(s)} role="option" tabindex="-1" aria-selected={s === sel} data-sample={s} data-testid="tile-{s}" onclick={() => live.show(s)}>
          <Pic sample={s} w={150} />
          {#if data.review.has(s)}<span class="flag" title="To look at again">again</span>{/if}
          {#if data.divided && data.part(s) === 'test'}<span class="flag test" title="Kept for the test">test</span>{/if}
          <span class="cut name">{nameOf(s)}</span>
          <span class="cut is">{#if l}<i class="dot" style:background={l.color}></i>{l.name}{:else}<span class="quiet">No label</span>{/if}</span>
          {#if x}
            <span class="sugg" data-testid="suggestion-{s}">
              <span class="cut grow"><i class="dot ring" style:--c={data.labels.find((c) => c.id === x.cls)?.color}></i>{say(x.cls)}{#if x.sure !== undefined}<span class="quiet">{' · '}{x.sure} alike</span>{/if}</span>
              <button class="mini" title="Accept this one (A)" aria-label="Accept {say(x.cls)} for {nameOf(s)}" onclick={(e) => { e.stopPropagation(); data.accept(s); }}>✓</button>
              <button class="mini" class:struck={data.left.has(s)} title="Not this one (X)" aria-label="Not {say(x.cls)} for {nameOf(s)}" aria-pressed={data.left.has(s)} onclick={(e) => { e.stopPropagation(); data.no(s); }}>✕</button>
            </span>
          {/if}
        </div>
      {:else}<p class="quiet none">{data.show === 'unlabelled' ? 'Every picture has a label.' : data.show === 'suggested' ? 'Nothing is suggested for these pictures.' : 'No picture here.'}</p>{/each}
    </div>

    {#if sel}
      {@const l = live.label(sel)}
      {@const x = sg[sel]}
      {@const says = data.says(sel)}
      <aside data-testid="one">
        <Pic sample={sel} w={300} />
        <p class="what"><b class="cut">{nameOf(sel)}</b>{#if data.divided}<span class="quiet">{data.part(sel) === 'test' ? 'kept for the test' : 'to work with'}</span>{/if}</p>
        <div class="choices" role="radiogroup" aria-label="What this part is">
          {#each data.labels as c, i (c.id)}
            <button role="radio" aria-checked={l?.id === c.id} class:on={l?.id === c.id} class:offered={x?.cls === c.id} data-testid="say-{c.id}" onclick={() => data.label(sel, c.id)}><i class="dot" style:background={c.color}></i><span class="grow cut">{c.name}</span>{#if x?.cls === c.id}<span class="quiet">suggested</span>{/if}<span class="key">{i + 1}</span></button>
          {/each}
          <button role="radio" aria-checked={!l} class:on={!l} onclick={() => data.label(sel, null)}><span class="grow quiet">No label</span><span class="key">0</span></button>
        </div>
        {#if x?.like}<div class="like"><Pic sample={x.like} w={92} /><span>Looks most like {nameOf(x.like)}, labelled {live.label(x.like)?.name}.<br /><span class="quiet">{x.sure} alike of 100, compared as {data.seenAs.title} shows them.</span></span></div>{/if}
        <p class="quiet wf">The open workflow says {says ? say(says) : 'nothing'}{#if l && says}{' '}<b class={says === l.id ? 'good' : 'bad'}>{says === l.id ? '✓' : '✕'}</b>{/if}. <a class="link" href="#/live">Open it there</a></p>
        <button class="btn" aria-pressed={data.review.has(sel)} onclick={() => data.mark(sel)}>{data.review.has(sel) ? 'Looked at again' : 'Look at it again later'}<span class="key">R</span></button>
      </aside>
    {/if}
  </div>

  {#if data.source}
    <div class="sweep" data-testid="sweep">
      <span class="grow">{#if taken.length}<b>{taken.length}</b> would become {taken.length === 1 ? 'a label' : 'labels'}{:else}Nothing would become a label{/if}{#if Object.keys(sg).length > taken.length}<span class="quiet">, {Object.keys(sg).length - taken.length} left out</span>{/if}. <span class="quiet">Strike the wrong ones with <span class="key">X</span> or ✕.</span></span>
      <button class="btn main" disabled={!taken.length} data-testid="accept" onclick={() => data.accept()}>Accept {taken.length}<span class="key">Enter</span></button>
    </div>
  {:else}
    <p class="hint quiet"><span class="key">←</span><span class="key">→</span> through the pictures, <span class="key">1</span>…<span class="key">{data.labels.length}</span> says what it is, <span class="key">0</span> takes the label away, <span class="key">Ctrl Z</span> undoes.</p>
  {/if}
  <div class="restbox">
    <!-- One line while folded, so that it takes nothing from the pictures; one group at a time below it. -->
    <div class="restbar">
      {#each MORE as g (g)}
        {@const n = opts.in(g).filter((o) => opts.changed(o)).length}
        <button class="fold" aria-expanded={more === g} data-testid="fold-{g}" onclick={() => (opts.unfolded = { ...opts.unfolded, ...Object.fromEntries(MORE.map((x) => [x, x === g && more !== g])) })}>
          {GROUPS[g]!.title}<span class="quiet">{opts.in(g).length}</span>{#if n}<span class="accent" data-testid="differs-{g}">{n} not as {n === 1 ? 'it' : 'they'} started</span>{/if}
        </button>
      {/each}
    </div>
    {#if more}<div class="restrows"><Options group={more} bare /></div>{/if}
  </div>
</div>
{/if}

<style>
  .first { display: grid; justify-items: center; align-content: center; gap: 8px; height: 70%; } .big { font-size: var(--t-4); font-weight: 600; }
  .label { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .bar { display: flex; align-items: center; gap: 8px; padding: 10px 20px 8px; flex: none; }
  .chips { display: flex; gap: 2px; min-width: 0; overflow-x: auto; }
  .chips button { flex: none; display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 10px; border-radius: var(--r-2); color: var(--text-2); transition: background var(--m-press) var(--ease-out); }
  .chips button:hover { background: var(--hover); } .chips button.on { background: var(--chosen); color: var(--text); font-weight: 600; } .chips .dot { margin-right: 0; }
  .from { white-space: nowrap; } .pull { width: 70px; }
  .hist { display: flex; align-items: flex-end; gap: 2px; height: 20px; } .hist i { width: 5px; border-radius: 1.5px; background: var(--accent); } .hist i.off { background: var(--line-2); }
  .sources { display: grid; grid-template-columns: repeat(2, minmax(0, 300px)) minmax(0, 1fr); gap: 10px; padding: 2px 20px 12px; flex: none; animation: in var(--m-menu) var(--ease-out); }
  @keyframes in { from { opacity: 0; translate: 0 -4px; } }
  .source { display: grid; gap: 3px; padding: 12px 14px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); text-align: left; transition: background var(--m-press) var(--ease-out); }
  .source:not(:disabled):hover { background: var(--active); } .source:disabled { opacity: 0.6; }
  .scope { display: flex; align-items: flex-start; gap: 10px; padding: 12px 4px; } .more { grid-column: 1 / -1; }
  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 332px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, 162px); align-content: start; gap: 8px; padding: 4px 20px 16px; overflow-y: auto; }
  .tile { position: relative; display: grid; gap: 2px; padding: 6px; border-radius: var(--r-3); outline: 1.5px solid transparent; outline-offset: -1.5px; cursor: default; transition: background var(--m-press) var(--ease-out), outline-color var(--m-press) var(--ease-out); }
  .tile:hover { background: var(--hover); } .tile.on { background: var(--chosen); }
  .tile.takes { outline: 1.5px dashed var(--accent); } .tile.left { outline: 1.5px dashed var(--line-2); }
  .name { margin-top: 3px; font-weight: 600; } .is { color: var(--text-2); }
  .flag { position: absolute; top: 10px; left: 10px; padding: 0 6px; border-radius: 8px; font-size: 10.5px; line-height: 17px; background: var(--warn); color: var(--raised); } .flag.test { left: auto; right: 10px; background: var(--raised); color: var(--text-2); box-shadow: var(--rim); }
  .sugg { display: flex; align-items: center; gap: 3px; margin-top: 2px; color: var(--accent); } .tile.left .sugg > span { text-decoration: line-through; color: var(--text-3); }
  .mini { flex: none; width: 20px; height: 20px; border-radius: 6px; color: var(--text-2); font-size: 11px; } .mini:hover { background: var(--active); color: var(--text); } .mini.struck { background: var(--field); color: var(--bad); }
  .none { grid-column: 1 / -1; padding: 30px 6px; }
  aside { display: grid; align-content: start; gap: 10px; padding: 4px 20px 16px 12px; overflow-y: auto; }
  .what { display: flex; align-items: baseline; gap: 8px; } .what b { font-size: var(--t-3); }
  .choices { display: grid; gap: 3px; }
  .choices button { display: flex; align-items: center; gap: 4px; height: 32px; padding: 0 8px 0 12px; border-radius: var(--r-2); background: var(--field); text-align: left; transition: background var(--m-press) var(--ease-out); }
  .choices button:hover { background: var(--active); } .choices button.on { background: var(--chosen); font-weight: 600; box-shadow: inset 0 0 0 1.5px var(--accent); }
  .choices button.offered:not(.on) { background: none; outline: 1.5px dashed var(--accent); outline-offset: -1.5px; }
  .like { display: flex; gap: 10px; align-items: center; } .wf { line-height: 1.5; }
  .link { color: var(--accent); text-decoration: none; } .link:hover { text-decoration: underline; }
  .sweep { display: flex; align-items: center; gap: 10px; margin: 0 20px 10px; padding: 8px 8px 8px 14px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim), var(--shadow-1); flex: none; }
  .hint { padding: 0 20px 10px; flex: none; } .hint .key { margin: 0 2px; }
  .restbox { padding: 2px 14px 8px; flex: none; display: flex; flex-direction: column; max-height: 46%; min-height: 0; border-top: 1px solid var(--line); }
  .restbar { display: flex; gap: 4px; flex: none; flex-wrap: wrap; }
  .restbar .fold { display: inline-flex; align-items: center; gap: 7px; height: 30px; padding: 0 10px; border-radius: var(--r-2); color: var(--text-2); font-weight: 600; }
  .restbar .fold .quiet, .restbar .fold .accent { font-weight: 400; } .restbar .fold .accent { font-size: var(--t-1); }
  .restbar .fold:hover { background: var(--hover); } .restbar .fold[aria-expanded='true'] { background: var(--chosen); color: var(--text); }
  .restrows { min-height: 0; overflow-y: auto; padding: 2px 0 4px; }
  .more-link { color: var(--accent); } .more-link:hover { text-decoration: underline; }
  .switch { flex: none; width: 30px; height: 18px; border-radius: 9px; background: var(--line-2); position: relative; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--raised); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 12px 0; }
</style>
