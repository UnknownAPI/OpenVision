<script lang="ts">
  // Finding a node of the graph, and writing a note on it. In the bar below the
  // graph, through the canvas that shows the document.
  import Search from '@lucide/svelte/icons/search';
  import StickyNote from '@lucide/svelte/icons/sticky-note';
  import { carry } from './carry.svelte';
  import { glide } from '$lib/shell/motion';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  const surface = () => carry.surfaceOf(model);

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
    void surface()?.flow.fitView({ nodes: [{ id }], duration: glide(200), maxZoom: 1.2, padding: '17%' });
  }

  /** A note in the middle of the visible part of the canvas. */
  function addComment() {
    const here = surface();
    if (!here) return;
    const bounds = here.element.getBoundingClientRect();
    const centre = { x: bounds.left + bounds.width / 2 - 110, y: bounds.top + bounds.height / 2 - 40 };
    void model.addComment(here.flow.screenToFlowPosition(centre));
  }
</script>

<form
  class="flex h-8 items-center gap-0.5 text-xs"
  onsubmit={(event) => {
    event.preventDefault();
    findNext();
  }}
>
  <label class="flex h-[30px] items-center gap-1.5 rounded-[10px] px-2.5 focus-within:bg-field hover:bg-accent">
    <Search class="size-3.5 shrink-0 text-muted-foreground" />
    <input
      class="h-full w-14 bg-transparent @max-[34rem]:w-4 @max-[34rem]:placeholder:text-transparent @max-[34rem]:focus:w-24 @max-[60rem]:group-data-[several=true]/bar:w-4 @max-[60rem]:group-data-[several=true]/bar:placeholder:text-transparent @max-[60rem]:group-data-[several=true]/bar:focus:w-24 outline-none transition-[width] focus:w-32 [&:not(:placeholder-shown)]:w-32"
      placeholder="Find"
      title="Find a node by name (Ctrl F; Enter for the next match)"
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
  <button type="button" class="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground" title="Add a comment (layout only)" aria-label="Add comment" data-testid="add-comment" onclick={addComment}><StickyNote class="size-3.5" /></button>
</form>
