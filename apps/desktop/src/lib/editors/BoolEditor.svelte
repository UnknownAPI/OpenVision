<script lang="ts">
  import type { Literal } from '$lib/bindings/Literal';
  import type { TypeId } from '$lib/bindings/TypeId';

  let {
    value,
    onchange,
    disabled = false,
  }: {
    value: Literal | null;
    type: TypeId;
    onchange: (value: Literal) => void;
    disabled?: boolean;
    placeholder?: string;
  } = $props();
</script>

<div class="flex h-6 items-center gap-2">
  <input
    type="checkbox"
    class="size-3.5 accent-primary"
    checked={value === true}
    onchange={(event) => onchange(event.currentTarget.checked)}
    {disabled}
  />
  <span class="font-mono text-xs text-muted-foreground">{value === null ? '' : String(value)}</span>
</div>
