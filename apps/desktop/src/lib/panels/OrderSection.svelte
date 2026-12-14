<script lang="ts">
  // Edits the explicit execution order of a node (`after`): the nodes of
  // the same graph that must have run before it, in addition to those it
  // reads from. The backend validates the result: a cycle or an unordered
  // access to state is reported as a diagnostic of the node.
  import { Select } from '$lib/components/ui/select';
  import X from '@lucide/svelte/icons/x';
  import type { NodeId } from '$lib/bindings/NodeId';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, node }: { model: AppModel; node: NodeId } = $props();

  const after = $derived([...(model.current?.nodes[node]?.after ?? [])].sort());
  const others = $derived(
    Object.keys(model.current?.nodes ?? {})
      .filter((id) => id !== node && !after.includes(id))
      .sort(),
  );

  function setOrder(next: NodeId[]) {
    void model.edit({ op: 'set_order', node, after: [...new Set(next)].sort() });
  }
</script>

<div class="px-3 py-1.5" data-testid="inspector-order">
  <div class="flex items-center gap-1.5">
    <span class="text-[11px] font-semibold text-muted-foreground" title="Nodes that must have run before this one, besides those it reads from">
      Runs after
    </span>
    <Select
      class="ml-auto w-32"
      aria-label="Add a node this one runs after"
      data-testid="order-add"
      value=""
      disabled={others.length === 0}
      onchange={(event) => {
        const chosen = event.currentTarget.value;
        event.currentTarget.value = '';
        if (chosen) setOrder([...after, chosen]);
      }}
    >
      <option value="">Add node</option>
      {#each others as id (id)}<option value={id}>{id}</option>{/each}
    </Select>
  </div>
  {#each after as id (id)}
    <div class="flex items-center gap-1.5 py-0.5" data-testid="order-{id}">
      <button class="truncate font-mono text-xs text-primary hover:underline" title="Select this node" onclick={() => model.focusNode(id)}>{id}</button>
      <button
        class="ml-auto p-0.5 text-muted-foreground hover:text-destructive"
        title="Remove this order constraint"
        aria-label="Remove {id} from the order"
        data-testid="order-remove-{id}"
        onclick={() => setOrder(after.filter((other) => other !== id))}
      >
        <X class="size-3" />
      </button>
    </div>
  {:else}
    <div class="text-[11px] text-muted-foreground">No additional order. Connections already determine it.</div>
  {/each}
</div>
