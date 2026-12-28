<script lang="ts" module>
  import { WIDTH } from './live.svelte';
  import { HEAD, HUE, PH, PW, ROW } from './shape';
</script>
<script lang="ts">
  // A node of the live graph. Its box is the same in every state: what changes
  // is the picture, the values, and an outline that says which answer this is.
  import { Handle, Position, useConnection, useUpdateNodeInternals, type NodeProps } from '@xyflow/svelte';
  import { bound, kindOf, same, type NodeDoc, type Port } from './engine';
  import { classOf, live, say } from './live.svelte';
  import Pull from './Pull.svelte';
  import Thumb from './Thumb.svelte';

  let { id, selected }: NodeProps = $props();
  const conn = useConnection();
  // A node that was only in the hand is asked once more after it left it: it answers as it last was.
  let last: NodeDoc | undefined;
  const node = $derived.by(() => (last = live.node(id) ?? last)!);
  /** As it is drawn: what it reads may be another node while something is in the hand. */
  const seen = $derived(live.drawn.find((n) => n.id === id) ?? node);
  /** Whose rows are drawn. While a wire is dragged they hold still, or the port under it would move away. */
  const shape = $derived(live.hand?.kind === 'wire' ? node : seen);
  const kind = $derived(kindOf(shape));
  const v = $derived(live.view(id));
  /** The output that says what the part is, where a node has one. */
  const verdict = $derived(kind.outputs.find((p) => p.type === 'class'));
  /** The check that decides on this picture: the first that applies, else none of them. */
  const fired = $derived.by(() => {
    if (!shape.rules) return '';
    for (const r of shape.rules) {
      const b = shape.inputs[r.port];
      const value = b && 'from' in b ? live.view(b.from).told?.outputs?.[b.out] : undefined;
      if (value === undefined) return '';
      if (value === r.when) return r.port;
    }
    return 'otherwise';
  });
  // Rows that change places keep the size of the node: the graph has to be told where its ports are now.
  const update = useUpdateNodeInternals();
  const ports = $derived(kind.inputs.map((p) => p.id).join());
  $effect(() => { void ports; const next = requestAnimationFrame(() => update(id)); return () => cancelAnimationFrame(next); });
  const main = $derived(kind.outputs.find((p) => p.type === 'image') ?? kind.outputs.find((p) => p.type === 'blobs'));
  /** Seen from far away a node is its name and its picture. */
  const film = $derived(live.zoom < 0.45);
  const wire = $derived(conn.current.inProgress && conn.current.fromHandle?.type === 'source' ? `${conn.current.fromHandle.nodeId}\n${conn.current.fromHandle.id}` : '');
  const fit = (p: Port) => { if (!wire) return ''; const [from, out] = wire.split('\n'); return live.fits(from!, out, id, p.id) ? 'fits' : 'misfit'; };
  const taking = (p: Port) => !!live.hand?.wire && !live.before && live.hand.wire.to === id && live.hand.wire.port === p.id;
  const why = $derived(live.why(v.told, v.look));
  const took = $derived(!v.told ? '' : v.told.ms < 1 ? '<1 ms' : `${Math.round(v.told.ms)} ms`);
  function text(p: Port): { was: string; now: string } {
    const now = v.told?.outputs?.[p.id];
    const to = v.told?.outputs ? say(now) : v.was?.outputs ? 'none' : '';
    const was = v.was?.outputs && !same(v.was.outputs[p.id], now) ? say(v.was.outputs[p.id] ?? null) : '';
    return { was: was === to ? '' : was, now: to };
  }
  const first = $derived(text(kind.outputs.find((p) => p.type === 'int' || p.type === 'bool') ?? kind.outputs[0]!));
  const rest = (p: Port, e: Event, now = false) => { if (!wire && !live.hand && !live.carry) live.rest(id, p.id, e.currentTarget as Element, now); };
</script>

