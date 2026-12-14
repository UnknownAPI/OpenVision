<script lang="ts">
  // The node library. Lists whatever the backend registry contains; a node
  // contributed by an extension appears here without any frontend change. One
  // line for each: the rest is told on asking, and what is seldom wanted folded.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Copy from '@lucide/svelte/icons/copy';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Group from '@lucide/svelte/icons/group';
  import ListFilter from '@lucide/svelte/icons/list-filter';
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { CatalogNode } from '$lib/bindings/CatalogNode';
  import { carry } from '$lib/graph/carry.svelte';
  import type { Item } from '$lib/graph/item';
  import { best } from '$lib/shell/find';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatType } from '$lib/types';
  import NodeTile from './NodeTile.svelte';

  let { model }: { model: AppModel } = $props();

  interface Entry {
    item: Item;
    name: string;
    also: string;
    description: string;
    /** `Image/Geometry` */
    category: string;
    extension: string;
    node?: CatalogNode;
  }
  interface Section {
    id: string;
    name: string;
    entries: Entry[];
    /** As it is before a hand folds or opens it. */
    open: boolean;
  }

  const library = $derived(model.bench.library);
  let search = $state('');
  const words = $derived(search.trim());

  const nodes = $derived<Entry[]>(
    (model.catalog?.nodes ?? []).map((node) => {
      const d = node.definition;
      return { item: { kind: 'node', id: d.id, name: d.display_name, definition: d }, name: d.display_name, also: `${d.id} ${d.category} ${d.description}`, description: d.description, category: d.category || 'Uncategorised', extension: node.extension, node };
    }),
  );
  const byId = $derived(new Map(nodes.map((entry) => [entry.item.id, entry])));

  // The subgraphs of the open workflow are part of the library: a node that
  // runs one is added like a node of a registered type.
  const subgraphs = $derived<Entry[]>(
    Object.entries(model.doc?.workflow.subgraphs ?? {})
      .flatMap(([id, subgraph]): Entry[] => {
        if (!subgraph) return [];
        const name = subgraph.name || id;
        const [description, category] = [subgraph.description ?? '', subgraph.category ?? ''];
        return [{ item: { kind: 'subgraph', id, name, definition: null }, name, also: `${id} ${description} ${category}`, description, category, extension: '' }];
      })
      // By category (uncategorised last), then by name.
      .sort((a, b) => (a.category === '') !== (b.category === '') ? (a.category === '' ? 1 : -1) : a.category.localeCompare(b.category) || a.name.localeCompare(b.name)),
  );

  // The structured operations the backend can add together with empty
  // subgraphs. Which ones exist is the backend's business.
  const operations = $derived<Entry[]>(
    (model.catalog?.operations ?? [])
      .filter((operation) => operation.scaffold)
      .map((o) => ({ item: { kind: 'operation', id: o.id, name: o.display_name, definition: null }, name: o.display_name, also: `${o.id} ${o.description}`, description: `${o.description} Adds one empty subgraph for each of its branches.`, category: '', extension: '' })),
  );

  // Only what can take something from the node that is chosen, as the backend says.
  let filtered = $state(false);
  const from = $derived(model.selectedNode);
  const title = $derived(from === null ? '' : (model.graph.nodes.find((n) => n.id === from)?.data.title ?? from));
  let after = $state.raw<ReadonlySet<string> | null>(null);
  $effect(() => {
    void model.doc?.revision;
    const node = filtered ? from : null;
    after = null;
    if (node === null) return;
    let gone = false;
    void model.backend.followers(model.scope, node).then(
      (types) => {
        if (!gone) after = new Set(types);
      },
      () => undefined,
    );
    return () => void (gone = true);
  });
  const fitting = $derived(after === null ? nodes : nodes.filter((entry) => after!.has(entry.item.id)));

  /** By the first part of their category; what only takes values apart or builds them stands last. */
  const sections = $derived.by<Section[]>(() => {
    const groups = new Map<string, Entry[]>();
    const plain: Entry[] = [];
    for (const entry of fitting) {
      if (entry.node?.structure) {
        plain.push(entry);
        continue;
      }
      const top = entry.category.split('/')[0]!;
      const group = groups.get(top);
      if (group) group.push(entry);
      else groups.set(top, [entry]);
    }
    const inside = (a: Entry, b: Entry) => a.category.localeCompare(b.category) || a.name.localeCompare(b.name);
    const all = [...groups.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([name, entries]): Section => ({ id: name, name, entries: entries.sort(inside), open: false }));
    if (plain.length > 0) all.push({ id: 'structures', name: 'Build and take apart', entries: plain.sort(inside), open: false });
    return all;
  });
  const liked = $derived.by<Section[]>(() => {
    const there = (ids: readonly string[]) => ids.flatMap((id) => byId.get(id) ?? []).filter((entry) => after === null || after.has(entry.item.id));
    return [
      { id: 'favourites', name: 'Favourites', entries: there(library.favourites), open: true },
      { id: 'recent', name: 'Added last', entries: there(library.recent.filter((id) => !library.favourites.includes(id))), open: true },
    ].filter((section) => section.entries.length > 0);
  });
  const isOpen = (section: Section) => library.open[section.id] ?? (section.open || (after !== null && after.size < 40));

  const found = $derived(words ? best(words, after === null ? [...subgraphs, ...operations, ...fitting] : fitting, 80) : []);

  // With the arrow keys from the search: the same list, without a pointer.
  let at = $state(0);
  let rows: HTMLElement;
  function key(event: KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      if (found.length === 0) return;
      at = Math.max(0, Math.min(found.length - 1, at + (event.key === 'ArrowDown' ? 1 : -1)));
      rows.querySelectorAll('[data-tile]')[at]?.scrollIntoView({ block: 'nearest' });
    } else if (event.key === 'Enter' && found[at]) void carry.add(found[at]!.item, model);
    else if (event.key === 'Escape' && search) search = '';
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  let newSubgraph = $state('');
  // The subgraph whose uses and dependencies are shown, from the backend's
  // function index.
  let expanded = $state<string | null>(null);
  const functions = $derived(model.doc?.functions ?? {});

  async function extract() {
    const id = newSubgraph.trim();
    if (!id) return;
    if (await model.extractSelection(id)) newSubgraph = '';
  }
  async function create() {
    const id = newSubgraph.trim();
    if (!id) return;
    if (await model.createSubgraph(id)) newSubgraph = '';
  }

  // What one of them is, once the pointer rests on it.
  let told = $state.raw<{ entry: Entry; x: number; y: number } | null>(null);
  let waits: ReturnType<typeof setTimeout> | undefined;
  function tell(entry: Entry, row: HTMLElement | null) {
    clearTimeout(waits);
    if (row === null) {
      waits = setTimeout(() => (told = null), 60);
      return;
    }
    waits = setTimeout(
      () => {
        if (!row.isConnected) return;
        const box = row.getBoundingClientRect();
        told = { entry, x: box.right + 14, y: Math.max(8, Math.min(box.top, innerHeight - 280)) };
      },
      told ? 40 : 450,
    );
  }
  $effect(() => () => clearTimeout(waits));
  const needs = (entry: Entry) => entry.item.definition?.inputs.filter((i) => i.default === null).map((i) => `${i.display_name} (${formatType(i.type, model.types)})`) ?? [];
  const gives = (entry: Entry) => entry.item.definition?.outputs.map((o) => o.display_name) ?? [];
