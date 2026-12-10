<script lang="ts">
  // Edits a number or string constant. The value is committed on Enter or
  // when the field loses focus, and only if it parses for the port's type.
  import type { Literal } from '$lib/bindings/Literal';
  import type { NumberRange } from '$lib/bindings/NumberRange';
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
    range = null,
  }: {
    value: Literal | null;
    type: Type;
    types?: TypeMap;
    onchange: (value: Literal) => void;
    disabled?: boolean;
    placeholder?: string;
    label?: string;
    /** The values a number may take; others are refused here (and by the backend). */
    range?: NumberRange | null;
  } = $props();

  const rangeText = $derived(range === null ? undefined : describeRange(range));

  function describeRange(r: NumberRange): string {
    if (r.min !== null && r.max !== null) return `between ${r.min} and ${r.max}`;
    if (r.min !== null) return `at least ${r.min}`;
    if (r.max !== null) return `at most ${r.max}`;
    return 'any number';
  }

  function inRange(n: number): boolean {
    return range === null || ((range.min === null || n >= range.min) && (range.max === null || n <= range.max));
  }

  let draft = $state('');
  let invalid = $state(false);

  $effect(() => {
    draft = value === null ? '' : String(value);
    invalid = false;
  });

  function commit() {
    if (draft === '' && value === null) return;
    const parsed = parseLiteral(draft, type);
    if (parsed === undefined || (typeof parsed === 'number' && !inRange(parsed))) {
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
  title={rangeText === undefined ? undefined : `A number ${rangeText}`}
  data-range={rangeText}
  spellcheck={false}
  aria-label={label}
  {disabled}
  {placeholder}
/>
