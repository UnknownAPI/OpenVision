<script lang="ts">
  // The live graph, to be tried by hand: pictures on the nodes, looking by
  // resting, a value, a wire or a node in the hand shown with everything behind
  // it, and one line that says what a change did. The page computes what it shows
  // (live/engine.ts); the application would ask the session.
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import { onMount, tick } from 'svelte';
  import Library from './live/Library.svelte';
  import LiveCanvas from './live/LiveCanvas.svelte';
  import Moves from './live/Moves.svelte';
  import Teach from './live/Teach.svelte';
  import Pull from './live/Pull.svelte';
  import Thumb from './live/Thumb.svelte';
  import Viewer from './live/Viewer.svelte';
  import { PUBLISHED, bound, kindOf, same } from './live/engine';
  import { DATASET, LABELS, SAMPLES, classOf, labelOf, live, nameOf, say, type Density, type Filter } from './live/live.svelte';

  const DENSITIES: [Density, string][] = [['names', 'Names'], ['ports', 'Ports'], ['pictures', 'Pictures']];
  const PACES: [number, string][] = [[0, 'As it is'], [40, '40 ms more'], [250, '250 ms more']];
  let open = $state(false);
  let about = $state(true);
  /** The node library, in the left sidebar as in the application. It can be put away. */
  let library = $state(true);
  let lib = $state<{ focus(): void }>();
  async function toLibrary() {
    library = true;
    await tick();
    lib?.focus();
  }

  const comparing = $derived(!!live.hand || !!live.prior);
  const phase = $derived(live.before ? 'Before' : (live.hand?.word ?? live.prior?.as ?? 'Up to date'));
  const what = $derived(live.hand?.what ?? live.prior?.what ?? `${live.doc.length} nodes`);
  const here = $derived.by(() => {
    if (!comparing) return PUBLISHED.map((p) => `${p.name} ${say(live.view(p.node).told?.outputs?.[p.out] ?? null, p)}`).join(', ');
    if (!live.hand && live.prior?.doc === live.doc) return 'no result changed';
    const r = live.reach;
    if (r.back < r.all) return `${r.back} of ${r.all} nodes answered`;
    const p = live.published;
    if (p.length) return p.map((d) => `${d.name} ${d.from} → ${d.to}`).join(', ');
    return live.changes.length ? 'no output changed' : 'nothing changed';
  });
  /** What the change does over the dataset, measured against what people said: that is what a change is for. */
  const others = $derived.by((): { text: string; how?: 'good' | 'bad' }[] => {
    const p = live.pictures;
    const n = SAMPLES.length;
    if (p.done < n) return [{ text: `${p.done} of ${n} pictures` }];
    if (!comparing || live.before) return [{ text: `${p.right} of ${p.labelled} right${p.none ? `, ${p.none} without an answer` : ''}` }];
    // A label that was changed changes what is right, not what the workflow does.
    if (!live.hand && live.prior?.doc === live.doc) return [{ text: `${p.right} of ${p.labelled} right, was ${p.right - p.fixed.length + p.broken.length}` }];
    const told: { text: string; how?: 'good' | 'bad' }[] = [];
    if (p.fixed.length) told.push({ text: `fixes ${p.fixed.length}`, how: 'good' });
    if (p.broken.length) told.push({ text: `breaks ${p.broken.length}`, how: 'bad' });
    const rest = p.differ.filter((s) => !p.fixed.includes(s) && !p.broken.includes(s)).length;
    if (told.length) return rest ? [...told, { text: `${rest} more differ` }] : told;
    if (p.flipped.length) return [{ text: `${p.flipped.length} of ${n} change outcome, none fixed or broken` }];
    if (p.differ.length) return [{ text: `${p.differ.length} of ${n} pictures differ, no outcome changes` }];
    return [{ text: `all ${n} pictures the same` }];
  });
  const FILTERS: [Filter, string][] = [['all', 'All'], ['wrong', 'Wrong'], ['changed', 'Changed'], ...LABELS.map((l): [Filter, string] => [`label:${l.id}`, l.name])];
  const tiles = $derived(live.working);
  /** What T teaches a model from: the picture the pointer rests on, else the one the selected node gives. */
  function teachNow() {
    const picture = (s: { node: string; out: string } | null) => (s && live.doc.some((n) => n.id === s.node) && kindOf(live.node(s.node)!).outputs.find((o) => o.id === s.out)?.type === 'image' ? s : null);
    const own = (id: string) => { const p = kindOf(live.node(id)!).outputs.find((o) => o.type === 'image'); return p ? { node: id, out: p.id } : null; };
    const t = picture(live.peek) ?? picture(live.selected ? own(live.selected) : null);
    if (!t) { live.said = 'Select a node that gives a picture to teach a model from it.'; return; }
    open = false;
    live.openTeach(t.node, t.out);
  }
  /** What X looks past: the selected node. Pressed again, or let go after being held, it is looked at again. */
  const HOLD_MS = 400;
  let held = 0;
  function muteNow() {
    const id = live.muted ?? live.selected;
    if (!id) { live.said = 'Select a node to see the workflow without it.'; return; }
    open = false;
    held = live.mute(id) ? performance.now() : 0;
  }
  const took = $derived(!live.work || live.reach.back < live.reach.all ? '' : `${live.work.ms < 1 ? '<1' : Math.round(live.work.ms)} ms`);
  const sel = $derived(live.selected ? live.node(live.selected) : undefined);
  const selView = $derived(sel ? live.view(sel.id) : undefined);
  const same_ = $derived(live.reach.all - live.changes.length);
  const count = $derived((live.hand?.doc ?? live.doc).length);
  const beside = $derived.by(() => {
    if (!live.pin || !live.peek) return null;
    const r = live.peek.at;
    return { left: Math.min(innerWidth - 290, r.right + 12), top: Math.max(40, Math.min(innerHeight - 250, r.top - 30)) };
  });

  onMount(() => {
    void live.load();
    const down = (e: KeyboardEvent) => {
      const typing = (e.target as Element).closest?.('input, textarea, select');
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (typing) return;
      if (mod && k === 'z' && !e.shiftKey) { e.preventDefault(); live.undo(); }
      else if (mod && (k === 'y' || (k === 'z' && e.shiftKey))) { e.preventDefault(); live.redo(); }
      else if (mod || e.altKey) return;
      else if (k === 'b') { if (!e.repeat) live.before = true; }
      else if (k === 'p') live.togglePin();
      else if (k === 'm') { if (!e.repeat) muteNow(); }
      else if (k === 'n') { e.preventDefault(); void toLibrary(); }
      else if (e.key === 'Enter' && live.muted) { e.preventDefault(); live.takeOut(); }
      else if (k === 't') { if (live.teach) live.closeTeach(); else teachNow(); }
      else if (e.key === 'PageDown' || e.key === 'PageUp') { e.preventDefault(); live.step(e.key === 'PageDown' ? 1 : -1); }
      else if (e.key === 'Escape') { if (live.menu) live.closeMenu(); else if (live.teach) live.closeTeach(); else if (live.hand || live.carry) { live.drop(); live.setDown(); } else if (open) open = false; else if (live.moves) live.unask(); else live.settle(); }
    };
    const up = (e: KeyboardEvent) => {
      const k = e.key.toLowerCase();
      if (k === 'b') live.before = false;
      // Held, M is a look that ends with the key; tapped, it stays until it is tapped again.
      else if (k === 'm') { if (held && performance.now() - held > HOLD_MS) live.drop('mute'); held = 0; }
    };
    const away = () => (live.before = false);
    addEventListener('keydown', down, true);
    addEventListener('keyup', up, true);
    addEventListener('blur', away);
    return () => { removeEventListener('keydown', down, true); removeEventListener('keyup', up, true); removeEventListener('blur', away); };
  });
