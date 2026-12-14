<script lang="ts">
  // Edits a constant of any type from the type's backend definition.
  //
  // The editor is chosen by the *shape* the definition declares — scalar,
  // enum, quantity, list, optional, structure — never by a hard-coded type list, so a
  // type contributed by an extension gets an editor without frontend code.
  // A specialised editor registered for the type's identifier takes
  // precedence. Types without constants are shown read-only.
  import Plus from '@lucide/svelte/icons/plus';
  import X from '@lucide/svelte/icons/x';
  import type { Literal } from '$lib/bindings/Literal';
  import type { NumberRange } from '$lib/bindings/NumberRange';
  import type { Type } from '$lib/bindings/Type';
  import { valueEditors } from '$lib/extensibility/registry';
  import { formatLiteral, quantityLiteral } from '$lib/format';
  import { definitionOf, formatType, initialLiteral, typeArgs, typeHead, type TypeMap } from '$lib/types';
  import BoolEditor from './BoolEditor.svelte';
  import ScalarEditor from './ScalarEditor.svelte';
  import ValueField from './ValueField.svelte';

  let {
    value,
    type,
    types,
    onchange,
    disabled = false,
    placeholder = '',
    label = '',
    range = null,
    onlive,
  }: {
    /** The constant; `null` is "no value" (and the absent optional). */
    value: Literal | null;
    type: Type;
    types: TypeMap;
    onchange: (value: Literal) => void;
    disabled?: boolean;
    placeholder?: string;
    /** Accessible name of the field, e.g. the port's display name. */
    label?: string;
    /** For a number: the values the port accepts. */
    range?: NumberRange | null;
    /** The value while a number in it is pulled or typed; null: nothing became of it. */
    onlive?: (value: Literal | null, by: 'hand' | 'typed') => void;
  } = $props();

  const head = $derived(typeHead(type));
  const Custom = $derived(head === null ? undefined : valueEditors.get(head));
  const definition = $derived(definitionOf(type, types));
  const inner = $derived(typeArgs(type)[0] ?? null);

  const items = $derived(Array.isArray(value) ? value : []);
  const record = $derived(
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value : {},
  );

  // A quantity constant always names its unit; a missing or malformed one
  // starts from the base unit.
  const quantity = $derived(quantityLiteral(value));
  const unitId = $derived(
    quantity?.unit ?? (definition?.kind === 'quantity' ? definition.base_unit : ''),
  );

  function setItem(index: number, item: Literal) {
    onchange(items.map((existing, i) => (i === index ? item : existing)));
  }

  /** Whether values of the type are edited field by field or item by item. */
  function structured(of: Type): boolean {
    const fieldHead = typeHead(of);
    if (fieldHead !== null && valueEditors.get(fieldHead) !== undefined) return false;
    const kind = definitionOf(of, types)?.kind;
    return kind === 'struct' || kind === 'list';
  }

  function addItem() {
    if (inner === null) return;
    const initial = initialLiteral(inner, types);
    if (initial !== undefined) onchange([...items, initial]);
  }
</script>

