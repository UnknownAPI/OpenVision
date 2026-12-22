<script lang="ts">
  // A model taught from what an output gives. First what it would see: the
  // output on every picture of the dataset, sorted by what the picture is for.
  // Then, once taught, how far each picture is from what it learned, on one
  // line, so that it is seen whether it can tell them apart. What was taught
  // is in the graph as a node before it is kept.
  import { live, nameOf, say, type Lesson } from './live.svelte';
  import Pull from './Pull.svelte';
  import Thumb from './Thumb.svelte';

  /** In a page of its own it is part of the page; over the graph it floats. */
  let { inline = false, keep = 'Keep' }: { inline?: boolean; keep?: string } = $props();
  const t = $derived(live.teach!);
  const lessons = $derived(live.lessons);
  const wanted = $derived(live.wanted?.name ?? 'accepted');
  const groups = $derived([
    { id: 'learn', name: 'Taught with', of: lessons.filter((l) => l.role === 'learn') },
    { id: 'check', name: 'Asked afterwards', of: lessons.filter((l) => l.role === 'check') },
    { id: 'none', name: 'Left out', of: lessons.filter((l) => l.role === 'none') },
  ].filter((g) => g.of.length));
  const own = $derived(lessons.filter((l) => l.role === 'learn').length);
  const rest = $derived(lessons.filter((l) => l.role === 'check').length);
  const waiting = $derived(lessons.some((l) => l.why === 'Waiting'));
  const TW = 62;
  const tall = (l: Lesson) => (l.value ? Math.round((TW * l.value.h) / l.value.w) : 41);

  // ---- once taught: every picture on one line ----
  const far = (l: Lesson) => t.far[l.sample];
  const placed = $derived(lessons.filter((l) => typeof far(l) === 'number'));
  /** As far as the line reaches: a little past the farthest picture, and past the bound. */
  const reach = $derived(Math.min(100, Math.max(20, Math.ceil((Math.max(t.most, ...placed.map((l) => far(l)!)) * 1.12) / 10) * 10)));
  const part = (v: number) => (Math.min(v, reach) / reach) * 100;
  /** Pictures that are as far as each other lie above each other. */
  const dots = $derived.by(() => {
    const rows: number[] = [];
    return [...placed].sort((a, b) => far(a)! - far(b)!).map((l) => {
      const x = part(far(l)!);
      let row = rows.findIndex((last) => x - last > 2.4);
      if (row < 0) row = rows.length;
      rows[row] = x;
      return { l, x, row };
    });
  });
  const lanes = $derived(Math.max(1, ...dots.map((d) => d.row + 1)));
  const nearest = $derived(lessons.filter((l) => l.role === 'check' && far(l) === t.others)[0]);
  const outcome = $derived(live.doc.find((n) => n.rules));
  /** The bound as it was before it was pulled. */
  let kept = 0;
  $effect(() => { if (t.state !== 'taught') kept = 0; });
  let main = $state<HTMLButtonElement>();
  $effect(() => { void t.state; if (!inline) main?.focus(); });
</script>

