<script lang="ts">
  // Finding a node of the graph, and writing a note on it. Beside what graph it
  // is, above the canvas: over it they would lie on nodes.
  import Search from '@lucide/svelte/icons/search';
  import StickyNote from '@lucide/svelte/icons/sticky-note';
  import { useSvelteFlow } from '@xyflow/svelte';
  import { glide } from '$lib/shell/motion';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, pane }: { model: AppModel; pane: number } = $props();
  const flow = useSvelteFlow();

  // Finding a node by id or title: it is selected and shown.
  let query = $state('');
  const found = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return [];
    return model.graph.nodes.filter((n) => `${n.id} ${n.data.title}`.toLowerCase().includes(needle)).map((n) => n.id);
  });
  let foundIndex = $state(0);
  function findNext() {
    if (found.length === 0) return;
    const id = found[foundIndex % found.length]!;
    foundIndex += 1;
    model.focusNode(id);
    // Shown larger than one that is only led to.
    model.sought = null;
    void flow.fitView({ nodes: [{ id }], duration: glide(200), maxZoom: 1.2, padding: '17%' });
  }

  /** A note in the middle of the visible part of the canvas. */
  function addComment() {
    const bounds = document.querySelector(`[data-pane="${pane}"]`)?.getBoundingClientRect();
    const centre = bounds ? { x: bounds.left + bounds.width / 2 - 110, y: bounds.top + bounds.height / 2 - 40 } : { x: 0, y: 0 };
    void model.addComment(flow.screenToFlowPosition(centre));
  }
</script>

<form
  class="ov-sheet pointer-events-auto flex h-[34px] items-center gap-0.5 !rounded-xl p-[3px] text-xs"
  onsubmit={(event) => {
    event.preventDefault();
    findNext();
  }}
>
  <label class="flex h-7 items-center gap-1.5 rounded-md px-2 focus-within:bg-field hover:bg-accent">
    <Search class="size-3.5 shrink-0 text-muted-foreground" />
    <input
      class="h-full w-16 bg-transparent outline-none focus:w-28 [&:not(:placeholder-shown)]:w-28"
      placeholder="Find"
      title="Find a node by its name (Enter: the next one)"
      aria-label="Find node"
      data-testid="find-node"
      spellcheck="false"
      bind:value={query}
      oninput={() => (foundIndex = 0)}
      onkeydown={(event) => {
        if (event.key !== 'Escape' || !query) return;
        event.stopPropagation();
        query = '';
      }}
    />
    {#if query.trim()}<span class="text-muted-foreground" data-testid="find-count">{found.length}</span>{/if}
  </label>
  <button type="button" class="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground" title="Write a note on the graph (layout only)" aria-label="Write a note" data-testid="add-comment" onclick={addComment}><StickyNote class="size-3.5" /></button>
</form>
