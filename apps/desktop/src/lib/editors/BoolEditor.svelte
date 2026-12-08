<script lang="ts">
  import type { Literal } from '$lib/bindings/Literal';
  import type { Type } from '$lib/bindings/Type';
  import type { TypeMap } from '$lib/types';

  let {
    value,
    onchange,
    disabled = false,
    label = undefined,
  }: {
    value: Literal | null;
    type: Type;
    types?: TypeMap;
    onchange: (value: Literal) => void;
    disabled?: boolean;
    placeholder?: string;
    label?: string;
  } = $props();
</script>

<div class="flex h-6 items-center gap-2">
  <input
    type="checkbox"
    class="size-3.5 accent-primary"
    checked={value === true}
    onchange={(event) => onchange(event.currentTarget.checked)}
    aria-label={label}
    {disabled}
  />
  <span class="font-mono text-xs text-muted-foreground">{value === null ? '' : String(value)}</span>
</div>
