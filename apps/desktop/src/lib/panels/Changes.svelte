<script lang="ts">
  // What the open workflow has that its file has not, said by what it means;
  // each change leads to what it is about and can be taken back by itself.
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import type { DocumentChange } from '$lib/bindings/DocumentChange';
  import { partName, sides } from '$lib/changes';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const other = $derived(model.comparedWith);
  let unfolded = $derived(model.memory.get<boolean>('changes', false));
  const open = $derived(other !== null || unfolded);
  const found = $derived(model.differences);
  let refused = $state<string | null>(null);

  // Asked again after every change of the document, only while it is looked at;
  // an answer that is late is for a document that is no longer shown.
  $effect(() => {
    if (!open || !model.doc) return;
    void model.doc;
    let late = false;
    model.changes(other).then(
      (answer) => {
        if (late) return;
        [model.differences, refused] = [answer, null];
      },
      (error: unknown) => {
        if (!late) [model.differences, refused] = [null, (error as { message?: string }).message ?? String(error)];
      },
    );
    return () => {
      late = true;
    };
  });

  $effect(() => {
    // Of this document, also when another is shown by then.
    const mine = model;
    if (!open) mine.differences = null;
    return () => (mine.differences = null);
  });

  const verb = { added: 'added', removed: 'removed', changed: '' };
  const reached = $derived((found?.impact.nodes ?? []).filter((id) => model.graph.nodes.some((n) => n.id === id)));
  const about = (change: DocumentChange) => (change.part === 'description' ? (change.function ?? 'This workflow') : change.port ? `${change.id}.${change.port}` : change.id);

  function lead(change: DocumentChange) {
    const graph = change.function ?? null;
    const nodes = graph === null ? model.doc?.workflow.nodes : model.doc?.workflow.subgraphs?.[graph]?.nodes;
    if (nodes?.[change.id] && !['variable', 'input', 'output'].includes(change.part)) model.revealNode(graph, change.id);
    else if (graph !== model.scope) {
      model.leaveTo(0);
      if (graph !== null) model.enterSubgraph(graph);
    }
  }
</script>

<details class="mt-2" {open} ontoggle={(e) => {
    if (other !== null) return;
    unfolded = e.currentTarget.open;
    model.memory.set('changes', unfolded);
  }} data-testid="changes">
  <summary class="flex items-center gap-1.5 px-3 pt-2 pb-1 text-xs font-semibold">
    <span class="min-w-0 truncate">{other === null ? 'Changed since it was saved' : `Not as in ${model.comparedAs ?? fileName(other)}`}</span>
    {#if open && found}<span class="font-normal text-muted-foreground" data-testid="changes-count">{found.changes.length}</span>{/if}
    {#if other !== null}
      <button class="ml-auto p-0.5 text-muted-foreground hover:text-foreground" title="Compare with the saved file again" aria-label="Stop comparing" onclick={(e) => (e.preventDefault(), (model.comparedWith = null))}><X class="size-3" /></button>
    {/if}
  </summary>
  {#if refused !== null}
    <p class="ov-text px-3 py-1 text-[11px] text-destructive" role="alert">{refused}</p>
  {:else if found}
    {#each found.changes as change (`${change.function ?? ''}/${change.part}/${change.id}/${change.port ?? ''}`)}
      <div class="ov-row group flex items-start gap-1 px-3 py-1 hover:bg-accent" data-testid="change">
        <button class="min-w-0 flex-1 text-left" title="Show it" onclick={() => lead(change)}>
          <span class="block truncate font-mono text-xs">{#if change.function && change.part !== 'description'}<span class="text-muted-foreground">{change.function} / </span>{/if}{about(change)}</span>
          <span class="block text-[11px] text-muted-foreground">{partName(change.part)} {verb[change.kind]}</span>
          {#each sides(change) as side (side.name)}
            <span class="ov-text block text-[11px] break-words">{#if side.name}<span class="text-muted-foreground">{side.name}</span>{" "}{/if}<span class="text-muted-foreground line-through">{side.before}</span> <span aria-label="now">{side.after}</span></span>
          {/each}
        </button>
        {#if change.restore}
          <button class="back p-1 text-muted-foreground hover:text-foreground" title="Make only this as it was" aria-label="Make {about(change)} as it was" data-testid="change-back" onclick={() => model.edit(change.restore!, { unscoped: true })}><Undo2 class="size-3.5" /></button>
        {/if}
      </div>
    {:else}
      <p class="px-3 py-1 text-[11px] text-muted-foreground">{found.layout_differs ? 'Only where things are on the canvas.' : 'Nothing.'}</p>
    {/each}
    {#if other !== null && found.changes.length > 1 && found.changes.every((c) => c.restore)}
      <button class="mx-3 my-1 text-[11px] underline decoration-dotted underline-offset-2 hover:text-foreground" title="One change of this workflow: it can be undone, and is saved only when you save" onclick={() => model.edit(found.changes.flatMap((c) => c.restore ?? []), { unscoped: true })} data-testid="changes-all-back">Make everything as it was there</button>
    {/if}
    {#if found.changes.length > 0 && other === null && model.doc?.path != null}
      <button class="mx-3 my-1 text-[11px] underline decoration-dotted underline-offset-2 hover:text-foreground" title="Keeps them in a file of their own, to run beside the saved workflow and take over later; the saved workflow is shown again" onclick={() => model.experiment.setAside()} data-testid="set-aside">Set aside as an experiment</button>
    {/if}
    {#if found.changes.length > 0}
      <p class="ov-text px-3 py-1 text-[11px] text-muted-foreground" data-testid="changes-reach">
        {#if found.same_meaning}
          Nothing that a run depends on.
        {:else}
          May change {#if reached.length > 0}<button class="underline decoration-dotted underline-offset-2 hover:text-foreground" title="Select them in the graph" onclick={() => model.select(reached)}>{reached.length} {reached.length === 1 ? 'node' : 'nodes'}</button> here{/if}{#if found.impact.outputs.length > 0}{reached.length > 0 ? ' and ' : ''}{found.impact.outputs.join(', ')}{:else if reached.length === 0}no published result{/if}. Only a run shows it.
        {/if}
      </p>
    {/if}
  {/if}
</details>

<style>
  .back {
    opacity: 0;
  }
  .ov-row:hover .back,
  .back:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .back {
      opacity: 1;
    }
  }
</style>
