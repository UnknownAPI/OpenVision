<script lang="ts">
  // What is chosen, and nothing else. Essential values first; what is as it
  // comes is one line away; a reason stands where it belongs.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import { graph, needed, typeName, type PortDef } from './graph.svelte';
  import { runs } from './runs.svelte';
  import Scrub from './Scrub.svelte';

  let { ask = '' }: { ask?: string } = $props();
  const node = $derived(graph.selected.size === 1 ? graph.node([...graph.selected][0]!) : undefined);
  let open = $state<Record<string, boolean>>({});
  let find = $state('');
  const constOf = (p: PortDef) => { const b = node?.inputs[p.id]; return b && 'const' in b ? b.const : undefined; };
  const sourceOf = (p: PortDef) => { const b = node?.inputs[p.id]; return !b ? null : 'connection' in b ? `${graph.title(graph.node(b.connection.node)!)} › ${b.connection.port}` : 'expression' in b ? `ƒ ${b.expression}` : 'input' in b ? `Input ${b.input}` : 'variable' in b ? `Variable ${b.variable}` : null; };
  const changed = (p: PortDef) => constOf(p) !== undefined && constOf(p) !== p.default;
  const all = $derived((node?.def.inputs ?? []).filter((p) => !find || `${p.display_name} ${p.description}`.toLowerCase().includes(find.toLowerCase())));
  const wired = $derived(all.filter((p) => sourceOf(p) !== null || (needed(p) && constOf(p) === undefined)));
  const values = $derived(all.filter((p) => !wired.includes(p) && (find || !p.advanced || changed(p))));
  const rare = $derived(all.filter((p) => !wired.includes(p) && !values.includes(p)));
  const results = $derived(node ? Object.entries(runs.valuesOf(node)) : []);
  const told = $derived(node ? runs.of(node.id) : null);
  function set(p: PortDef, v: unknown) {
    if (!node) return;
    const id = node.id;
    graph.commit(`Change ${p.display_name}`, { nodes: graph.nodes.map((n) => (n.id === id ? { ...n, inputs: v === undefined ? Object.fromEntries(Object.entries(n.inputs).filter(([k]) => k !== p.id)) : { ...n.inputs, [p.id]: { const: v } } } : n)) });
  }
</script>

