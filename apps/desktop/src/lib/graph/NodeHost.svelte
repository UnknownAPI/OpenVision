<script lang="ts">
  // The single node type given to Svelte Flow. It picks a registered custom
  // renderer for the node's type if there is one, and the generic renderer
  // otherwise — which is the case for every node today.
  import type { NodeProps } from '@xyflow/svelte';
  import { nodeRenderers } from '$lib/extensibility/registry';
  import type { NodeView } from '$lib/graph/projection';
  import GenericNode from './GenericNode.svelte';

  let { data, selected }: NodeProps = $props();
  const view = $derived(data as NodeView);
  const Renderer = $derived(nodeRenderers.get(view.typeId) ?? GenericNode);
</script>

<Renderer data={view} selected={selected ?? false} />
