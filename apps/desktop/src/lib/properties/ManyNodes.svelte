<script lang="ts">
  // Several nodes chosen: what they have in common can be set for all of them
  // at once. Nothing is changed before it is applied; then it is one change.
  import type { EditCommand } from '$lib/bindings/EditCommand';
  import type { Literal } from '$lib/bindings/Literal';
  import type { PortId } from '$lib/bindings/PortId';
  import { Button } from '$lib/components/ui/button';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { formatLiteral, typeColor } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { isConcrete, isSerializable } from '$lib/types';
  import { changesOf, sharedOf } from './many';

  let { model }: { model: AppModel } = $props();

  const views = $derived(model.selection.flatMap((id) => model.graph.nodes.find((n) => n.id === id)?.data ?? []));
  const definitionOf = (typeId: string, node: string) => model.definitions.get(typeId)?.definition ?? model.current?.definitions[node] ?? null;
  const all = $derived(
    sharedOf(
      views,
      model.current?.nodes ?? {},
      (node, port) => definitionOf(node.typeId, node.nodeId)?.inputs.find((i) => i.id === port)?.default ?? null,
      (type) => isConcrete(type) && isSerializable(type, model.types),
    ),
  );
  let drafts = $state.raw<Readonly<Record<PortId, Literal>>>({});
  const changes = $derived(changesOf(all.shared, drafts));
  const touched = $derived(new Set(changes.map((c) => (c as Extract<EditCommand, { op: 'set_binding' }>).node)));
  const changesIn = (port: PortId) => changes.filter((c) => (c as { port?: PortId }).port === port).length;

  function drop(port: PortId) {
    const { [port]: _, ...rest } = drafts;
    drafts = rest;
  }
  async function apply() {
    if (await model.edit(changes)) drafts = {};
  }
  const few = (names: string[], most = 4) => (names.length <= most ? names.join(', ') : `${names.slice(0, most).join(', ')} and ${names.length - most} more`);
</script>

<div data-testid="many-nodes">
  <div class="px-3 py-2">
    <div class="text-sm font-semibold">{views.length} nodes selected</div>
    <div class="truncate text-[11px] text-muted-foreground" title={views.map((v) => v.nodeId).join(', ')}>{few(views.map((v) => v.title))}</div>
  </div>
  {#if all.shared.length > 0}<div class="ov-section">Common properties</div>{/if}
  {#each all.shared as s (s.port)}
    {@const draft = drafts[s.port]}
    <div class="px-3 py-0.5" data-testid="shared-{s.port}">
      <div class="grid grid-cols-[minmax(4.5rem,38%)_minmax(0,1fr)] items-start gap-x-1">
        <span class="flex h-6 min-w-0 items-center gap-1.5" title={s.row.description}>
          <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(s.type, model.types)}"></span><span class="truncate">{s.row.name}</span>
        </span>
        {#if s.settable.length === 0}
          <span class="truncate leading-6 text-muted-foreground">Set by connection or variable in all of them</span>
        {:else if draft === undefined && s.values.length > 1}
          <button class="h-6 truncate rounded-md bg-field px-1.5 text-left text-muted-foreground italic hover:bg-accent" title={s.values.map((v) => `${formatLiteral(v.value)}: ${v.nodes.join(', ')}`).join('\n')} onclick={() => (drafts = { ...drafts, [s.port]: s.values[0]!.value })} data-testid="mixed-{s.port}">mixed: {few(s.values.map((v) => formatLiteral(v.value)), 3)}</button>
        {:else}
          <ValueField value={draft ?? s.value} type={s.type} types={model.types} range={s.row.range} label={s.row.name} onchange={(value) => (drafts = { ...drafts, [s.port]: value })} />
        {/if}
      </div>
      {#if draft !== undefined}
        <p class="flex items-center gap-1 pl-3.5 text-[11px] text-primary" data-testid="proposed-{s.port}">
          {changesIn(s.port) === 0 ? 'Already set on all of them' : `changes ${changesIn(s.port)} of ${views.length}`}
          <button class="ml-auto rounded-md px-1 text-muted-foreground hover:bg-accent" onclick={() => drop(s.port)}>Leave unchanged</button>
        </p>
      {/if}
      {#if s.elsewhere.length > 0 && s.settable.length > 0}<p class="pl-3.5 text-[11px] text-muted-foreground" title={s.elsewhere.join(', ')}>{s.elsewhere.length} read{s.elsewhere.length === 1 ? 's' : ''} it from elsewhere and stay{s.elsewhere.length === 1 ? 's' : ''} as {s.elsewhere.length === 1 ? 'it is' : 'they are'}</p>{/if}
    </div>
  {:else}
    <p class="px-3 text-muted-foreground">No common properties.</p>
  {/each}
  {#if all.others.length > 0}<p class="px-3 pt-2 text-[11px] text-muted-foreground" data-testid="not-shared">Only on some nodes: {few(all.others, 8)}.</p>{/if}
  {#if Object.keys(drafts).length > 0}
    <div class="sticky bottom-0 mx-2 mt-2 flex items-center gap-1 rounded-lg bg-muted px-2 py-1 text-[11px]" data-testid="many-proposed">
      <span class="min-w-0 flex-1">{changes.length} change{changes.length === 1 ? '' : 's'} in {touched.size} node{touched.size === 1 ? '' : 's'}, not made yet</span>
      <Button size="xs" disabled={changes.length === 0} onclick={apply} data-testid="many-apply">Apply</Button>
      <Button size="xs" variant="outline" onclick={() => (drafts = {})} data-testid="many-discard">Discard</Button>
    </div>
  {/if}
</div>
