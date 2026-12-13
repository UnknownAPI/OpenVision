<script lang="ts">
  // Edits values of fields: parameters of what extensions contribute,
  // attributes of a class. The fields say what a value must be.
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import { field, parseField } from './show';

  let {
    fields,
    values,
    onchange,
    usual = {},
    disabled = false,
  }: {
    fields: MetadataField[];
    values: { [key in string]?: FieldValue };
    onchange: (id: string, value: FieldValue | null) => void;
    /** What holds when nothing is given. */
    usual?: { [key in string]?: FieldValue };
    disabled?: boolean;
  } = $props();

  const offered = (f: MetadataField) => (f.kind === 'boolean' ? ['yes', 'no'] : (f.allowed ?? []));
  let wrong = $state<string | null>(null);
  function set(f: MetadataField, text: string): void {
    const value = parseField(f.kind, text);
    wrong = value === undefined ? f.id : null;
    if (value !== undefined) onchange(f.id, value);
  }
</script>

{#each fields as f (f.id)}
  {@const now = values[f.id]}
  <label class="flex items-center gap-2" title={f.description}>
    <span class="w-32 shrink-0 truncate">{f.name}{f.unit ? ` [${f.unit}]` : ''}{f.required ? ' *' : ''}</span>
    {#if f.kind === 'choice' || f.kind === 'boolean'}
      <select class="ov-select flex-1" {disabled} value={now === undefined ? '' : field(now)} onchange={(e) => set(f, e.currentTarget.value)} data-testid="parameter-{f.id}">
        <option value="">{usual[f.id] === undefined ? '—' : `usual: ${field(usual[f.id])}`}</option>
        {#each offered(f) as a (a)}<option value={a}>{a}</option>{/each}
      </select>
    {:else}
      <input
        class="ov-select flex-1 {wrong === f.id ? 'border-destructive' : ''}"
        {disabled}
        value={field(now)}
        placeholder={usual[f.id] !== undefined && usual[f.id] !== '' ? field(usual[f.id]) : f.minimum !== undefined || f.maximum !== undefined ? `${f.minimum ?? '…'} to ${f.maximum ?? '…'}` : 'usual'}
        onchange={(e) => set(f, e.currentTarget.value)}
        data-testid="parameter-{f.id}"
      />
    {/if}
  </label>
{/each}
