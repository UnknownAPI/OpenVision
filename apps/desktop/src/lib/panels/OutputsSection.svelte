<script lang="ts">
  // What the workflow, or the subgraph that is open, gives: the name, what the
  // last run gave for it, and under the name what declares it.
  import ArrowUpRight from '@lucide/svelte/icons/arrow-up-right';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { WorkflowOutput } from '$lib/bindings/WorkflowOutput';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import { Select } from '$lib/components/ui/select';
  import { formatValue, typeColor } from '$lib/format';
  import Arranged, { type Arranging } from '$lib/interface/Arranged.svelte';
  import GroupField from '$lib/interface/GroupField.svelte';
  import NameField from '$lib/interface/NameField.svelte';
  import { partsOf, withSide } from '$lib/interface/arrange';
  import { freshInterfaceId } from '$lib/properties/names';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatType, isConcrete } from '$lib/types';

  /** `view`: the whole panel is this list; it says what it is for instead of its name. */
  let { model, view = false }: { model: AppModel; view?: boolean } = $props();

  /** From this many on there is a field to find one. */
  const MANY = 8;

  const types = $derived(model.types);
  const outputs = $derived(Object.entries(model.current?.outputs ?? {}) as [InterfaceId, WorkflowOutput][]);
  const parts = $derived(partsOf(model.current?.interface.outputs, outputs.map(([id]) => id)));
  const arrange = (next: typeof parts) => model.edit({ op: 'arrange_interface', interface: withSide(model.current?.interface, 'outputs', next) });
  const declare = (id: InterfaceId, output: WorkflowOutput) => model.edit({ op: 'set_workflow_output', id, output });

  let wanted = $state('');
  const seen = $derived.by(() => {
    const words = wanted.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length === 0) return null;
    return new Set(outputs.filter(([id, o]) => words.every((w) => `${id} ${o.description ?? ''} ${o.source.node}.${o.source.port} ${formatType(o.type, types)}`.toLowerCase().includes(w))).map(([id]) => id));
  });

  /** What nodes give and an output can be. */
  const sources = $derived(
    model.graph.nodes.flatMap((node) =>
      node.data.outputs.flatMap((port) => (port.type !== null && isConcrete(port.type) ? [{ key: `${node.id}.${port.id}`, node: node.id, port: port.id, type: port.type, title: node.data.title }] : [])),
    ),
  );
  const value = (output: WorkflowOutput) => model.outputsOf(output.source.node).find((o) => o.port === output.source.port) ?? null;
  const stale = $derived(model.runIsStale);

  let opened = $state<InterfaceId | null>(null);
  let adding = $state(false);
  let from = $state('');
  let newId = $state('');
  const source = $derived(sources.find((s) => s.key === from) ?? sources[0]);
  const suggested = $derived(source ? freshInterfaceId(`${source.node}_${source.port}`, outputs.map(([id]) => id)) : '');
  async function add() {
    if (!source) return;
    const id = newId.trim().replace(/\s+/g, '_') || suggested;
    if (outputs.some(([known]) => known === id)) return;
    if (!(await declare(id, { type: source.type, source: { node: source.node, port: source.port } }))) return;
    newId = '';
    adding = false;
  }
  const taken = $derived(outputs.some(([id]) => id === newId.trim()));
  const reroute = (id: InterfaceId, output: WorkflowOutput, key: string) => {
    const next = sources.find((s) => s.key === key);
    if (next) void declare(id, { ...output, type: next.type, source: { node: next.node, port: next.port } });
  };
</script>