{#snippet one(p: PortDef)}
  {@const v = constOf(p) ?? p.default}
  <div class="value">
    <span class="cut" title={p.description}>{p.display_name}{#if changed(p)}<button class="back" title="As it comes: {p.default}" aria-label="Reset {p.display_name}" onclick={() => set(p, undefined)}><RotateCcw size={11} /></button>{/if}</span>
    {#if typeof v === 'number'}<Scrub label={p.display_name} value={v} min={p.range?.min ?? null} max={p.range?.max ?? null} step={typeName(p.type) === 'core.int' ? 1 : 0.1} onchange={(n) => set(p, n)} />
    {:else if typeof v === 'boolean'}<label class="row"><input type="checkbox" checked={v} onchange={(e) => set(p, e.currentTarget.checked)} /><span class="quiet">{v ? 'On' : 'Off'}</span></label>
    {:else}<input class="field" aria-label={p.display_name} value={v === null || v === undefined ? '' : typeof v === 'object' ? JSON.stringify(v) : String(v)} placeholder="none" onchange={(e) => set(p, e.currentTarget.value)} />{/if}
  </div>
{/snippet}

<div class="props" data-testid="props">
  {#if node}
    <header>
      <h2>{graph.title(node)}</h2>
      <p class="quiet">{node.def.display_name} <span class="mono">{node.id}</span></p>
      <p class="about" class:whole={open.about}>{node.def.description}</p>
      <button class="link" onclick={() => (open.about = !open.about)}>{open.about ? 'Less' : 'More about it'}</button>
    </header>
    {#if node.def.inputs.length > 8}<input class="field find" placeholder="Find a setting" aria-label="Find a setting" bind:value={find} />{/if}
    {#if wired.length}
      <div class="sub">Reads</div>
      {#each wired as p (p.id)}<div class="from"><span class="cut">{p.display_name}</span><span class="cut {sourceOf(p) ? '' : 'warn'}">{sourceOf(p) ?? 'not connected'}</span></div>{/each}
    {/if}
    {#if values.length}<div class="sub">Settings</div>{#each values as p (p.id)}{@render one(p)}{/each}{/if}
    {#if rare.length}
      <button class="fold" aria-expanded={open.rare ?? false} onclick={() => (open.rare = !open.rare)} data-testid="more-settings"><ChevronRight size={12} />{rare.length} more, as they come</button>
      <div class="unfold" class:open={open.rare}><div inert={!open.rare}>{#each rare as p (p.id)}{@render one(p)}{/each}</div></div>
    {/if}
    {#if told}
      <div class="sub">Last run</div>
      <div class="from"><span>{told.status === 'ok' ? 'Took' : 'State'}</span><span>{told.status === 'ok' ? `${told.ms} ms` : told.status}</span></div>
      {#each results as [k, v] (k)}<div class="from"><span>{k}</span><span>{v}</span></div>{/each}
    {/if}
  {:else if graph.selected.size > 1}
    <header><h2>{graph.selected.size} nodes</h2><p class="quiet">Move, align, group or delete them together.</p></header>
  {:else}
    <header><h2>Industrial inspection</h2><p class="quiet">{graph.nodes.length} nodes</p></header>
    <div class="sub">Result for this picture</div>
    {#each [['Hole', runs.current.outputs.hole_diameter, 'px', runs.current.outputs.hole_ok], ['Height', runs.current.outputs.plate_height, 'px', runs.current.outputs.height_ok], ['Slot', '', '', runs.current.outputs.slot_ok], ['Bead', '', '', runs.current.outputs.bead_ok], ['Screws', '', '', runs.current.outputs.screws_ok], ['Scratches', '', '', runs.current.outputs.scratch_free], ['Surface', '', '', runs.current.outputs.clean]] as [name, v, unit, ok] (name)}
      <div class="from"><span>{name}</span><span>{typeof v === 'number' && v >= 0 ? `${v.toFixed(2)} ${unit}` : ''} <b class={ok ? 'good' : 'bad'}>{ok ? 'within' : 'not within'}</b></span></div>
    {/each}
    {#if ask}<p class="quiet ask">{ask}</p>{/if}
  {/if}
</div>

<style>
  .props { overflow-y: auto; height: 100%; padding-bottom: 20px; }
  header { padding: 12px 12px 8px; border-bottom: 1px solid var(--line); }
  h2 { font-size: var(--t-3); font-weight: 600; }
  .about { margin-top: 6px; color: var(--text-2); display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; user-select: text; }
  .about.whole { -webkit-line-clamp: unset; line-clamp: unset; }
  .link { color: var(--accent); font-size: var(--t-1); } .link:hover { text-decoration: underline; }
  .find { margin: 10px 12px 0; width: calc(100% - 24px); }
  .from, .value { display: grid; grid-template-columns: 42% 1fr; gap: 8px; align-items: center; padding: 3px 12px; min-height: 26px; }
  .from span:last-child { text-align: right; user-select: text; }
  .from b { font-weight: 600; }
  .value > span { color: var(--text-2); display: flex; align-items: center; gap: 4px; }
  .value .field { width: 100%; }
  .back { color: var(--accent); display: inline-flex; padding: 2px; }
  .fold { display: flex; align-items: center; gap: 5px; padding: 8px 10px; color: var(--text-2); width: 100%; }
  .fold :global(svg) { transition: rotate var(--m-unfold) var(--ease-out); } .fold[aria-expanded='true'] :global(svg) { rotate: 90deg; }
  .unfold { display: grid; grid-template-rows: 0fr; transition: grid-template-rows var(--m-unfold) var(--ease-both); }
  .unfold.open { grid-template-rows: 1fr; } .unfold > div { overflow: hidden; min-height: 0; }
  .ask { padding: 12px; }
</style>
