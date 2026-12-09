<script lang="ts">
  // The node library. Lists whatever the backend registry contains; a node
  // contributed by an extension appears here without any frontend change.
  import Group from '@lucide/svelte/icons/group';
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import { Input } from '$lib/components/ui/input';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import Copy from '@lucide/svelte/icons/copy';
  import { NODE_MIME, SUBGRAPH_MIME } from '$lib/graph/dnd';
  import { groupLibrary } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  let search = $state('');
  const groups = $derived(groupLibrary(model.catalog?.nodes ?? [], search));

  // The subgraphs of the open workflow are part of the library: a node that
  // runs one is added like a node of a registered type.
  const subgraphs = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    return Object.entries(model.doc?.workflow.subgraphs ?? {})
      .flatMap(([id, subgraph]) => (subgraph ? [{ id, name: subgraph.name || id, description: subgraph.description ?? '', category: subgraph.category ?? '' }] : []))
      .filter((entry) => !needle || `${entry.id} ${entry.name} ${entry.description} ${entry.category}`.toLowerCase().includes(needle))
      // By category (uncategorised last), then by name.
      .sort((a, b) => (a.category === '') !== (b.category === '') ? (a.category === '' ? 1 : -1) : a.category.localeCompare(b.category) || a.name.localeCompare(b.name));
  });

  // The structured operations the backend can add together with empty
  // subgraphs. Which ones exist is the backend's business.
  const operations = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    return (model.catalog?.operations ?? [])
      .filter((operation) => operation.scaffold)
      .filter((o) => !needle || `${o.id} ${o.display_name} ${o.description}`.toLowerCase().includes(needle));
  });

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
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="node-library">
  <div class="ov-section">Node library</div>
  <div class="relative border-b p-1.5">
    <Search class="pointer-events-none absolute top-1/2 left-3 size-3 -translate-y-1/2 text-muted-foreground" />
    <Input class="h-6 pl-6 text-xs" placeholder="Search nodes" aria-label="Search nodes" bind:value={search} spellcheck={false} />
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="px-2 pt-2 pb-0.5 text-[10px] font-semibold text-muted-foreground">Subgraphs of this workflow</div>
    {#each subgraphs as subgraph, index (subgraph.id)}
      {#if subgraph.category !== (subgraphs[index - 1]?.category ?? '') || (index === 0 && subgraph.category)}
        <div class="px-2 pt-1 text-[10px] text-muted-foreground italic" data-testid="function-category-{subgraph.category || 'none'}">
          {subgraph.category || 'Other'}
        </div>
      {/if}
      <div
        class="group flex cursor-grab items-start gap-1 px-2 py-1 hover:bg-accent"
        class:bg-accent={model.scope === subgraph.id}
        role="listitem"
        draggable="true"
        title="Subgraph {subgraph.id}"
        data-testid="library-subgraph-{subgraph.id}"
        ondragstart={(event) => {
          event.dataTransfer?.setData(SUBGRAPH_MIME, subgraph.id);
          if (event.dataTransfer) event.dataTransfer.effectAllowed = 'copy';
        }}
        ondblclick={() => model.enterSubgraph(subgraph.id)}
      >
        <div class="min-w-0 flex-1">
          <div class="truncate text-xs">{subgraph.name}</div>
          <div class="line-clamp-2 text-[10px] text-muted-foreground">{subgraph.description || subgraph.id}</div>
          <button
            class="text-[10px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
            title="Show where this subgraph is used and what it depends on"
            aria-expanded={expanded === subgraph.id}
            data-testid="function-uses-{subgraph.id}"
            onclick={() => (expanded = expanded === subgraph.id ? null : subgraph.id)}
          >
            {(functions[subgraph.id]?.used_by.length ?? 0) === 1 ? '1 use' : `${functions[subgraph.id]?.used_by.length ?? 0} uses`}
            {#if functions[subgraph.id]?.recursive}· recursive{/if}
          </button>
          {#if expanded === subgraph.id && functions[subgraph.id]}
            {@const info = functions[subgraph.id]!}
            <ul class="mt-0.5 space-y-0.5" data-testid="function-details-{subgraph.id}">
              {#each info.used_by as use (`${use.scope ?? ''}/${use.node}/${use.role}`)}
                <li>
                  <button
                    class="truncate font-mono text-[10px] hover:text-foreground hover:underline"
                    title="Show this node in its graph"
                    data-testid="function-use-{subgraph.id}-{use.node}"
                    onclick={() => model.openUse(use)}
                  >
                    {use.scope ?? 'workflow'} › {use.node}{use.role === 'body' ? '' : ` (${use.role})`}
                  </button>
                </li>
              {:else}
                <li class="text-[10px] text-muted-foreground">Not used</li>
              {/each}
              {#if info.depends_on.length > 0}
                <li class="text-[10px] text-muted-foreground" data-testid="function-depends-{subgraph.id}">
                  Runs: {info.depends_on.join(', ')}
                </li>
              {/if}
              {#if info.node_types.length > 0}
                <li class="text-[10px] text-muted-foreground" data-testid="function-node-types-{subgraph.id}">
                  Nodes: {info.node_types.join(', ')}
                </li>
              {/if}
            </ul>
          {/if}
        </div>
        <button
          class="mt-0.5 p-0.5 text-muted-foreground hover:text-foreground"
          title="Show the graph of this subgraph"
          aria-label="Open subgraph {subgraph.id}"
          onclick={() => model.enterSubgraph(subgraph.id)}
        >
          <FolderOpen class="size-3.5" />
        </button>
        <button
          class="mt-0.5 p-0.5 text-muted-foreground hover:text-foreground"
          title="Add a node that runs this subgraph to the graph shown"
          aria-label="Add a call of {subgraph.id}"
          onclick={() => model.addCall(subgraph.id)}
        >
          <Plus class="size-3.5" />
        </button>
        <button
          class="mt-0.5 p-0.5 text-muted-foreground hover:text-foreground"
          title="Copy this subgraph under a new id (nothing runs the copy yet)"
          aria-label="Duplicate subgraph {subgraph.id}"
          onclick={() => model.duplicateSubgraph(subgraph.id)}
        >
          <Copy class="size-3" />
        </button>
        <button
          class="mt-0.5 p-0.5 text-muted-foreground hover:text-destructive"
          title="Remove this subgraph (only possible when no node runs it)"
          aria-label="Remove subgraph {subgraph.id}"
          onclick={() => model.edit({ op: 'remove_subgraph', id: subgraph.id })}
        >
          <Trash2 class="size-3" />
        </button>
      </div>
    {/each}
    <form
      class="flex items-center gap-1 border-b p-1.5"
      onsubmit={(event) => {
        event.preventDefault();
        void create();
      }}
    >
      <Input class="h-6 min-w-0 flex-1 px-1.5 font-mono text-xs" placeholder="new_subgraph_id" aria-label="New subgraph id" bind:value={newSubgraph} spellcheck={false} />
      <button
        type="submit"
        class="border p-1 text-muted-foreground hover:text-foreground disabled:opacity-50"
        title="Create an empty subgraph and open it"
        aria-label="Create subgraph"
        disabled={!newSubgraph.trim()}
      >
        <Plus class="size-3.5" />
      </button>
      <button
        type="button"
        class="border p-1 text-muted-foreground hover:text-foreground disabled:opacity-50"
        title={model.selection.length === 0
          ? 'Select nodes on the canvas to move them into a new subgraph with this id'
          : `Move the ${model.selection.length} selected node(s) into a new subgraph with this id and call it in their place`}
        aria-label="Extract selection into subgraph"
        disabled={!newSubgraph.trim() || model.selection.length === 0}
        onclick={extract}
      >
        <Group class="size-3.5" />
      </button>
    </form>
    {#if operations.length > 0}
      <div class="px-2 pt-2 pb-0.5 text-[10px] font-semibold text-muted-foreground">Control flow</div>
    {/if}
    {#each operations as operation (operation.id)}
      <div
        class="group flex items-start gap-1 px-2 py-1 hover:bg-accent"
        role="listitem"
        title="Adds the node and one empty subgraph for each of its branches"
        data-testid="library-operation-{operation.id}"
        ondblclick={() => model.addOperation(operation.id)}
      >
        <div class="min-w-0 flex-1">
          <div class="truncate text-xs">{operation.display_name}</div>
          <div class="line-clamp-2 text-[10px] text-muted-foreground">{operation.description}</div>
        </div>
        <button
          class="mt-0.5 p-0.5 text-muted-foreground opacity-0 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
          title="Add to the graph shown"
          aria-label="Add {operation.display_name}"
          onclick={() => model.addOperation(operation.id)}
        >
          <Plus class="size-3.5" />
        </button>
      </div>
    {/each}
    {#each groups as group (group.category)}
      <div class="px-2 pt-2 pb-0.5 text-[10px] font-semibold text-muted-foreground">{group.category}</div>
      {#each group.nodes as node (node.definition.id)}
        <div
          class="group flex cursor-grab items-start gap-1 px-2 py-1 hover:bg-accent"
          role="listitem"
          draggable="true"
          title="{node.definition.id} (from {node.extension})"
          data-testid="library-{node.definition.id}"
          ondragstart={(event) => {
            event.dataTransfer?.setData(NODE_MIME, node.definition.id);
            if (event.dataTransfer) event.dataTransfer.effectAllowed = 'copy';
          }}
          ondblclick={() => model.addNode(node.definition.id)}
        >
          <div class="min-w-0 flex-1">
            <div class="truncate text-xs">{node.definition.display_name}</div>
            <div class="line-clamp-2 text-[10px] text-muted-foreground">{node.definition.description}</div>
          </div>
          <button
            class="mt-0.5 p-0.5 text-muted-foreground opacity-0 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
            title="Add to the workflow"
            aria-label="Add {node.definition.display_name}"
            onclick={() => model.addNode(node.definition.id)}
          >
            <Plus class="size-3.5" />
          </button>
        </div>
      {/each}
    {:else}
      <div class="p-3 text-xs text-muted-foreground">
        {model.catalog ? 'No node matches the search.' : 'No node catalog loaded.'}
      </div>
    {/each}
  </div>
</section>
