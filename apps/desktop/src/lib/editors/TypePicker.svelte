<script lang="ts">
  // Chooses a concrete type: a registered type and, for a type constructor
  // such as List or Optional, its arguments (recursively). The choices are
  // the catalog's type definitions; nothing is listed by hand.
  import { Select } from '$lib/components/ui/select';
  import type { Type } from '$lib/bindings/Type';
  import { applyType, plainTypes, typeArgs, typeHead, type TypeMap } from '$lib/types';
  import TypePicker from './TypePicker.svelte';

  let {
    value,
    types,
    onchange,
    label = 'Type',
    allowNone = '',
    depth = 0,
  }: {
    value: Type | null;
    types: TypeMap;
    onchange: (type: Type | null) => void;
    label?: string;
    /** When set, offers "no choice" under this caption (e.g. `inferred`). */
    allowNone?: string;
    depth?: number;
  } = $props();

  const head = $derived(value === null ? null : typeHead(value));
  const args = $derived(value === null ? [] : typeArgs(value));
  const params = $derived(head === null ? [] : (types.get(head)?.params ?? []));

  function choose(id: string) {
    if (id === '') return onchange(null);
    const definition = types.get(id);
    if (!definition) return;
    // A constructor starts with its first registered scalar as argument;
    // the nested pickers refine it.
    const fallback = plainTypes(types).find((type) => type.kind === 'scalar')?.id ?? id;
    onchange(
      applyType(
        id,
        definition.params.map((_, index) => args[index] ?? fallback),
      ),
    );
  }

  function setArg(index: number, arg: Type | null) {
    if (head === null || arg === null) return;
    onchange(
      applyType(
        head,
        params.map((_, i) => (i === index ? arg : (args[i] ?? arg))),
      ),
    );
  }
</script>

<span class="inline-flex max-w-full min-w-0 flex-wrap items-center gap-0.5" data-testid="type-picker">
  <Select class="max-w-full min-w-0" aria-label={label} value={head ?? ''} onchange={(event) => choose(event.currentTarget.value)}>
    {#if allowNone}<option value="">{allowNone}</option>{:else if head === null}<option value="" disabled>Select…</option>{/if}
    {#if head !== null && !types.has(head)}<option value={head}>{head} (not registered)</option>{/if}
    {#each plainTypes(types) as definition (definition.id)}
      <option value={definition.id} title={definition.description}>{definition.display_name}</option>
    {/each}
  </Select>
  {#if params.length > 0 && depth < 4}
    <span class="text-muted-foreground">&lt;</span>
    {#each params as param, index (param.id)}
      <TypePicker
        value={args[index] ?? null}
        {types}
        onchange={(arg) => setArg(index, arg)}
        label="{label}: {param.display_name}"
        depth={depth + 1}
      />
    {/each}
    <span class="text-muted-foreground">&gt;</span>
  {/if}
</span>