</script>

<div class="p" class:lib={library}>
  {#if library}<nav class="left" aria-label="Node library"><Library bind:this={lib} onhide={() => (library = false)} /></nav>{/if}
  <main>
    {#if !library}<button class="float icon show" aria-label="Show the node library" title="Node library (N)" data-testid="show-library" onclick={() => (library = true)}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3" /><path d="M9 4v16" /></svg></button>{/if}
    {#if live.ready}<SvelteFlowProvider><LiveCanvas /></SvelteFlowProvider>{:else}<p class="quiet wait">Reading the pictures…</p>{/if}
    {#if open && comparing}
      <div class="float changed" role="dialog" aria-label="What changed" data-testid="what-changed">
        <div class="head"><span class="grow cut">{what}</span><button class="icon" aria-label="Close" onclick={() => (open = false)}>✕</button></div>
        <div class="cap">On {nameOf(live.sample)}</div>
        {#each live.changes as c (c.node)}
          <button class="item" onclick={() => (live.selected = c.node)}>
            <span class="cut name">{c.title}</span>
            <span class="grow cut">{#if c.says}<span class={c.bad ? 'bad' : 'accent'}>{c.says}</span>{:else}{c.outs.map((d) => (d.share !== undefined ? `${d.name}: ${d.share < 0.001 ? 'under 0.1' : (d.share * 100).toFixed(1)} % of the pixels` : `${d.name} ${d.from} → ${d.to}`)).join(', ')}{/if}</span>
          </button>
        {:else}<p class="quiet row-like">{live.reach.back < live.reach.all ? 'Waiting for the answers.' : 'No node gives anything else.'}</p>{/each}
        {#if same_ > 0 && live.reach.back === live.reach.all}<p class="quiet row-like">{same_} {same_ === 1 ? 'node was' : 'nodes were'} computed again and gave the same.</p>{/if}
        <p class="quiet row-like">{count - live.reach.all} of {count} nodes are not behind the change.</p>
        <div class="cap">On the other pictures</div>
        {#each live.pictures.differ.filter((s) => s !== live.sample) as s (s)}
          {@const o = live.outcome(s)}
          <button class="item" onclick={() => live.show(s)}>
            <span class="cut name">{nameOf(s)}</span>
            <span class="grow cut">{PUBLISHED.flatMap((p, i) => (o.was?.[i] === o.now?.[i] ? [] : [`${p.name} ${say(o.was?.[i], p)} → ${say(o.now?.[i], p)}`])).join(', ')}</span>
            {#if o.fixed}<b class="good">Fixed</b>{:else if o.broken}<b class="bad">Broken</b>{/if}
          </button>
        {:else}<p class="quiet row-like">{live.pictures.done < SAMPLES.length ? `${live.pictures.done} of ${SAMPLES.length} looked at.` : 'None gives anything else.'}</p>{/each}
        <div class="foot">
          {#if live.muted}<span class="quiet grow"><span class="key">Enter</span> takes it out. <span class="key">Esc</span> looks at it again.</span>
          {:else if live.hand}<span class="quiet grow">Letting go keeps it. <span class="key">Esc</span> does not.</span>
          {:else}<span class="quiet grow"><span class="key">Esc</span> takes the marks away.</span><button class="btn" onclick={() => { live.undo(); open = false; }}>Undo</button>{/if}
        </div>
      </div>
    {/if}
    {#if live.moves && !open}<Moves />{/if}
    {#if live.teach && !open}<Teach />{/if}
    <div class="float view">
      <div class="pick" role="radiogroup" aria-label="What a node shows">
        {#each DENSITIES as [id, name] (id)}<button role="radio" aria-checked={live.density === id} class:on={live.density === id} onclick={() => (live.density = id)}>{name}</button>{/each}
      </div>
    </div>
    <div class="float bar">
      <button class="line" data-state={phase} data-testid="line" aria-expanded={open} disabled={!comparing} onclick={() => { open = !open; if (open) live.unask(); }} title={comparing ? 'What changed' : ''}>
        <b>{phase}</b><span class="cut what" title={what}>{what}</span><span class="cut here" data-testid="line-here">{here}</span><span class="cut" data-testid="line-others">{#each others as o, i (i)}{i ? ', ' : ''}<span class={o.how}>{o.text}</span>{/each}</span><span class="quiet took">{took}</span>
      </button>
      <span class="hold" class:on={live.before}><span class="key">B</span> before</span>
      <button class="icon" aria-label="Undo" title="Undo (Ctrl Z)" disabled={!live.past.length} onclick={live.undo}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5" /><path d="M4 9h10a6 6 0 0 1 0 12h-3" /></svg></button>
      <button class="icon" aria-label="Redo" title="Redo (Ctrl Y)" disabled={!live.future.length} onclick={live.redo}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m15 14 5-5-5-5" /><path d="M20 9H10a6 6 0 0 0 0 12h3" /></svg></button>
    </div>
  </main>

  <section class="set" aria-label="Dataset">
    <div class="sethead">
      <span class="cut dsname" title="The dataset of the example: its pictures, and for each the outcome a person expects">{DATASET}</span>
      <div class="filters" role="radiogroup" aria-label="Pictures that are gone through">
        {#each FILTERS as [f, name] (f)}
          {@const n = SAMPLES.filter((s) => live.meets(f, s)).length}
          <button role="radio" aria-checked={live.filter === f} class:on={live.filter === f} disabled={!n && live.filter !== f} data-testid="filter-{f}" onclick={() => live.choose(f)}>
            {#if f.startsWith('label:')}<i class="dot" style:background={LABELS.find((l) => f === `label:${l.id}`)?.color}></i>{/if}{name}<span class="quiet">{n}</span>
          </button>
        {/each}
      </div>
      <span class="grow"></span>
      <span class="quiet cut keys"><span class="key">PgUp</span><span class="key">PgDn</span>{tiles.length === SAMPLES.length ? 'through the pictures' : `through these ${tiles.length}`}</span>
    </div>
    <div class="strip" role="listbox" aria-label="Pictures" aria-orientation="horizontal">
      {#each tiles as s (s)}
        {@const o = live.outcome(s)}
        {@const cls = classOf(o.shown?.at(-1))}
        {@const label = labelOf(s)}
        <button class="sample" role="option" aria-selected={s === live.sample} class:on={s === live.sample} class:differs={o.differs || o.relabelled} data-testid="sample-{s}" data-verdict={o.verdict} onclick={() => live.show(s)}
          onkeydown={(e) => { const by = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0; if (by) { e.preventDefault(); const next = tiles[tiles.indexOf(s) + by]; if (next) { live.show(next); (e.currentTarget[by > 0 ? 'nextElementSibling' : 'previousElementSibling'] as HTMLElement | null)?.focus(); } } }}>
          <span class="thumb">
            {#if live.ready}<Thumb value={live.picture(s)} w={116} h={87} />{/if}
            {#if o.verdict === 'right'}<i class="verdict right" title="Agrees with its label">✓</i>{:else if o.verdict === 'wrong'}<i class="verdict wrong" title="Disagrees with its label">✕</i>{:else if o.verdict === 'none'}<i class="verdict wrong" title="Gave no answer">?</i>{/if}
            {#if !live.before && o.fixed}<b class="mark fixed">Fixed</b>{:else if !live.before && o.broken}<b class="mark broken">Broken</b>{/if}
          </span>
          <span class="cut">{nameOf(s)}</span>
          <span class="cut res">{#if !o.shown}<span class="quiet">…</span>{:else}<b class:quiet={!cls}>{#if cls}<i class="dot" style:background={cls.color}></i>{cls.name}{:else}No answer{/if}</b>{#if live.before || !o.differs}<span class="quiet">{' · '}{say(o.shown[0])} {PUBLISHED[0].name.toLowerCase()}</span>{:else if o.flipped}<em>{', was '}{say(o.was?.at(-1))}</em>{:else}<span class="quiet">{' · '}{say(o.now?.[0])}</span><em>{', was '}{say(o.was?.[0])}</em>{/if}{/if}</span>
          <span class="cut lab quiet">{#if label}<i class="dot" style:background={label.color}></i>Labelled {label.name}{:else}Not labelled{/if}</span>
        </button>
      {:else}<p class="quiet none">No picture is like that now.</p>{/each}
    </div>
  </section>

  <aside>
    <Viewer />
    <div class="scroll">
      {#if sel && selView}
        {@const kind = kindOf(sel)}
        <div class="sub">{sel.title}</div>
        <p class="quiet says">{kind.says}</p>
        {#if live.doc.includes(sel)}
          {@const w = live.without(sel.id)}
          {@const off = live.muted === sel.id}
          <p class="says mute">
            <button class="btn" aria-pressed={off} disabled={'why' in w} data-testid="mute" title="The workflow as if this node were not there (M; held, only while it is held)" onclick={() => { open = false; held = 0; live.mute(sel.id); }}>{off ? 'Muted' : 'Mute'} <span class="key">M</span></button>
            {#if off}<button class="btn main" data-testid="take-out" onclick={() => live.takeOut()}>Take it out <span class="key">Enter</span></button>{/if}
            {#if 'why' in w}<span class="quiet" data-testid="mute-why">{w.why}</span>{:else if !off}<span class="quiet">The workflow as if it were not there.</span>{/if}
          </p>
        {/if}
        {#each kind.inputs as p (p.id)}
          {@const b = bound(sel, p)}
          {#if p.rule && b && 'from' in b}
            {@const c = classOf(p.rule.cls)}
            <div class="prop">
              <span class="cut">{live.node(b.from)?.title}</span>
              <button class="means" title="What this check means" onclick={(e) => live.openRule(sel.id, p.id, { x: e.clientX, y: e.clientY })}>{p.rule.when ? 'Yes' : 'No'}{' → '}<i class="dot" style:background={c?.color}></i>{c?.name}</button>
            </div>
          {:else if b || !p.optional}
          <div class="prop">
            <span class="cut">{p.name}</span>
            {#if b && 'const' in b}
              {#if typeof b.const === 'boolean'}<button class="switch" role="switch" aria-checked={b.const} aria-label={p.name} onclick={() => live.set(sel.id, p.id, !b.const)}><i></i></button>
              {:else}<Pull value={b.const} min={p.min} max={p.max} step={p.step} unit={p.unit} label={p.name} onhold={(x) => live.hold(sel.id, p.id, x)} onkeep={() => live.keep()} ondrop={() => live.drop('value')} />{/if}
            {:else if b}<span class="cut quiet">{live.node(b.from)?.title} › {kindOf(live.node(b.from)!).outputs.find((o) => o.id === b.out)?.name}</span>
            {:else}<span class="bad">needed</span>{/if}
          </div>
          {/if}
        {/each}
        {#if sel.otherwise}<div class="prop"><span class="cut">Otherwise</span><span><i class="dot" style:background={classOf(sel.otherwise)?.color}></i>{say(sel.otherwise)}</span></div>{/if}
        <div class="cap">Gives</div>
        {#each kind.outputs as p (p.id)}
          {@const now = selView.told?.outputs?.[p.id]}
          {@const differs = !!selView.was && !same(selView.was.outputs?.[p.id], now)}
          <div class="prop gives" class:differs>
            <span class="cut">{p.name}</span>
            <span class="cut">{#if p.type === 'image'}{differs ? 'another picture' : now ? 'a picture' : 'nothing'}{:else}{#if differs}<s>{say(selView.was?.outputs?.[p.id] ?? null)}</s>{' → '}{/if}{say(now ?? null)}{/if}</span>
            {#if p.type !== 'image' && live.doc.includes(sel)}<button class="askb" title="Which values before it change it" onclick={() => { open = false; live.ask(sel.id, p.id); }}>What moves it?</button>
            {:else if p.type === 'image' && live.doc.includes(sel)}<button class="askb" title="A model taught from what this gives over the dataset (T)" data-testid="teach-from-{p.id}" onclick={() => { open = false; live.openTeach(sel.id, p.id); }}>Teach a model</button>{/if}
          </div>
        {/each}
        {#if sel.model}
          {@const m = live.modelOf(sel.id)}
          {@const from = sel.inputs.image}
          <div class="cap">Its model</div>
          <p class="says pad">{#if m}Taught with {m.on.length} {m.on.length === 1 ? 'picture' : 'pictures'} labelled {live.wanted?.name}: {m.on.map(nameOf).join(', ')}.{/if}
            {#if live.outdated(sel.id)}<span class="warn" data-testid="outdated">What it reads has changed since: it was taught with other pictures than it gets now.</span>{/if}</p>
          {#if from && 'from' in from && live.doc.includes(sel)}<p class="says"><button class="btn" data-testid="teach-again" onclick={() => { open = false; live.openTeach(from.from, from.out, sel.id); }}>Teach it again</button></p>{/if}
        {/if}
      {:else}
        <p class="quiet says pad">Select a node to see its settings.</p>
      {/if}

      <button class="cap fold" aria-expanded={about} onclick={() => (about = !about)}>This page <span class="quiet">{about ? '−' : '+'}</span></button>
      {#if about}
        <p class="quiet says">To see how waiting looks, each step can be made to take longer.</p>
        <div class="pick pace" role="radiogroup" aria-label="Each step takes">{#each PACES as [ms, name] (ms)}<button role="radio" aria-checked={live.delay === ms} class:on={live.delay === ms} onclick={() => live.pace(ms)}>{name}</button>{/each}</div>
        <ul>
          <li>Rest on a node's picture, an output or a wire: the picture above shows it until you leave. Zoom in first; it stays there.</li>
          <li>Pull a number, on the node or here. Everything behind it follows. Let go keeps it, <span class="key">Esc</span> does not.</li>
          <li>Drag an output onto another input that fits and wait a moment before letting go.</li>
          <li>Drag an output and let go over nothing: the nodes that take it, each with what it would give. The arrow keys show one in the graph before it is chosen.</li>
          <li>Double-click a wire: the nodes that go into it, each with what the outputs would become.</li>
          <li>The node library is at the left, as in the application. Press <span class="key">N</span> and type to find a node. Take a node from it as in the workbench: it is in your hand as it will lie, a line shows what it lines up with, a wire to a port close by is proposed, and a wire it comes over opens at once. <span class="key">Alt</span> holds all of that off, <span class="key">Esc</span> puts it back. What this page adds: the node in an opened wire is shown with what it would give, and beside a port after a moment of rest.</li>
          <li>With a node selected, rest on a row of the library that can follow it (the ones with a dot): the graph shows it there, with what it would give. A double-click or <span class="key">Enter</span> adds it, as in the workbench; one press adds nothing.</li>
          <li>Select Find Screws and press "What moves it?" beside Count: the values before it, the nearest to changing it first. Pull one there.</li>
          <li>Choose Wrong below: the pictures that disagree with their label. Change something and the line says how many that fixes and how many it breaks.</li>
          <li>The Outcome node asks its checks in their order. Drag a Yes or No onto its free row to make it a check, and wait a moment: the line says how many pictures that fixes.</li>
          <li>Press a check's class on that node: other classes, the other answer, another place, each with what it would fix and break.</li>
          <li>Press "Labelled …" on the Outcome node or under the picture to say what the part is. It is a step like any other, and undone like one.</li>
          <li>Select Plate Only and press <span class="key">T</span>, or "Teach a model" beside a picture it gives: what a model would get on every picture, then how far each picture is from what it learned. Keep adds it as a node, and as a check if you leave that on.</li>
          <li>Teach one from Smooth as well: the whole picture, where the part lies differently each time. It cannot tell them apart, and says so.</li>
          <li>Select Remove Specks and press <span class="key">M</span>, or "Mute": the workflow as if the node were not there. What read it reads what it read, and the line says what that fixes and breaks. Held, <span class="key">M</span> looks only as long as it is held. <span class="key">Enter</span> takes the node out, <span class="key">Esc</span> looks at it again. Find Screws cannot be muted, and says why.</li>
          <li>Hold <span class="key">B</span>: the graph and the picture as they were.</li>
          <li>Click the line below the graph: what changed, on this picture and on the others.</li>
          <li>Zoom far out: names and pictures stay readable.</li>
          <li><span class="key">P</span> keeps the picture above; resting then opens beside the node.</li>
        </ul>
        <p class="quiet says"><b>Real:</b> the eleven pictures and their labels, which are the example's dataset file; its plates are rendered, not photographed. <b>Played:</b> everything computed. The model is a stand-in as well: it compares pixels with the pictures it was taught with, is taught in a moment, and each picture labelled Good is asked of a model taught without it. The page has small stand-ins for ten nodes, so the numbers and the times are the page's, not OpenVision's. The node library holds the page's eight kinds; the application's is found the same way and holds every node of the installation. A label changed here is not written to the dataset file. Muting is a look only: nothing of it is kept unless the node is taken out. Deleting a node that cannot be muted and taking a wire away are not here.</p>
      {/if}
    </div>
  </aside>
</div>

{#if beside && live.peek}
  {@const pv = live.view(live.peek.node)}
  <div class="float beside" style:left="{beside.left}px" style:top="{beside.top}px">
    <Thumb value={pv.told?.outputs?.[live.peek.out]} backdrop={live.picture()} w={264} h={198} />
    <span class="cut">{live.node(live.peek.node)?.title} › {kindOf(live.node(live.peek.node)!).outputs.find((o) => o.id === live.peek!.out)?.name}</span>
  </div>
{/if}
<div class="said" aria-live="polite">{live.said}</div>

<style>
  .p { --left: 0px; display: grid; grid-template-columns: var(--left) minmax(0, 1fr) 348px; grid-template-rows: minmax(0, 1fr) 206px; height: 100%; background: var(--canvas); --mark: oklch(0.8 0.14 200); }
  .p.lib { --left: 272px; }
  .left { grid-row: 1 / 3; grid-column: 1; min-height: 0; margin: 8px 0 8px 8px; background: var(--surface); border-radius: var(--r-4); box-shadow: var(--rim), var(--shadow-1); overflow: hidden; }
  .show { position: absolute; left: 12px; top: 10px; z-index: 4; width: 32px; height: 32px; border-radius: 10px; }
  main { position: relative; grid-column: 2; min-width: 0; min-height: 0; }
  .wait { position: absolute; inset: 0; display: grid; place-items: center; }
  aside { grid-row: 1 / 3; grid-column: 3; display: flex; flex-direction: column; min-height: 0; margin: 8px 8px 8px 0; background: var(--surface); border-radius: var(--r-4); box-shadow: var(--rim), var(--shadow-1); overflow: hidden; }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; padding-bottom: 12px; border-top: 1px solid var(--line); }
  .says { padding: 0 16px 8px; } .pad { padding-top: 14px; }
  .cap { display: flex; width: 100%; padding: 12px 16px 4px; color: var(--text-3); font-size: var(--t-1); font-weight: 600; }
  .fold { justify-content: space-between; margin-top: 8px; border-top: 1px solid var(--line); border-radius: 0; }
  .prop { display: grid; grid-template-columns: 108px minmax(0, 1fr); align-items: center; gap: 8px; min-height: 32px; padding: 2px 16px; color: var(--text-2); }
  .prop > :last-child { color: var(--text); }
  .means { justify-self: start; display: inline-flex; align-items: center; white-space: pre; height: 26px; padding: 0 8px; margin-left: -8px; border-radius: var(--r-2); } .means:hover { background: var(--hover); }
  .gives { grid-template-columns: 108px minmax(0, 1fr) auto; }
  .gives.differs > :nth-child(2) { color: var(--accent); font-weight: 600; }
  .prop > .askb { color: var(--text-3); font-size: var(--t-1); padding: 2px 6px; border-radius: var(--r-1); } .prop > .askb:hover { color: var(--accent); background: var(--hover); } s { color: var(--text-3); font-weight: 400; }
  .switch { width: 30px; height: 18px; border-radius: 9px; background: var(--line-2); position: relative; justify-self: start; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--raised); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 12px 0; }
  .pace { margin: 0 16px 8px; }
  ul { margin: 6px 16px 10px; padding-left: 14px; display: grid; gap: 5px; color: var(--text-2); }

  .bar { position: absolute; left: 12px; right: 12px; bottom: 10px; display: flex; align-items: center; gap: 8px; padding: 5px 6px; }
  /* How much a node shows is a way of looking, not a part of the workflow: it stays out of the bar. */
  .view { position: absolute; right: 12px; top: 10px; padding: 3px; border-radius: 14px; } .view .pick { background: none; padding: 0; }
  .line { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; height: 32px; padding: 0 12px; border-radius: var(--r-2); transition: background var(--m-press) var(--ease-out); }
  .line:not(:disabled):hover { background: var(--hover); }
  .line b { flex: none; width: 82px; }
  .line:is([data-state='Preview'], [data-state^='If']) b { color: var(--accent); }
  .line:is([data-state='Kept'], [data-state='Undone'], [data-state='Done again']) b { color: var(--good); }
  .line > span { flex: 0 6 auto; min-width: 0; } .line .what { flex-shrink: 60; color: var(--text-2); } .line .here { flex-shrink: 1; font-weight: 600; } .line .took { margin-left: auto; flex: none; }
  .hold { flex: none; color: var(--text-3); padding: 0 6px; border-radius: var(--r-1); } .hold.on { color: var(--accent); background: var(--chosen); }
  .icon:disabled { opacity: 0.35; }
  .changed { position: absolute; left: 12px; bottom: 64px; width: min(560px, calc(100% - 24px)); max-height: calc(100% - 90px); overflow-y: auto; padding-bottom: 6px; }
  .changed .item { gap: 12px; margin: 0 6px; width: calc(100% - 12px); } .changed .name { flex: none; width: 124px; color: var(--text-2); }
  .row-like { padding: 4px 16px; }
  .foot { display: flex; align-items: center; gap: 8px; padding: 8px 10px 4px 16px; margin-top: 6px; border-top: 1px solid var(--line); }

  .set { grid-column: 2; display: flex; flex-direction: column; min-width: 0; }
  .sethead { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 14px; flex: none; }
  .dsname { flex: none; max-width: 180px; font-weight: 600; }
  .filters { display: flex; gap: 2px; min-width: 0; overflow-x: auto; }
  .filters button { flex: none; display: inline-flex; align-items: center; gap: 5px; height: 24px; padding: 0 9px; border-radius: var(--r-2); color: var(--text-2); font-size: var(--t-1); transition: background var(--m-press) var(--ease-out); }
  .filters button:hover { background: var(--hover); } .filters button.on { background: var(--chosen); color: var(--text); font-weight: 600; } .filters button:disabled { opacity: 0.4; }
  .dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; flex: none; margin-right: 5px; } .filters .dot { margin-right: 0; }
  .keys { display: flex; align-items: center; gap: 4px; flex: 0 1 auto; font-size: var(--t-1); }
  .strip { flex: 1; min-height: 0; display: flex; gap: 6px; padding: 2px 12px 10px; overflow-x: auto; }
  .none { align-self: center; padding: 0 6px; }
  .thumb { position: relative; }
  .verdict { position: absolute; right: 4px; top: 4px; width: 17px; height: 17px; display: grid; place-items: center; border-radius: 50%; font: 700 10px var(--sans); color: white; }
  .verdict.right { background: var(--good); } .verdict.wrong { background: var(--bad); }
  .mark { position: absolute; left: 4px; top: 4px; padding: 0 6px; border-radius: 8px; font-size: 10.5px; line-height: 17px; color: white; }
  .mark.fixed { background: var(--good); } .mark.broken { background: var(--bad); }
  .sample { flex: none; width: 128px; display: grid; align-content: start; gap: 1px; padding: 6px; border-radius: var(--r-3); font-size: var(--t-1); text-align: left; outline: 1.5px solid transparent; outline-offset: -1.5px; transition: background var(--m-press) var(--ease-out); }
  .sample:hover { background: var(--hover); } .sample.on { background: var(--chosen); }
  .sample.differs { outline-color: var(--accent); outline-style: dashed; }
  .thumb { display: block; height: 87px; border-radius: 6px; overflow: hidden; background: var(--field); }
  .res em { font-style: normal; color: var(--accent); }

  .beside { position: fixed; z-index: 30; display: grid; gap: 4px; padding: 6px 6px 5px; font-size: var(--t-1); color: var(--text-2); pointer-events: none; border-radius: var(--r-3); }
  .beside :global(canvas) { border-radius: 8px; }
  .said { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .mute { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; } .mute .btn { display: inline-flex; align-items: center; gap: 6px; flex: none; }
  .mute .btn[aria-pressed='true'] { background: var(--chosen); color: var(--accent); }
  .mute .btn.main .key { background: rgb(255 255 255 / 0.22); color: inherit; box-shadow: none; }
</style>
