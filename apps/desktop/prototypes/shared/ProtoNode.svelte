<script lang="ts">
  import { Handle, Position, type NodeProps } from '@xyflow/svelte';
  import NodeFace from './NodeFace.svelte';
  import { carry } from './carry.svelte';
  import { fits, graph, type GNode } from './graph.svelte';
  import { wiring } from './wiring.svelte';
  import { runs } from './runs.svelte';

  let { data, selected }: NodeProps = $props();
  const node = $derived(data.node as GNode);
  const rows = $derived.by(() => (void graph.edges, void graph.unfolded, graph.rows(node)));
  const values = $derived(Object.fromEntries(Object.entries(node.inputs).flatMap(([k, b]) => ('expression' in b ? [[k, 'ƒ']] : 'input' in b ? [[k, b.input]] : 'variable' in b ? [[k, b.variable]] : 'const' in b && typeof b.const !== 'object' ? [[k, String(b.const)]] : []))));

  function state(port: string, side: 'in' | 'out', type: GNode['def']['inputs'][number]['type']): string {
    const from = wiring.from;
    if (!from) return '';
    if (from.node === node.id || from.side === side) return 'misfit';
    return (side === 'in' ? fits(from.type, type) : fits(type, from.type)) ? 'fits' : 'misfit';
  }
  function unfold() {
    const next = new Set(graph.unfolded);
    if (!next.delete(node.id)) next.add(node.id);
    graph.unfolded = next;
  }
</script>

<div class:arriving={carry.arriving === node.id}>
  <NodeFace title={graph.title(node)} id={node.id} {rows} {values} result={runs.valuesOf(node)} told={runs.of(node.id)} selected={selected ?? false} {unfold}>
    {#snippet port(p, side)}
      <Handle type={side === 'in' ? 'target' : 'source'} position={side === 'in' ? Position.Left : Position.Right} id={p.id} class={state(p.id, side, p.type)} title="{p.display_name}{p.description ? ` — ${p.description}` : ''}" />
    {/snippet}
  </NodeFace>
</div>

<style>.arriving { visibility: hidden; }</style>