<div class="teach" class:float={!inline} class:inline role={inline ? 'group' : 'dialog'} aria-label="A model taught from {t.name}" data-testid="teach" data-state={t.state}>
  <div class="head"><span class="grow cut">{t.again ? `${live.node(t.again)?.title} taught again` : 'A model'}<span class="quiet">{' from '}{t.name}</span></span>{#if !inline}<button class="icon" aria-label="Close" onclick={() => live.closeTeach()}>✕</button>{/if}</div>
  <p class="quiet note">
    {#if t.state === 'taught'}How far each picture is from what it learned. A ring is a {wanted} part asked of a model taught without it.
    {:else}It learns what a part labelled {wanted} looks like here, and says of any picture how far it is from that. This is what it would get, on every picture of the dataset.{/if}
  </p>

  {#if t.state === 'taught'}
    <div class="scale" style:--lanes={lanes} data-testid="teach-scale">
      {#if t.check}<i class="zone" style:left="{part(t.most)}%"></i><i class="bound" style:left="{part(t.most)}%"></i>{/if}
      {#each dots as d (d.l.sample)}
        <button class="dot" class:ring={d.l.role === 'learn'} class:on={d.l.sample === live.sample} style:left="{d.x}%" style:bottom="{4 + d.row * 14}px" style:--c={d.l.label?.color}
          title="{nameOf(d.l.sample)}, labelled {d.l.label?.name}: {far(d.l)}{far(d.l) === 100 ? ' or more' : ''}" aria-label="{nameOf(d.l.sample)}, {far(d.l)}" onclick={() => live.show(d.l.sample)}></button>
      {/each}
    </div>
    <div class="axis quiet"><span>0</span><span>Difference</span><span>{reach}{reach === 100 ? ' and more' : ''}</span></div>
    <p class="note tells" data-testid="teach-tells">
      {#if t.own === null}<span class="quiet">It was taught with one picture, so it cannot be said how far another {wanted} part would be.</span>{#if t.others !== null}{' '}The nearest other picture is at {t.others}.{/if}
      {:else if t.others === null}<span class="quiet">A {wanted} part it had not seen is at most {t.own}. There is no other picture to ask it about.</span>
      {:else if t.own < t.others}<b class="good">It tells them apart.</b> A {wanted} part it had not seen: at most {t.own}. Every other picture: {t.others} and more.
      {:else}<b class="bad">It cannot tell them apart.</b> A {wanted} part it had not seen is at {t.own}, and {nearest ? nameOf(nearest.sample) : 'another picture'}, labelled {nearest?.label?.name}, at {t.others}.{/if}
    </p>
    {#if outcome && !t.again}
      <div class="check">
        <button class="switch" role="switch" aria-checked={t.check} aria-label="Also a check of {outcome.title}" data-testid="teach-check" onclick={() => live.teachCheck(!t.check)}><i></i></button>
        <span class:quiet={!t.check}>Also a check of {outcome.title}: more than</span>
        <Pull value={t.most} min={0} max={100} label="More than this is {say('bad')}" onhold={(v) => { kept ||= t.most + 1; live.teachCheck(true, v); }} onkeep={() => (kept = 0)} ondrop={() => { if (kept) live.teachCheck(t.check, kept - 1); kept = 0; }} />
        <span class:quiet={!t.check}>is <i class="cls" style:background="var(--bad)"></i>{say('bad')}</span>
      </div>
    {/if}
  {:else}
    <div class="seen" data-testid="teach-seen">
      {#each groups as g (g.id)}
        <div class="group">
          <div class="cap">{g.name} <b>{g.of.length}</b></div>
          <div class="tiles">
            {#each g.of as l (l.sample)}
              {@const asked = t.state === 'teaching' && l.sample in t.far}
              <button class="tile" class:on={l.sample === live.sample} class:asked title="{nameOf(l.sample)}{l.label ? `, labelled ${l.label.name}` : ''}{l.why ? `: ${l.why}` : ''}" onclick={() => live.show(l.sample)}>
                <span class="thumb" style:width="{TW}px" style:height="{tall(l)}px">{#if l.value}<Thumb value={l.value} w={TW} h={tall(l)} />{:else}<span class="quiet">none</span>{/if}</span>
                <span class="cut name">{#if l.label}<i class="cls" style:background={l.label.color}></i>{/if}{nameOf(l.sample)}</span>
              </button>
            {/each}
          </div>
          {#if g.id === 'none'}<p class="quiet why">{[...new Set(g.of.map((l) => l.why))].join('. ')}.</p>{/if}
        </div>
      {/each}
    </div>
  {/if}

  <div class="foot">
    {#if t.state === 'ask'}
      <span class="grow quiet cut">{#if waiting}Waiting for what it gives on every picture.{:else if !own}No picture labelled {wanted} gives a picture here: there is nothing to teach it with.{:else if own === 1}One picture to teach it with: it will not be known how far another {wanted} part is.{:else}{own} pictures to teach it with, {rest} to ask it about afterwards.{/if}</span>
      <button class="btn main" bind:this={main} disabled={!own || waiting} data-testid="teach-start" onclick={() => live.startTeach()}>Teach it</button>
    {:else if t.state === 'teaching'}
      <span class="grow" data-testid="teach-progress">Picture {Math.min(t.all, t.done + 1)} of {t.all}</span>
      <button class="btn" data-testid="teach-stop" onclick={() => live.stopTeach()}>Stop</button>
    {:else}
      <span class="grow quiet cut">{t.again ? 'The node asks the new one once this is kept.' : inline ? 'It is in the open workflow as it would be. Nothing is kept yet.' : 'It is in the graph as it would be. Nothing is kept yet.'}</span>
      <button class="btn" onclick={() => (inline ? live.openTeach(t.node, t.out, t.again) : live.closeTeach())}>Leave it{#if !inline}<span class="key">Esc</span>{/if}</button>
      <button class="btn main" bind:this={main} data-testid="teach-keep" onclick={() => live.keepTaught()}>{keep}</button>
    {/if}
  </div>
</div>

<style>
  .teach.inline { border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); }
  .teach.float { position: absolute; left: 12px; bottom: 64px; width: min(720px, calc(100% - 24px)); max-height: calc(100% - 120px); overflow-y: auto; }
  .note { padding: 0 16px 10px; } .tells { padding-top: 2px; }
  .seen { display: flex; flex-wrap: wrap; gap: 6px 22px; padding: 0 16px 4px; }
  .cap { font-size: var(--t-1); color: var(--text-2); padding-bottom: 6px; } .cap b { color: var(--text); margin-left: 3px; }
  .tiles { display: flex; flex-wrap: wrap; gap: 8px; }
  .tile { display: grid; gap: 4px; width: 62px; padding: 0; border-radius: 6px; text-align: left; transition: opacity var(--m-place) var(--ease-out); }
  .thumb { display: grid; place-items: center; border-radius: 6px; overflow: hidden; background: var(--field); font-size: var(--t-1); outline: 2px solid transparent; outline-offset: 1px; transition: outline-color var(--m-press) var(--ease-out); }
  .tile:hover .thumb { outline-color: var(--line-2); } .tile.on .thumb { outline-color: var(--accent); }
  .name { font-size: 10.5px; color: var(--text-2); } .tile.on .name { color: var(--text); }
  .teach[data-state='teaching'] .tile:not(.asked) { opacity: 0.4; }
  .cls { display: inline-block; width: 7px; height: 7px; border-radius: 50%; margin-right: 4px; }
  .why { font-size: var(--t-1); padding-top: 4px; max-width: 220px; }
  .scale { position: relative; height: calc(var(--lanes) * 14px + 12px); margin: 0 22px; border-bottom: 1px solid var(--line-2); }
  .zone { position: absolute; top: 0; bottom: 0; right: -6px; background: color-mix(in oklch, var(--bad) 12%, transparent); border-radius: 0 4px 0 0; }
  .bound { position: absolute; top: -2px; bottom: 0; width: 2px; margin-left: -1px; background: var(--text); transition: left var(--m-press) var(--ease-out); } .zone { transition: left var(--m-press) var(--ease-out); }
  .dot { position: absolute; width: 11px; height: 11px; margin-left: -5.5px; border-radius: 50%; background: var(--c); box-shadow: 0 0 0 1.5px var(--raised); transition: scale var(--m-press) var(--ease-out); }
  .dot.ring { background: var(--raised); box-shadow: inset 0 0 0 2.5px var(--c); }
  .dot:hover { scale: 1.3; } .dot.on { outline: 2px solid var(--accent); outline-offset: 1.5px; }
  .axis { display: flex; justify-content: space-between; margin: 3px 22px 8px; font-size: 10.5px; }
  .check { display: flex; align-items: center; gap: 8px; padding: 2px 16px 10px; white-space: nowrap; }
  .check :global(.box) { width: 76px; flex: none; }
  .switch { flex: none; width: 30px; height: 18px; border-radius: 9px; background: var(--line-2); position: relative; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--raised); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 12px 0; }
  .foot { display: flex; align-items: center; gap: 8px; padding: 8px 12px 10px 16px; }
  .foot .key { margin-left: 2px; }
</style>