<div class="face" class:selected class:film class:muted={live.muted === id} data-look={v.look} data-testid="node-{id}" style:width="{WIDTH}px" style:--z={1 / live.zoom}>
  {#if film}<div class="label cut">{node.title}{#if live.density === 'names' || (main && live.density === 'ports')}<b>{first.was ? `${first.was} → ` : ''}{first.now}</b>{/if}</div>{/if}
  <div class="title" style:height="{HEAD}px">
    <span class="cut grow" title={kind.says}>{node.title}</span>
    {#if live.muted === id}<span class="tag off" data-testid="muted-{id}">Muted</span>
    {:else if v.look === 'preview'}<span class="tag">{live.hand?.word ?? 'Preview'}</span>
    {:else if v.told?.error}<span class="ms bad">failed</span>
    {:else if v.told?.needs}<span class="ms">incomplete</span>
    {:else if v.told?.unreached}<span class="ms">not reached</span>
    {:else if node.model && live.outdated(id)}<span class="ms warn" title="What it reads has changed since it was taught">taught before</span>
    {:else if v.look !== 'waiting'}<span class="ms">{took}</span>{/if}
  </div>
  {#if live.density === 'pictures' && main}
    <div class="pic" role="img" aria-label="{node.title}, {main.name}" style:height="{PH}px" onpointerenter={(e) => rest(main, e)} onpointerleave={() => live.leave()}>
      <Thumb value={v.told?.outputs?.[main.id]} backdrop={live.picture()} w={PW} h={PH} />
      {#if why}<p class="why" class:calm={!!v.told?.needs}>{why}</p>{/if}
    </div>
  {/if}
  {#if verdict && live.density !== 'names'}
    {@const says = classOf(v.told?.outputs?.[verdict.id])}
    {@const label = live.label(live.sample)}
    <div class="verdict">
      <b class="cut">{#if says}<i class="dot" style:background={says.color}></i>{says.name}{:else}<span class="quiet">{why || 'No answer'}</span>{/if}</b>
      <button class="lab nodrag" title="What a person says this part is" data-testid="label-{id}" onclick={(e) => live.openLabel(live.sample, { x: e.clientX, y: e.clientY })}>
        {#if label}<i class="dot" style:background={label.color}></i>Labelled {label.name}{:else}Not labelled{/if}
        {#if label && says}<span class={says.id === label.id ? 'good' : 'bad'}>{says.id === label.id ? '✓' : '✕'}</span>{/if}
      </button>
    </div>
  {/if}
  {#if live.density === 'names'}
    {#each kind.inputs as p (p.id)}<Handle type="target" position={Position.Left} id={p.id} class={fit(p)} isConnectableStart={false} style="top: {HEAD / 2}px; --port: {HUE[p.type]}" />{/each}
    {#each kind.outputs as p (p.id)}<Handle type="source" position={Position.Right} id={p.id} class={wire ? 'misfit' : ''} style="top: {HEAD / 2}px; --port: {HUE[p.type]}" />{/each}
  {:else}
    <div class="body">
      {#each kind.inputs as p (p.id)}
        {@const b = bound(node, p) ?? bound(shape, p)}
        {@const from = bound(seen, p)}
        <div class="line" class:taking={taking(p)} class:fires={fired === p.id} style:height="{ROW}px" style:--port={HUE[p.type]}>
          <Handle type="target" position={Position.Left} id={p.id} class={fit(p)} isConnectableStart={false} />
          {#if p.rule && b && 'from' in b}
            {@const c = classOf(p.rule.cls)}
            <span class="cut grow">{live.node(b.from)?.title}</span>
            <button class="rule nodrag" title="What this check means" data-testid="rule-{id}-{p.id}" onclick={(e) => live.openRule(id, p.id, { x: e.clientX, y: e.clientY })}>{p.rule.when ? 'Yes' : 'No'}{' → '}<i class="dot" style:background={c?.color}></i>{c?.name}</button>
          {:else}
          <span class="cut" class:quiet={p.optional}>{p.name}</span>
          {#if b && 'const' in b}
            {#if typeof b.const === 'boolean'}
              <button class="switch nodrag" role="switch" aria-checked={b.const} aria-label={p.name} onclick={() => live.set(id, p.id, !b.const)}><i></i></button>
            {:else}
              <span class="value"><Pull bare value={b.const} min={p.min} max={p.max} step={p.step} label="{node.title} {p.name}" onhold={(x) => live.hold(id, p.id, x)} onkeep={() => live.keep()} ondrop={() => live.drop('value')} /></span>
            {/if}
          {:else if b}<span class="cut value quiet" class:other={!!from && 'from' in from && from.from !== b.from}>{live.node(from && 'from' in from ? from.from : b.from)?.title}</span>
          {:else if !p.optional}<span class="value bad">needed</span>{/if}
          {/if}
        </div>
      {/each}
      {#if shape.otherwise}
        {@const c = classOf(shape.otherwise)}
        <div class="line" class:fires={fired === 'otherwise'} style:height="{ROW}px"><span class="cut grow quiet">Otherwise</span><span class="rule"><i class="dot" style:background={c?.color}></i>{c?.name}</span></div>
      {/if}
      {#each kind.outputs as p (p.id)}
        {@const t = text(p)}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="line out" role="group" aria-label="{p.name} {t.now}" tabindex="0" style:height="{ROW}px" style:--port={HUE[p.type]}
          onpointerenter={(e) => rest(p, e)} onpointerleave={() => live.leave()} onfocus={(e) => rest(p, e, true)} onblur={() => live.leave()}>
          <span class="cut value" data-testid="out-{id}-{p.id}">{#if t.was}<s>{t.was}</s>{' → '}{/if}{t.now}</span><span class="cut">{p.name}</span>
          <Handle type="source" position={Position.Right} id={p.id} class={wire ? 'misfit' : ''} />
        </div>
      {/each}
    </div>
  {/if}
  {#if film && !main && live.density !== 'names'}<div class="big">{#if first.was}<s>{first.was}</s>{' → '}{/if}{first.now}</div>{/if}
</div>

<style>
  .face { position: relative; background: var(--raised); border: 1px solid transparent; background-clip: padding-box; border-radius: 12px; font-size: var(--t-1); box-shadow: var(--rim), var(--shadow-1); outline: 1.5px solid transparent; outline-offset: 3px; transition: border-color var(--m-press) var(--ease-out), outline-color var(--m-place) var(--ease-out); }
  .face:hover { box-shadow: 0 0 0 1px var(--line-2), var(--shadow-1); }
  .face.selected { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent), var(--shadow-2); }
  /* In the hand: a dashed line. Kept and different: a solid one. The same again: nothing. */
  .face[data-look='preview'] { outline: 1.5px dashed var(--accent); }
  .face[data-look='changed'] { outline-color: var(--accent); }
  /* Looked past: still there, and nothing reads it. */
  .face.muted { outline: 1.5px dashed var(--text-3); } .face.muted > :global(*) { opacity: 0.4; } .face.muted > .title { opacity: 1; } .face.muted > .title > .grow { opacity: 0.5; text-decoration: line-through; }
  .tag.off { color: var(--text-2); background: var(--field); }
  .face[data-look='waiting'] :is(.pic :global(canvas), .out .value) { opacity: 0.4; }
  .title { display: flex; align-items: center; gap: 6px; padding: 0 12px; font-size: var(--t-2); font-weight: 600; }
  .ms { font-weight: 400; font-size: 10.5px; color: var(--text-3); } .ms.bad { color: var(--bad); }
  .tag { font-weight: 600; font-size: 10.5px; color: var(--accent); }
  .pic { position: relative; margin: 0 5px; border-radius: 8px; overflow: hidden; background: var(--field); }
  .pic :global(canvas) { transition: opacity var(--m-place) var(--ease-out); }
  .why { position: absolute; inset: 0; display: grid; place-items: center; padding: 12px; text-align: center; color: var(--bad); background: color-mix(in oklch, var(--raised) 88%, transparent); }
  .why.calm { color: var(--text-3); }
  .verdict { display: grid; gap: 1px; margin: 0 5px; padding: 8px 8px 5px; border-radius: 8px; background: var(--field); }
  .verdict b { font-size: 15px; }
  .lab { display: flex; align-items: center; gap: 0; justify-self: start; margin-left: -5px; padding: 1px 5px; border-radius: var(--r-1); color: var(--text-2); } .lab:hover { background: var(--hover); color: var(--text); } .lab span { margin-left: 5px; font-weight: 700; }
  .dot { display: inline-block; flex: none; width: 7px; height: 7px; border-radius: 50%; margin-right: 5px; } .verdict b .dot { width: 9px; height: 9px; margin-right: 6px; }
  .rule { flex: none; display: inline-flex; align-items: center; height: 18px; padding: 0 6px; margin-right: -6px; border-radius: 9px; font-size: 10.5px; color: var(--text-3); white-space: pre; transition: background var(--m-press) var(--ease-out); }
  button.rule:hover { background: var(--hover); color: var(--text); }
  /* The check that decides on this picture. */
  .fires .rule { background: var(--chosen); color: var(--text); font-weight: 600; } .fires > .cut { color: var(--text); }
  .body { padding: 4px 0 5px; }
  .line { position: relative; display: flex; align-items: center; gap: 8px; padding: 0 12px; color: var(--text-2); }
  .line.taking > span { text-decoration: line-through; opacity: 0.6; }
  .value.other { color: var(--accent); }
  .value { margin-left: auto; color: var(--text); max-width: 62%; display: flex; justify-content: flex-end; transition: opacity var(--m-place) var(--ease-out); }
  .out .value { margin: 0 auto 0 0; display: block; }
  .out:focus-visible { outline-offset: -2px; }
  s { color: var(--text-3); text-decoration-thickness: 1px; }
  [data-look='preview'] .out .value:has(s), [data-look='changed'] .out .value:has(s) { color: var(--accent); font-weight: 600; }
  .switch { margin-left: auto; width: 24px; height: 14px; border-radius: 7px; background: var(--line-2); position: relative; flex: none; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; top: 2px; left: 2px; width: 10px; height: 10px; border-radius: 50%; background: var(--raised); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 10px 0; }
  /* From far away: the name above at the size of the screen, the picture, nothing to pull. */
  .film :is(.title, .body) { opacity: 0; pointer-events: none; }
  .label { position: absolute; left: 2px; right: 0; bottom: calc(100% + 5px * var(--z)); font-size: calc(11.5px * var(--z)); font-weight: 600; color: var(--text-2); line-height: 1.2; pointer-events: none; }
  .label b { color: var(--text); margin-left: 0.5em; }
  [data-look='preview'] .label b, [data-look='changed'] .label b { color: var(--accent); }
  .big { position: absolute; inset: 0; display: grid; place-items: center; font-size: calc(13px * var(--z)); font-weight: 600; pointer-events: none; }
</style>