</script>

{#snippet tile(entry: Entry, prefix: string, chosen = false)}
  {@const id = entry.item.id}
  {#if entry.item.kind === 'subgraph'}
    {@const uses = functions[id]?.used_by.length ?? 0}
    <NodeTile {model} item={entry.item} testid="{prefix}subgraph-{id}" {chosen} addLabel="Add a call of {id}" onopen={() => model.enterSubgraph(id)} ontell={(row) => tell(entry, row)}>
      <button
        class="shrink-0 rounded-md px-1.5 py-0.5 text-[11px] text-muted-foreground hover:text-foreground"
        title="Where it is used, what it runs, copying and removing it"
        aria-expanded={expanded === id}
        data-testid="function-uses-{id}"
        onclick={() => (expanded = expanded === id ? null : id)}
      >
        {uses === 1 ? '1 use' : `${uses} uses`}{functions[id]?.recursive ? ' · recursive' : ''}
      </button>
      <button class="more" title="Show the graph of this subgraph" aria-label="Open subgraph {id}" onclick={() => model.enterSubgraph(id)}><FolderOpen class="size-3.5" /></button>
    </NodeTile>
    {#if expanded === id && functions[id]}
      {@const info = functions[id]!}
      <div class="mx-3 mb-1.5 rounded-lg bg-field px-2.5 py-2 text-[11px]">
        {#if entry.description}<p class="ov-text mb-1 text-muted-foreground">{entry.description}</p>{/if}
        <ul class="space-y-0.5" data-testid="function-details-{id}">
          {#each info.used_by as use (`${use.scope ?? ''}/${use.node}/${use.role}`)}
            <li>
              <button class="max-w-full truncate font-mono hover:underline" title="Show this node in its graph" data-testid="function-use-{id}-{use.node}" onclick={() => model.openUse(use)}>
                {use.scope ?? 'workflow'} › {use.node}{use.role === 'body' ? '' : ` (${use.role})`}
              </button>
            </li>
          {:else}
            <li class="text-muted-foreground">Not used</li>
          {/each}
          {#if info.depends_on.length > 0}<li class="text-muted-foreground" data-testid="function-depends-{id}">Runs: {info.depends_on.join(', ')}</li>{/if}
          {#if info.node_types.length > 0}<li class="ov-text text-muted-foreground" data-testid="function-node-types-{id}">Nodes: {info.node_types.join(', ')}</li>{/if}
        </ul>
        <div class="mt-1.5 flex gap-1">
          <button class="flex items-center gap-1 rounded-md px-1.5 py-1 hover:bg-accent" title="Copy this subgraph under a new id (nothing runs the copy yet)" aria-label="Duplicate subgraph {id}" onclick={() => model.duplicateSubgraph(id)}><Copy class="size-3" /> Copy</button>
          <button class="flex items-center gap-1 rounded-md px-1.5 py-1 hover:bg-accent hover:text-destructive" title="Remove this subgraph (only possible when no node runs it)" aria-label="Remove subgraph {id}" onclick={() => model.edit({ op: 'remove_subgraph', id })}><Trash2 class="size-3" /> Remove</button>
        </div>
      </div>
    {/if}
  {:else if entry.item.kind === 'operation'}
    <NodeTile {model} item={entry.item} testid="{prefix}operation-{id}" {chosen} ontell={(row) => tell(entry, row)} />
  {:else}
    <NodeTile {model} item={entry.item} testid="{prefix}{id}" {chosen} favourite={library.favourites.includes(id)} onfavour={() => library.favour(id)} ontell={(row) => tell(entry, row)} />
  {/if}
{/snippet}

{#snippet heading(id: string, name: string, count: number, open: boolean)}
  <button class="mt-0.5 flex h-7 w-full items-center gap-1 px-3 text-left text-xs font-semibold" aria-expanded={open} data-testid="nodes-{id}" onclick={() => library.fold(id, !open)}>
    <ChevronRight class="size-3 shrink-0 text-muted-foreground transition-[rotate] duration-100 {open ? 'rotate-90' : ''}" />
    <span class="min-w-0 flex-1 truncate">{name}</span>
    <span class="font-normal text-muted-foreground">{count}</span>
  </button>
{/snippet}

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="node-library">
  <div class="px-3 pt-1.5 pb-1">
    <div class="flex h-8 items-center gap-2 rounded-[10px] bg-field px-2.5 text-muted-foreground focus-within:outline-2 focus-within:outline-ring">
      <Search class="size-3.5 shrink-0" />
      <input class="min-w-0 flex-1 bg-transparent text-xs text-foreground outline-none" placeholder="Find a node" aria-label="Search nodes" aria-describedby="nodes-how" bind:value={search} oninput={() => (at = 0)} onkeydown={key} spellcheck="false" />
      {#if from !== null || filtered}
        <button class="flex shrink-0 rounded-md p-1 hover:text-foreground {filtered ? 'text-primary' : ''}" title={filtered ? 'Show every node' : `Only what can follow ${title}`} aria-label="Only what can follow the chosen node" aria-pressed={filtered} data-testid="nodes-following" onclick={() => (filtered = !filtered)}><ListFilter class="size-3.5" /></button>
      {/if}
    </div>
    <span id="nodes-how" class="sr-only">Up and down go through what is found, Enter adds it after the node that is chosen.</span>
    <span class="sr-only" aria-live="polite">{words && found[at] ? `${found[at]!.name}, ${at + 1} of ${found.length}` : ''}</span>
    {#if filtered}<p class="px-1 pt-1.5 text-[11px] text-muted-foreground">{#if from !== null}What can follow <span class="text-foreground">{title}</span>{:else}Choose a node to see what can follow it{/if}</p>{/if}
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto pb-3" bind:this={rows} use:scrolled={[model.bench.shell.memory, 'nodes']} onscroll={() => (told = null)}>
    {#if words}
      <div role="list" aria-label="Found">
        {#each found as entry, i (`${entry.item.kind} ${entry.item.id}`)}{@render tile(entry, 'library-', i === at)}{/each}
      </div>
      {#if found.length === 0}<p class="p-3 text-xs text-muted-foreground">{model.catalog ? 'No node matches the search.' : 'No node catalog loaded.'}</p>{/if}
    {:else}
      {#each liked as section (section.id)}
        {@const open = isOpen(section)}
        {@render heading(section.id, section.name, section.entries.length, open)}
        {#if open}<div role="list" aria-label={section.name}>{#each section.entries as entry (entry.item.id)}{@render tile(entry, `${section.id}-`)}{/each}</div>{/if}
      {/each}

      {#if after === null}
        {@const own = library.open['subgraphs'] ?? true}
        {@const flow = library.open['operations'] ?? true}
        {@render heading('subgraphs', 'Subgraphs of this workflow', subgraphs.length, own)}
        <div role="list" aria-label="Subgraphs" hidden={!own}>
          {#each subgraphs as entry, index (entry.item.id)}
            {#if entry.category !== (subgraphs[index - 1]?.category ?? '') || (index === 0 && entry.category)}
              <div class="px-6 pt-1.5 pb-0.5 text-[11px] text-muted-foreground" data-testid="function-category-{entry.category || 'none'}">{entry.category || 'Other'}</div>
            {/if}
            {@render tile(entry, 'library-')}
          {/each}
        </div>
        {#if own}
          <form
            class="mx-3 my-1 flex h-7 items-center gap-0.5 rounded-lg px-1.5 text-muted-foreground focus-within:bg-field hover:bg-field"
            onsubmit={(event) => {
              event.preventDefault();
              void create();
            }}
          >
            <input class="min-w-0 flex-1 bg-transparent text-xs text-foreground outline-none" placeholder="New subgraph…" title="Its id: letters, digits and _" aria-label="New subgraph id" bind:value={newSubgraph} spellcheck="false" />
            <button type="submit" class="p-1 hover:text-foreground disabled:opacity-40" title="Create an empty subgraph and open it" aria-label="Create subgraph" disabled={!newSubgraph.trim()}><Plus class="size-3.5" /></button>
            <button
              type="button"
              class="p-1 hover:text-foreground disabled:opacity-40"
              title={model.selection.length === 0 ? 'Select nodes on the canvas to move them into a new subgraph with this id' : `Move the ${model.selection.length} selected node(s) into a new subgraph with this id and call it in their place`}
              aria-label="Extract selection into subgraph"
              disabled={!newSubgraph.trim() || model.selection.length === 0}
              onclick={extract}><Group class="size-3.5" /></button
            >
          </form>
        {/if}
        {#if operations.length > 0}
          {@render heading('operations', 'Branches and loops', operations.length, flow)}
          <div role="list" aria-label="Branches and loops" hidden={!flow}>{#each operations as entry (entry.item.id)}{@render tile(entry, 'library-')}{/each}</div>
        {/if}
      {/if}

      {#each sections as section (section.id)}
        {@const open = isOpen(section)}
        {@render heading(section.id, section.name, section.entries.length, open)}
        <!-- A folded group stays in the page: opening it draws, it does not build. -->
        <div role="list" aria-label={section.name} hidden={!open}>
          {#each section.entries as entry, index (entry.item.id)}
            {#if section.id !== 'structures' && entry.category !== section.name && entry.category !== section.entries[index - 1]?.category}
              <div class="px-6 pt-1.5 pb-0.5 text-[11px] text-muted-foreground">{entry.category.slice(section.name.length + 1)}</div>
            {/if}
            {@render tile(entry, 'library-')}
          {/each}
        </div>
      {:else}
        <p class="p-3 text-xs text-muted-foreground">{model.catalog ? 'Nothing in the library can follow it.' : 'No node catalog loaded.'}</p>
      {/each}
    {/if}
  </div>
</section>

{#if told && carry.phase === 'idle'}
  {@const { entry } = told}
  <div class="ov-float pointer-events-none fixed z-50 w-72 px-3 py-2.5 text-xs" style="left:{told.x}px;top:{told.y}px" role="tooltip" data-testid="node-tip">
    <div class="font-semibold">{entry.name}</div>
    {#if entry.description}<p class="ov-text mt-1 text-muted-foreground">{entry.description}</p>{/if}
    <dl class="mt-2 grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 text-[11px]">
      {#if entry.item.definition}
        <dt class="text-muted-foreground">Needs</dt>
        <dd class="min-w-0">{needs(entry).join(', ') || 'nothing'}</dd>
        <dt class="text-muted-foreground">Gives</dt>
        <dd class="min-w-0">{gives(entry).join(', ') || 'nothing'}</dd>
      {/if}
      <dt class="text-muted-foreground">Id</dt>
      <dd class="min-w-0 truncate font-mono">{entry.item.id}</dd>
      {#if entry.extension}
        <dt class="text-muted-foreground">From</dt>
        <dd class="min-w-0 truncate">{entry.extension}</dd>
      {/if}
    </dl>
  </div>
{/if}