{#if view}<p class="px-3 pt-1 pb-2 text-[11px] leading-snug text-muted-foreground">What the workflow gives back: values of its nodes, published under a name for a program, a test or a station.</p>{/if}
<div class="flex items-center gap-1 pr-3">
  {#if view}<span class="flex-1"></span>{:else}<h3 class="ov-section flex-1">Outputs</h3>{/if}
  <button class="ov-quiet" aria-expanded={adding} aria-label="New output" title={sources.length === 0 ? 'Add a node first: an output publishes what a node gives' : 'Publish a result of a node'} disabled={sources.length === 0} onclick={() => (adding = !adding)} data-testid="output-new"><Plus class="size-3.5" />{#if view}<span class="text-xs">New output</span>{/if}</button>
</div>
{#if outputs.length >= MANY}
  <div class="px-3 pb-1"><input class="ov-field w-full" type="search" placeholder="Find an output" aria-label="Find an output" bind:value={wanted} data-testid="find-output" /></div>
{/if}
{#if adding && source}
  <form
    class="ov-add mx-3 mb-2 flex flex-col gap-1.5 rounded-lg bg-muted p-2"
    onsubmit={(event) => {
      event.preventDefault();
      void add();
    }}
  >
    <Select class="w-full font-mono" aria-label="Result to publish" value={source.key} onchange={(event) => (from = event.currentTarget.value)}>
      {#each sources as one (one.key)}<option value={one.key} title={one.title} data-detail={formatType(one.type, types)} data-color={typeColor(one.type, types)}>{one.key}</option>{/each}
    </Select>
    <div class="flex items-center gap-1.5">
      <Input class="h-7 min-w-0 flex-1 px-2 font-mono text-xs" placeholder={suggested} aria-label="New output id" aria-invalid={taken} bind:value={newId} spellcheck={false} />
      <Button type="submit" size="xs" disabled={taken} title={taken ? 'There is an output of this name' : ''}>Add output</Button>
    </div>
  </form>
{/if}

<Arranged {parts} shown={seen} side="output" onarrange={arrange} {row} />
{#if outputs.length === 0 || seen?.size === 0}
  <p class="px-3 py-1 text-[11px] text-muted-foreground">{outputs.length > 0 ? 'No matching output.' : 'No outputs. An output publishes a result of a node.'}</p>
{/if}

{#snippet row(id: InterfaceId, arranging: Arranging)}
  {@const output = model.current?.outputs[id]}
  {#if output}
    {@const key = `${output.source.node}.${output.source.port}`}
    {@const result = value(output)}
    <div class="ov-property" data-testid="workflow-output-{id}">
      <div class="line short">
        <button class="name" aria-expanded={opened === id} title={output.description || `Published from ${key}`} onclick={() => (opened = opened === id ? null : id)} data-testid="output-about-{id}">
          <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(output.type, types)}"></span>
          <span class="truncate">{id}</span><span class="sr-only">{formatType(output.type, types)}</span>
        </button>
        <div class="value">
          {#if result}
            <div class="truncate px-1.5 leading-6" class:opacity-60={stale} title={stale ? 'From a run of an earlier revision' : 'What the last run gave'}>{formatValue(result.value, types)}{output.unit ? ` ${output.unit}` : ''}</div>
          {:else}
            <div class="truncate px-1.5 font-mono leading-6 text-muted-foreground" title="Published from {key}">{key}</div>
          {/if}
        </div>
        <button class="source" aria-label="Select {output.source.node}" title="Select {key}" onclick={() => model.focusNode(output.source.node)}><ArrowUpRight class="size-3.5" /></button>
      </div>
      {#if opened === id}
        <div class="about" data-testid="output-definition-{id}">
          <NameField {model} {id} side="output" onrenamed={(to) => (opened = to)} />
          <label class="ov-row"><span>Description</span><input class="ov-field" value={output.description ?? ''} placeholder="What this output says" aria-label="Description of output {id}" onchange={(event) => declare(id, { ...output, description: event.currentTarget.value })} /></label>
          <div class="ov-row">
            <span>Source</span>
            <Select class="w-full font-mono" aria-label="Source of output {id}" value={key} onchange={(event) => reroute(id, output, event.currentTarget.value)}>
              {#if !sources.some((s) => s.key === key)}<option value={key}>{key} (missing)</option>{/if}
              {#each sources as one (one.key)}<option value={one.key} title={one.title} data-detail={formatType(one.type, types)} data-color={typeColor(one.type, types)}>{one.key}</option>{/each}
            </Select>
          </div>
          <div class="ov-row"><span>Type</span><span class="truncate">{formatType(output.type, types)}</span></div>
          <label class="ov-row" title="Shown beside the value. It converts nothing."><span>Unit</span><input class="ov-field min-w-0" value={output.unit ?? ''} placeholder="none" aria-label="Unit of output {id}" onchange={(event) => declare(id, { ...output, unit: event.currentTarget.value.trim() || null })} /></label>
          <GroupField {id} {arranging} />
          <button class="ov-quiet mt-1 hover:text-destructive" title="Deletes the output; the node stays. You can undo this." aria-label="Remove output {id}" onclick={() => model.edit({ op: 'remove_workflow_output', id })}><Trash2 class="size-3" />Delete output</button>
        </div>
      {/if}
    </div>
  {/if}
{/snippet}
