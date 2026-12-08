<script lang="ts">
  // Edits a number or string constant. The value is committed on Enter or
  // when the field loses focus, and only if it parses for the port's type.
  import type { Literal } from '$lib/bindings/Literal';
  import type { Type } from '$lib/bindings/Type';
  import type { TypeMap } from '$lib/types';
  import { Input } from '$lib/components/ui/input';
  import { parseLiteral } from '$lib/format';

  let {
    value,
    type,
    onchange,
    disabled = false,
    placeholder = '',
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

  let draft = $state('');
  let invalid = $state(false);

  $effect(() => {
    draft = value === null ? '' : String(value);
    invalid = false;
  });

  function commit() {
    if (draft === '' && value === null) return;
    const parsed = parseLiteral(draft, type);
    if (parsed === undefined) {
      invalid = true;
      return;
    }
    invalid = false;
    if (parsed !== value) onchange(parsed);
  }
</script>

<Input
  class="h-6 px-1.5 font-mono text-xs"
  bind:value={draft}
  onblur={commit}
  onkeydown={(event) => {
    if (event.key === 'Enter') (event.currentTarget as HTMLInputElement).blur();
  }}
  aria-invalid={invalid}
  spellcheck={false}
  aria-label={label}
  {disabled}
  {placeholder}
/>
