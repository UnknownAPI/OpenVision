<script lang="ts">
  // Picks the editor registered for a data type. Types without an editor
  // cannot be typed in; their value is shown read-only.
  import type { Literal } from '$lib/bindings/Literal';
  import type { TypeId } from '$lib/bindings/TypeId';
  import { valueEditors } from '$lib/extensibility/registry';
  import { formatLiteral } from '$lib/format';

  let {
    value,
    type,
    onchange,
    disabled = false,
    placeholder = '',
  }: {
    value: Literal | null;
    type: TypeId;
    onchange: (value: Literal) => void;
    disabled?: boolean;
    placeholder?: string;
  } = $props();

  const Editor = $derived(valueEditors.get(type));
</script>

{#if Editor}
  <Editor {value} {type} {onchange} {disabled} {placeholder} />
{:else}
  <span class="font-mono text-xs text-muted-foreground" title="No editor is registered for {type}">
    {value === null ? placeholder || '—' : formatLiteral(value)}
  </span>
{/if}
