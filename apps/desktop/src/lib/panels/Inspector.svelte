<script lang="ts">
  // The chosen node: what it is, what can be set, what it gave. Everything is
  // derived from the node's definition in the backend catalog: there is no
  // per-node-type code.
  //
  // What is set by hand comes before what comes from other nodes; advanced
  // settings are folded away, unless a person pinned them for nodes of this
  // kind. How a node behaves in the editor (pauses, drawn small) is folded too.
  import CircleQuestionMark from '@lucide/svelte/icons/circle-question-mark';
  import File from '@lucide/svelte/icons/file';
  import Search from '@lucide/svelte/icons/search';
  import Settings2 from '@lucide/svelte/icons/settings-2';
  import Waypoints from '@lucide/svelte/icons/waypoints';
  import { Button } from '$lib/components/ui/button';
  import TypePicker from '$lib/editors/TypePicker.svelte';
  import { formatDuration } from '$lib/format';
  import type { InputRow } from '$lib/graph/projection';
  import ManyNodes from '$lib/properties/ManyNodes.svelte';
  import OutputRow from '$lib/properties/OutputRow.svelte';
  import PropertyRow from '$lib/properties/PropertyRow.svelte';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import { isConcrete, isSerializable } from '$lib/types';
  import BodiesSection from './BodiesSection.svelte';
  import OrderSection from './OrderSection.svelte';

  let { model }: { model: AppModel } = $props();

  /** From this many properties on there is a field to find one. */
  const MANY = 9;

  const view = $derived(model.graph.nodes.find((node) => node.id === model.selectedNode)?.data ?? null);

  /** The identifier is being changed, in place (F2 or a click on it). */
  let renaming = $state(false);
  /** One command: everything that names the node follows (`rename_node`). */
  async function rename(node: string, to: string) {
    renaming = false;
    const name = to.trim();
    if (name === '' || name === node) return;
    if (await model.edit({ op: 'rename_node', node, to: name })) model.select([name]);
  }
  // A registered node is described by the catalog, a structured operation
  // by the definition the backend derived for it.
  const definition = $derived(view ? (model.definitions.get(view.typeId)?.definition ?? model.current?.definitions[view.nodeId] ?? null) : null);
  const files = $derived(view ? model.bench.project.filesOf(model.doc?.path ?? null, model.scope, view.nodeId) : []);

  /** The node's values are tried; nothing of the workflow changes meanwhile. */
  const trying = $derived(view !== null && model.scope === null && model.trying.node === view.nodeId);
  /** Only a node that can simply be computed again is tried. */
  const triable = $derived(view !== null && model.scope === null && view.known && definition !== null && !definition.capabilities.side_effects && !definition.capabilities.stateful && view.bodies.length === 0);

  let turned = $state(0); // what is remembered does not announce itself
  const pins = $derived(turned >= 0 && view ? model.memory.get(`pinned:${view.typeId}`, '').split(',').filter(Boolean) : []);
  function pin(port: string) {
    if (!view) return;
    model.memory.set(`pinned:${view.typeId}`, (pins.includes(port) ? pins.filter((p) => p !== port) : [...pins, port]).join(','));
    turned += 1;
  }

  let wanted = $state('');
  const words = $derived(wanted.trim().toLowerCase().split(/\s+/).filter(Boolean));
  const found = (row: { id: string; name: string; description: string }) => words.every((w) => `${row.id} ${row.name} ${row.description}`.toLowerCase().includes(w));
  /** Something a person sets, rather than what another node gives. */
  const setting = (row: InputRow) => row.kind !== 'connection' && row.type !== null && isConcrete(row.type) && isSerializable(row.type, model.types);

  // A setting that does not matter now (applies_when) is left out, unless it
  // is set or wrong; a search finds every input.
  // Shown on request, for this node only.
  let everythingOf = $state<string | null>(null);
  const relevant = (row: InputRow) => everythingOf === view?.nodeId || row.applies || (row.kind !== 'default' && row.kind !== 'unbound') || row.hasError;
  const unused = $derived((view?.inputs ?? []).filter((r) => !relevant(r)).length);
  const groups = $derived.by(() => {
    if (words.length > 0) return [{ title: 'Found', rows: (view?.inputs ?? []).filter(found) }];
    const rows = (view?.inputs ?? []).filter(relevant);
    const first = rows.filter((r) => pins.includes(r.id));
    const open = rows.filter((r) => !r.advanced && !pins.includes(r.id));
    const plain = open.filter((r) => r.group === '');
    // What the node, or the subgraph it runs, puts together stays together.
    const titles = [...new Set(open.map((r) => r.group).filter(Boolean))];
    const [set, given] = [plain.filter(setting), plain.filter((r) => !setting(r))];
    return [
      { title: 'Pinned', rows: first },
      // One heading says enough where there is only one kind.
      { title: given.length > 0 ? 'Settings' : 'Inputs', rows: set },
      { title: set.length > 0 ? 'From other nodes' : 'Inputs', rows: given },
      ...titles.map((title) => ({ title, rows: open.filter((r) => r.group === title) })),
    ].filter((g) => g.rows.length > 0);
  });
  const advanced = $derived(words.length > 0 ? [] : (view?.inputs ?? []).filter((r) => r.advanced && !pins.includes(r.id) && relevant(r)));
  const breaks = $derived(view?.breakpoints ?? []);
  let more = $state(false);
