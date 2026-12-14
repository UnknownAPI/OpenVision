<script lang="ts">
  // Edits values of fields: parameters of what extensions contribute,
  // attributes of a class. The fields say what a value must be. A value that
  // is not given is the default, which is shown and can be gone back to.
  import { Select } from '$lib/components/ui/select';
  import { NumberField } from '$lib/components/ui/number';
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

  /** From this many on there is a field to find one. */
  const MANY = 9;

  const offered = (f: MetadataField) => (f.kind === 'boolean' ? ['yes', 'no'] : (f.allowed ?? []));
  const range = (f: MetadataField) => (f.minimum === undefined && f.maximum === undefined ? '' : f.maximum === undefined ? `at least ${f.minimum}` : f.minimum === undefined ? `at most ${f.maximum}` : `${f.minimum} to ${f.maximum}`);
  const standard = (f: MetadataField) => (usual[f.id] === undefined || usual[f.id] === '' ? null : field(usual[f.id]));
  const modified = (f: MetadataField) => values[f.id] !== undefined && (standard(f) === null || field(values[f.id]) !== standard(f));
  const says = (f: MetadataField) => [f.description, range(f) && `Range: ${range(f)}${f.unit ? ` ${f.unit}` : ''}`, standard(f) && `Default: ${standard(f)}`].filter(Boolean).join('\n');

  let wrong = $state<string | null>(null);
  let wanted = $state('');
  let only = $state(false);
  const count = $derived(fields.filter(modified).length);
  const seen = $derived.by(() => {
    const words = wanted.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return fields.filter((f) => (!only || count === 0 || modified(f)) && words.every((w) => `${f.id} ${f.name} ${f.description ?? ''}`.toLowerCase().includes(w)));
  });
  function set(f: MetadataField, text: string): void {
    const value = parseField(f.kind, text);
    wrong = value === undefined ? f.id : null;
    if (value !== undefined) onchange(f.id, value);
  }
</script>

{#if fields.length >= MANY}
  <div class="col-span-full flex items-center gap-2 pb-1">
    <input class="ov-field min-w-0 flex-1" type="search" placeholder="Find a parameter" aria-label="Find a parameter" bind:value={wanted} />
    <button type="button" class="ov-chip" aria-pressed={only && count > 0} disabled={count === 0} onclick={() => (only = !only)} data-testid="parameters-modified">{count} modified</button>
  </div>
{/if}
{#each seen as f (f.id)}
  {@const now = values[f.id]}
  <!-- svelte-ignore a11y_label_has_associated_control -->
  <label class="ov-row" title={says(f)}>
    <span class="flex min-w-0 items-center gap-1.5"><span class="truncate" class:text-foreground={modified(f)}>{f.name}{f.required ? ' *' : ''}</span>
      {#if modified(f) && !disabled && !f.required}<button type="button" class="ov-modified" aria-label="Reset {f.name}" title={standard(f) === null ? 'Modified. Click to clear.' : `Modified. Click to reset to ${standard(f)}.`} onclick={(e) => { e.preventDefault(); wrong = null; onchange(f.id, null); }} data-testid="parameter-reset-{f.id}"></button>{/if}
    </span>
    {#if f.kind === 'choice' || f.kind === 'boolean'}
      <Select class="w-full" {disabled} value={now === undefined ? '' : field(now)} onchange={(e) => set(f, e.currentTarget.value)} data-testid="parameter-{f.id}">
        <option value="">{standard(f) === null ? 'Not set' : `Default: ${standard(f)}`}</option>
        {#each offered(f) as a (a)}<option value={a}>{a}</option>{/each}
      </Select>
    {:else if f.kind === 'number' || f.kind === 'integer'}
      <NumberField optional class="w-full" whole={f.kind === 'integer'} min={f.minimum ?? null} max={f.maximum ?? null} unit={f.unit ?? ''} {disabled} value={typeof now === 'number' ? now : null} placeholder={standard(f) ?? (range(f) || 'default')} onchange={(n) => onchange(f.id, n)} testid="parameter-{f.id}" />
    {:else}
      <span class="block">
        <input class="ov-field w-full" aria-invalid={wrong === f.id} {disabled} value={field(now)} placeholder={standard(f) ?? 'default'} onchange={(e) => set(f, e.currentTarget.value)} data-testid="parameter-{f.id}" />
        {#if wrong === f.id}<span class="text-[11px] text-destructive" role="alert">Invalid {f.kind}. Not applied.</span>{/if}
      </span>
    {/if}
  </label>
{:else}
  {#if fields.length > 0}<p class="text-muted-foreground">No matching parameter.</p>{/if}
{/each}
