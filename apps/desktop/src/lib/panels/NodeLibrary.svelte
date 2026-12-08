<script lang="ts">
  // The node library. Lists whatever the backend registry contains; a node
  // contributed by an extension appears here without any frontend change.
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import { Input } from '$lib/components/ui/input';
  import { NODE_MIME } from '$lib/graph/dnd';
  import { groupLibrary } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  let search = $state('');
  const groups = $derived(groupLibrary(model.catalog?.nodes ?? [], search));
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="node-library">
  <div class="ov-section">Node library</div>
  <div class="relative border-b p-1.5">
    <Search class="pointer-events-none absolute top-1/2 left-3 size-3 -translate-y-1/2 text-muted-foreground" />
    <Input class="h-6 pl-6 text-xs" placeholder="Search nodes" aria-label="Search nodes" bind:value={search} spellcheck={false} />
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto">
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