{#if Custom}
  <Custom {value} {type} {types} {onchange} {onlive} {range} {disabled} {placeholder} {label} />
{:else if definition?.kind === 'scalar'}
  {#if definition.repr === 'bool'}
    <BoolEditor {value} {type} {onchange} {disabled} {label} />
  {:else}
    <ScalarEditor {value} {type} {onchange} {onlive} {disabled} {placeholder} {label} {range} />
  {/if}
{:else if definition?.kind === 'enum'}
  <select
    class="ov-select w-full"
    aria-label={label || definition.display_name}
    data-testid="enum-editor"
    value={typeof value === 'string' ? value : ''}
    onchange={(event) => onchange(event.currentTarget.value)}
    {disabled}
  >
    {#if typeof value !== 'string'}
      <option value="" disabled>{placeholder || 'choose…'}</option>
    {:else if !definition.variants.some((variant) => variant.id === value)}
      <option {value}>{value} (not a variant)</option>
    {/if}
    {#each definition.variants as variant (variant.id)}
      <option value={variant.id} title={variant.description}>{variant.display_name}</option>
    {/each}
  </select>
{:else if definition?.kind === 'quantity'}
  <div class="flex items-start gap-1" data-testid="quantity-editor">
    <div class="min-w-0 flex-1">
      <ScalarEditor
        value={quantity?.value ?? null}
        type="core.float"
        onchange={(magnitude) => onchange({ value: magnitude, unit: unitId })}
        onlive={onlive && ((magnitude, by) => onlive(magnitude === null ? null : { value: magnitude, unit: unitId }, by))}
        {disabled}
        {placeholder}
        label={label || definition.display_name}
      />
    </div>
    <select
      class="ov-select w-auto shrink-0"
      aria-label="{label || definition.display_name} unit"
      title="The unit of the number. Changing it keeps the number and changes what it means."
      data-testid="unit-editor"
      value={unitId}
      onchange={(event) => onchange({ value: quantity?.value ?? 0, unit: event.currentTarget.value })}
      {disabled}
    >
      {#if !definition.units.some((unit) => unit.id === unitId)}
        <option value={unitId}>{unitId} (not a unit)</option>
      {/if}
      {#each definition.units as unit (unit.id)}
        <option value={unit.id} title={unit.display_name}>{unit.symbol}</option>
      {/each}
    </select>
  </div>
{:else if definition?.kind === 'optional' && inner !== null}
  <div class="flex items-start gap-1.5" data-testid="optional-editor">
    <input
      type="checkbox"
      class="mt-1.5 size-3.5 shrink-0 accent-primary"
      aria-label="{label || 'Value'} is present"
      checked={value !== null}
      onchange={(event) => {
        if (!event.currentTarget.checked) return onchange(null);
        const initial = initialLiteral(inner, types);
        if (initial !== undefined) onchange(initial);
      }}
      {disabled}
    />
    <div class="min-w-0 flex-1">
      {#if value === null}
        <span class="font-mono text-xs leading-6 text-muted-foreground italic">none</span>
      {:else}
        <ValueField {value} type={inner} {types} {onchange} {onlive} {disabled} {label} />
      {/if}
    </div>
  </div>
{:else if definition?.kind === 'list' && inner !== null}
  <div class="flex flex-col gap-0.5" data-testid="list-editor">
    {#each items as item, index (index)}
      <div class="flex items-start gap-1">
        <span class="w-4 shrink-0 text-right font-mono text-[11px] leading-6 text-muted-foreground">{index}</span>
        <div class="min-w-0 flex-1">
          <ValueField
            value={item}
            type={inner}
            {types}
            onchange={(next) => setItem(index, next)}
            onlive={onlive && ((next, by) => onlive(next === null ? null : items.map((existing, i) => (i === index ? next : existing)), by))}
            {disabled}
            label="{label || 'Item'} {index}"
          />
        </div>
        <button
          class="p-1 text-muted-foreground hover:text-destructive disabled:opacity-40"
          aria-label="Remove item {index}"
          onclick={() => onchange(items.filter((_, i) => i !== index))}
          {disabled}
        >
          <X class="size-3" />
        </button>
      </div>
    {/each}
    <button
      class="flex items-center gap-1 self-start px-1 text-[11px] text-muted-foreground hover:text-foreground disabled:opacity-40"
      aria-label="Add item to {label || 'list'}"
      onclick={addItem}
      disabled={disabled || initialLiteral(inner, types) === undefined}
    >
      <Plus class="size-3" />{items.length === 0 ? 'empty — add item' : 'add item'}
    </button>
  </div>
{:else if definition?.kind === 'struct'}
  <div class="flex flex-col gap-0.5 border-l pl-1.5" data-testid="struct-editor">
    {#each definition.fields as field (field.id)}
      <!-- A structured field gets its label on a line of its own: labels
           side by side at every level would leave a nested editor less
           width than a narrow panel has. -->
      {@const nested = structured(field.type)}
      <div class={nested ? 'flex flex-col' : 'flex items-start gap-1.5'} title={field.description} data-testid="struct-field-{field.id}">
        <span class="{nested ? '' : 'w-20 shrink-0'} truncate text-[11px] leading-6 text-muted-foreground">{field.display_name}</span>
        <div class="min-w-0 flex-1">
          <ValueField
            value={record[field.id] ?? field.default ?? null}
            type={field.type}
            {types}
            onchange={(next) => onchange({ ...record, [field.id]: next })}
            onlive={onlive && ((next, by) => onlive(next === null ? null : { ...record, [field.id]: next }, by))}
            {disabled}
            label={field.display_name}
          />
        </div>
      </div>
    {/each}
  </div>
{:else}
  <span
    class="font-mono text-xs text-muted-foreground"
    data-testid="readonly-value"
    title="{formatType(type, types)} values cannot be entered as constants"
  >
    {value === null ? placeholder || `${formatType(type, types)} — no constant form` : formatLiteral(value)}
  </span>
{/if}