</script>

{#snippet rows(list: InputRow[])}
  {#each list as row (row.id)}
    {#if view}<PropertyRow {model} {view} {row} {definition} {trying} {triable} pinned={pins.includes(row.id)} onpin={() => pin(row.id)} />{/if}
  {/each}
{/snippet}

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="inspector" data-node={view?.nodeId} data-type={view?.typeId}>
  <div class="ov-text min-h-0 flex-1 overflow-y-auto pb-4 text-xs" use:scrolled={[model.memory, 'inspector']}>
    {#if view}
      {#key view.nodeId}
        <div class="px-3 py-2">
          <div class="flex items-center gap-1">
            <div class="min-w-0 flex-1 truncate text-sm font-semibold">{view.title}</div>
            {#if triable && !trying}
              <button class="tool" title="Change values and preview the result before applying them to the workflow" disabled={model.debug.active} onclick={() => model.trying.begin(view.nodeId)} data-testid="try-values">Try values</button>
            {/if}
            {#if view.known && view.bodies.length === 0}<button class="tool" aria-label="Explain {view.title}" title="Explain this node (F1)" onclick={() => model.bench.learn.open(`node:${view.typeId}`)} data-testid="node-explain"><CircleQuestionMark class="size-3.5" /></button>{/if}
            <button class="tool" class:on={model.following} aria-pressed={model.following} aria-label="Highlight connected nodes" title="Highlight what this node reads and what reads it (Shift+F)" onclick={() => (model.following = !model.following)} data-testid="follow"><Waypoints class="size-3.5" /></button>
            <button class="tool" aria-expanded={more} aria-label="Node details" title="Details, breakpoints and display" onclick={() => (more = !more)} data-testid="node-more"><Settings2 class="size-3.5" /></button>
          </div>
          {#if renaming}
            <input
              class="ov-field mt-0.5 h-6 w-full font-mono text-2xs"
              aria-label="New identifier of {view.nodeId}"
              value={view.nodeId}
              spellcheck="false"
              data-testid="rename-node-field"
              {@attach (field: HTMLInputElement) => (field.focus(), field.select())}
              onkeydown={(event) => {
                if (event.key === 'Enter') void rename(view.nodeId, event.currentTarget.value);
                else if (event.key === 'Escape') (event.stopPropagation(), (renaming = false));
              }}
              onblur={(event) => renaming && void rename(view.nodeId, event.currentTarget.value)}
            />
          {:else}
          <div class="truncate font-mono text-2xs text-muted-foreground" title="Identifier of this node"><button class="max-w-full truncate rounded-sm text-left hover:text-foreground" title="Rename this node everywhere it is named (F2)" onclick={() => (renaming = true)} data-testid="rename-node">{view.nodeId}</button>{#if model.following && model.reach}<span class="font-sans" data-testid="reach"> · reads {model.reach.reads.size}, read by {model.reach.readBy.size}</span>{/if}</div>
          {/if}
          {#each view.bodies as body, index (index)}
            <button class="mt-1 mr-1 rounded-md bg-field px-1.5 py-0.5 font-mono text-2xs hover:bg-accent" title="Show the graph of this subgraph" data-testid="open-subgraph-{body.subgraph}" onclick={() => model.enterSubgraph(body.subgraph, view.nodeId)}>
              {view.bodies.length > 1 ? `${body.role}: ` : 'open '}{body.subgraph}
            </button>
          {/each}
          {#if !view.known && view.bodies.length > 0}
            <div class="mt-1 text-destructive">A subgraph this node runs does not exist. Create it, or remove the node.</div>
          {:else if !view.known}
            <div class="mt-1 text-destructive" data-testid="unavailable-reason">
              {#if view.missing?.capability}
                Needs {view.missing.capability} from extension {view.missing.extension}, which is
                unavailable here: {view.missing.reason}.
              {:else if view.missing?.extension && view.errors.some((d) => d.code === 'extension-missing')}
                Needs extension {view.missing.extension}{view.missing.recorded_version ? ` (version ${view.missing.recorded_version} when saved)` : ''}, which is not installed.
              {:else}
                This node type is not registered.
              {/if}
              Everything the workflow says about the node is kept and saved as it is.
            </div>
          {:else}
            <!-- Two lines say what it is for; the rest is read on request. -->
            <button class="mt-1 block w-full text-left text-muted-foreground {more ? '' : 'line-clamp-2'}" aria-expanded={more} title={more ? '' : view.description} onclick={() => (more = !more)} data-testid="node-description">{view.description}</button>
            {#if definition && (definition.capabilities.stateful || !definition.capabilities.deterministic || definition.capabilities.side_effects)}
              <div class="mt-1 flex flex-wrap gap-1 text-2xs">
                {#if definition.capabilities.side_effects}<span class="rounded-md bg-muted px-1.5 text-warning" title="Running this node changes something outside the workflow">Side effects</span>{/if}
                {#if definition.capabilities.stateful}<span class="rounded-md bg-muted px-1.5 text-muted-foreground" title="Its result depends on earlier runs">Stateful</span>{/if}
                {#if !definition.capabilities.deterministic}<span class="rounded-md bg-muted px-1.5 text-muted-foreground" title="The same inputs may give another result">Non-deterministic</span>{/if}
              </div>
            {/if}
          {/if}
          {#each files as file (file.path)}
            <button
              class="mt-1 flex max-w-full items-center gap-1.5 rounded-md px-1 py-0.5 text-2xs {file.missing ? 'text-destructive' : 'text-muted-foreground'} hover:bg-accent hover:text-foreground"
              title={file.missing ? `${file.path} is not there` : `Show ${file.path} in the project`}
              disabled={file.missing || !model.bench.project.all.some((entry) => entry.path === file.path)}
              data-testid="node-file"
              onclick={() => model.bench.project.reveal(file.path)}
            >
              <File class="size-3 shrink-0" /><span class="truncate">{file.path}</span>
            </button>
          {/each}
          <div class="mt-2 rounded-lg bg-field px-2 py-1.5 text-2xs text-muted-foreground" class:hidden={!more && breaks.length === 0} data-opener="node-more">
            <div class="flex items-center gap-3" title="Pause a debug run (Ctrl+F5) at this node">
              Breakpoint
              {#each ['before', 'after'] as const as when (when)}
                <label class="flex items-center gap-1">
                  <input type="checkbox" class="size-3.5 accent-destructive" checked={breaks.includes(when)} onchange={() => model.debug.toggle(view.nodeId, when)} data-testid="breakpoint-{when}" />
                  {when}
                </label>
              {/each}
              <button class="tool ml-auto" title="Debug: go on to this node and pause before it, once (starts a debug run if none is in progress)" disabled={model.debug.active && !model.debug.paused} onclick={() => model.debug.runTo(view.nodeId)} data-testid="run-to-node">Run to here</button>
            </div>
            <label class="mt-1 flex items-center gap-1">
              <input type="checkbox" class="size-3.5 accent-primary" checked={view.collapsed} onchange={(event) => model.updateLayout({ op: 'set_collapsed', node: view.nodeId, collapsed: event.currentTarget.checked })} />
              Collapse on the canvas
            </label>
            <dl class="mt-1.5 grid grid-cols-[5rem_minmax(0,1fr)] gap-x-2 gap-y-0.5 border-t pt-1.5" data-testid="node-details">
              <dt>Node type</dt><dd class="truncate font-mono" title={view.typeId}>{view.typeId}{definition ? ` v${definition.version}` : ''}</dd>
              {#if view.category}<dt>Category</dt><dd class="truncate">{view.category}</dd>{/if}
              {#if view.extension}<dt>Extension</dt><dd class="truncate">{view.extension}</dd>{/if}
            </dl>
          </div>
        </div>

        {#if trying}
          <div class="sticky top-0 z-10 mx-2 flex flex-wrap items-center gap-2 rounded-lg bg-muted px-2 py-1 text-2xs" data-testid="trying" data-level={model.trying.pending ? '' : (model.trying.shown?.level ?? '')}>
            <span class="min-w-0 flex-1">Preview: the workflow is unchanged.{model.trying.pending ? ' …' : ''}</span>
            {#if model.trying.reused.length > 0}<span class="w-full text-muted-foreground" title="Their results from the last run were used as they were: only what the change reaches ran" data-testid="try-reused">Not run again, results reused: <span class="font-mono">{model.trying.reused.join(', ')}</span></span>{/if}
            <Button size="xs" disabled={!model.trying.changed} onclick={() => model.trying.keep()} data-testid="try-keep">Apply</Button>
            <Button size="xs" variant="outline" onclick={() => model.trying.discard()} data-testid="try-discard">Discard</Button>
            <label class="flex w-full items-center gap-1 text-2xs text-muted-foreground"><input type="checkbox" class="size-3.5 accent-primary" bind:checked={model.trying.further} onchange={() => model.trying.look()} data-testid="try-further" />Include downstream nodes</label>
          </div>
        {/if}
        <BodiesSection {model} {view} />

        {#if view.errors.length + view.warnings.length > 0}
          <div class="px-3 py-2" data-testid="inspector-diagnostics">
            {#each [...view.errors, ...view.warnings] as diagnostic, index (index)}
              <div class:text-destructive={diagnostic.severity === 'error'} class:text-warning={diagnostic.severity === 'warning'}>
                {diagnostic.message} <span class="font-mono text-2xs opacity-70">[{diagnostic.code}]</span>
              </div>
            {/each}
          </div>
        {/if}

        {#if view.typeParams.length > 0}
          <!-- Found out by the compiler in nearly every case: one line says them. -->
          {@const open = view.typeParams.some((p) => p.explicit !== null || p.resolved === null)}
          <details {open} data-testid="type-params">
            <summary class="truncate px-3 pt-3 pb-1 text-muted-foreground"><span class="font-semibold">Types</span>&ensp;{view.typeParams.map((p) => `${p.name}: ${p.resolvedText}`).join(', ')}</summary>
          {#each view.typeParams as param (param.id)}
            <div class="px-3 py-1" data-testid="inspector-type-param-{param.id}">
              <div class="flex items-center gap-1.5">
                <span class="truncate" title={param.description}>{param.name}</span>
                {#if param.constraints.length > 0}<span class="text-2xs text-muted-foreground" title="The type must have these capabilities">{param.constraints.join(', ')}</span>{/if}
                <span class="ml-auto font-mono text-2xs" class:text-destructive={param.resolved === null} data-testid="type-param-resolved">{param.resolvedText}</span>
              </div>
              <div class="mt-1">
                <TypePicker value={param.explicit} types={model.types} allowNone="Inferred" label="Type for {param.name}" onchange={(type) => model.edit({ op: 'set_type_argument', node: view.nodeId, param: param.id, type })} />
              </div>
            </div>
          {/each}
          </details>
        {/if}

        {#if view.inputs.length >= MANY || unused > 0}
          <label class="ov-field mx-3 mt-2 flex items-center gap-1.5 text-muted-foreground focus-within:outline-2 focus-within:outline-ring">
            <Search class="size-3.5 shrink-0" />
            <input class="min-w-0 flex-1 bg-transparent text-foreground outline-none" placeholder="Find a property" aria-label="Find a property" bind:value={wanted} onkeydown={(e) => { if (e.key === 'Escape' && wanted !== '') { e.stopPropagation(); wanted = ''; } }} data-testid="find-property" />
          </label>
        {/if}
        {#if unused > 0 && words.length === 0}
          <button class="mx-3 mt-1 text-left text-2xs text-muted-foreground hover:text-foreground" title="Settings that matter only for other values of this node's inputs" onclick={() => (everythingOf = view.nodeId)} data-testid="show-unused-inputs">{unused} setting{unused === 1 ? '' : 's'} not used with these values. Show</button>
        {/if}
        {#each groups as group (group.title)}
          <div class="ov-section">{group.title}</div>
          {@render rows(group.rows)}
          {#if group.rows.length === 0}<p class="px-3 text-muted-foreground">No matching property.</p>{/if}
        {/each}
        {#if advanced.length > 0}
          <details data-testid="advanced-inputs" open={model.memory.get('advanced', false) || advanced.some((r) => r.hasError || (r.kind !== 'default' && r.kind !== 'unbound'))}>
            <!-- What a person opens or closes holds for the next node as well. -->
            <summary class="cursor-pointer px-3 pt-3 pb-1.5 font-semibold text-muted-foreground" onclick={(event) => model.memory.set('advanced', !(event.currentTarget.parentElement as HTMLDetailsElement).open)}>Advanced ({advanced.length})</summary>
            {#each [...new Set(advanced.map((r) => r.group))] as title (title)}
              {#if title}<div class="px-3 pt-1.5 pb-1 text-2xs font-semibold text-muted-foreground">{title}</div>{/if}
              {@render rows(advanced.filter((r) => r.group === title))}
            {/each}
          </details>
        {/if}

        {#if view.outputs.length > 0}<div class="ov-section">Outputs</div>{/if}
        {#each view.outputs as row (row.id)}
          <OutputRow {model} {view} {row} />
        {/each}

        <OrderSection {model} node={view.nodeId} />

        {#if view.status}
          <div class="ov-section">{model.debug.paused ? 'Paused run (so far)' : 'Last run'}{view.stale && !model.debug.paused ? ' (out of date)' : ''}</div>
          <div class="px-3 pb-2" data-testid="inspector-run">
            <span class:text-success={view.status === 'ok'} class:text-destructive={view.status === 'failed'}>{view.status}</span>
            {#if view.durationNs !== null}<span class="text-muted-foreground"> · <span class="ov-value">{formatDuration(view.durationNs)}</span></span>{/if}
            {#if view.runError}
              <div class="mt-1 text-destructive">{view.runError.message} <span class="font-mono text-2xs opacity-70">[{view.runError.code ?? view.runError.kind}]</span></div>
            {/if}
          </div>
        {/if}
        <!-- At the bottom edge, over what is there: a preview that fails while a value is in
             the hand moves nothing beside it. -->
        {#if model.trying.problem && model.trying.of === view.nodeId}<div class="sticky bottom-0 z-10 mx-2 mt-2 rounded-lg bg-panel px-2 py-1 text-2xs text-destructive shadow-sm" role="status" data-testid="try-problem">{model.trying.problem}</div>{/if}
      {/key}
    {:else if model.selection.length > 1}
      {#key model.selection.join('\n')}<ManyNodes {model} />{/key}
    {:else}
      <div class="p-3 text-muted-foreground">Select a node to see its inputs, outputs, documentation and results.</div>
    {/if}
  </div>
</section>

<style>
  .tool {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    height: 1.5rem;
    padding: 0 0.375rem;
    border-radius: var(--radius-md);
    font-size: var(--text-2xs);
    color: var(--muted-foreground);
  }
  .tool:hover:not(:disabled),
  .tool[aria-expanded='true'],
  .tool.on {
    background: var(--accent);
    color: var(--foreground);
  }
  .tool:disabled {
    opacity: 0.5;
  }
</style>
