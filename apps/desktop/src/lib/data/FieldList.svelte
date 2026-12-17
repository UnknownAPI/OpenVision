<script lang="ts">
  // Fields a person defines: metadata of samples, attributes of a class. One
  // line each with what matters; description, unit, range and values open
  // below it. A field keeps its identifier, whatever it is called later.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { FieldKind } from '$lib/bindings/data/FieldKind';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import { Button } from '$lib/components/ui/button';
  import { Tags } from '$lib/components/ui/field';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { identifier } from './show';

  let {
    fields,
    onchange,
    onremove = (field) => onchange(fields.filter((f) => f.id !== field.id)),
    what,
    disabled = false,
    testid,
  }: {
    fields: readonly MetadataField[];
    onchange: (fields: MetadataField[]) => unknown;
    onremove?: (field: MetadataField) => unknown;
    /** What one of them is called: `attribute`, `field`. */
    what: string;
    disabled?: boolean;
    testid: string;
  } = $props();

  const KINDS: { kind: FieldKind; name: string; about: string }[] = [
    { kind: 'text', name: 'Text', about: 'Free text' },
    { kind: 'choice', name: 'Choice', about: 'One of a list of values' },
    { kind: 'boolean', name: 'Yes / no', about: 'True or false' },
    { kind: 'number', name: 'Number', about: 'A decimal number, with a unit and a range' },
    { kind: 'integer', name: 'Integer', about: 'A whole number, with a unit and a range' },
    { kind: 'timestamp', name: 'Date and time', about: 'RFC 3339, for example 2026-12-14T08:30:00Z' },
  ];
  const numeric = (kind: FieldKind) => kind === 'number' || kind === 'integer';

  let open = $state<string | null>(null);
  let name = $state('');
  let kind = $state<FieldKind>('text');
  let values = $state.raw<string[]>([]);
  const id = $derived(identifier(name).replaceAll('-', '_'));
  const taken = $derived(fields.some((f) => f.id === id));
  const ready = $derived(id !== '' && !taken && (kind !== 'choice' || values.length > 0));

  /** What has no value is not written. */
  function change(field: MetadataField, part: Partial<Record<keyof MetadataField, unknown>>): void {
    const next = Object.fromEntries(Object.entries({ ...field, ...part }).filter(([, v]) => v !== undefined && v !== '' && v !== false)) as unknown as MetadataField;
    void onchange(fields.map((f) => (f.id === field.id ? next : f)));
  }
  /** Another kind has another range, and a choice has values from the start. */
  function turn(field: MetadataField, to: FieldKind): void {
    const both = numeric(field.kind) && numeric(to);
    change(field, { kind: to, ...(both ? {} : { unit: undefined, minimum: undefined, maximum: undefined }), allowed: to === 'choice' ? (field.allowed ?? ['Value 1']) : undefined });
    if (to === 'choice') open = field.id;
  }
  async function add(): Promise<void> {
    if (!ready) return;
    if ((await onchange([...fields, { id, name: name.trim(), kind, ...(kind === 'choice' ? { allowed: values } : {}) }])) === false) return;
    [name, values] = ['', []];
  }
  const range = (f: MetadataField) => (f.minimum !== undefined || f.maximum !== undefined ? `${f.minimum ?? '−∞'} to ${f.maximum ?? '∞'}` : '');
  const about = (f: MetadataField) => [f.allowed?.join(', '), f.unit, range(f)].filter(Boolean).join(' · ');
</script>

{#if fields.length > 0}
  <ul class="fields" data-testid="{testid}-list">
    {#each fields as f (f.id)}
      <li data-testid="{testid}-{f.id}">
        <div class="line">
          <button type="button" class="ov-quiet" aria-expanded={open === f.id} aria-label="Details of {f.name}" title="Description, {numeric(f.kind) ? 'unit, range' : 'values'}" onclick={() => (open = open === f.id ? null : f.id)}><ChevronRight class="size-3.5 transition-transform {open === f.id ? 'rotate-90' : ''}" /></button>
          <input class="ov-field bg-transparent! font-medium hover:bg-field!" {disabled} value={f.name} onchange={(e) => change(f, { name: e.currentTarget.value.trim() || f.name })} aria-label="Name of {f.name}" />
          <Select class="w-full bg-transparent! hover:bg-field!" {disabled} value={f.kind} onchange={(e) => turn(f, e.currentTarget.value as FieldKind)} aria-label="Type of {f.name}">
            {#each KINDS as k (k.kind)}<option value={k.kind} title={k.about}>{k.name}</option>{/each}
          </Select>
          <span class="truncate text-muted-foreground" title={about(f)}>{about(f)}</span>
          <label class="flex items-center gap-1.5" title="A check reports samples without a value"><input type="checkbox" {disabled} checked={f.required ?? false} onchange={(e) => change(f, { required: e.currentTarget.checked })} aria-label="{f.name} is required" />Required</label>
          <button type="button" class="ov-quiet" {disabled} aria-label="Delete {f.name}" title="Delete this {what}" onclick={() => onremove(f)}><Trash2 class="size-3.5" /></button>
        </div>
        {#if open === f.id}
          <div class="details">
            <label class="ov-row"><span>Description</span><input class="ov-field" {disabled} value={f.description ?? ''} placeholder="Shown where the value is entered" onchange={(e) => change(f, { description: e.currentTarget.value.trim() })} /></label>
            {#if f.kind === 'choice'}
              <div class="ov-row"><span>Values</span><Tags label="Values of {f.name}" {disabled} least={1} values={f.allowed ?? []} onchange={(allowed) => change(f, { allowed })} testid="{testid}-values-{f.id}" /></div>
            {:else if numeric(f.kind)}
              <label class="ov-row"><span>Unit</span><input class="ov-field w-24" {disabled} value={f.unit ?? ''} placeholder="e.g. mm" onchange={(e) => change(f, { unit: e.currentTarget.value.trim() })} /></label>
              <div class="ov-row">
                <span>Range</span>
                <span class="flex items-center gap-1.5">
                  <NumberField class="w-24" {disabled} optional whole={f.kind === 'integer'} max={f.maximum ?? null} placeholder="No minimum" value={f.minimum ?? null} onchange={(n) => change(f, { minimum: n ?? undefined })} label="Minimum of {f.name}" />
                  to
                  <NumberField class="w-24" {disabled} optional whole={f.kind === 'integer'} min={f.minimum ?? null} placeholder="No maximum" value={f.maximum ?? null} onchange={(n) => change(f, { maximum: n ?? undefined })} label="Maximum of {f.name}" />
                </span>
              </div>
            {/if}
            <div class="ov-row"><span>Identifier</span><code class="text-muted-foreground">{f.id}</code></div>
          </div>
        {/if}
      </li>
    {/each}
  </ul>
{/if}
{#if !disabled}
  <form
    class="flex flex-wrap items-center gap-1.5"
    onsubmit={(e) => {
      e.preventDefault();
      void add();
    }}
  >
    <input class="ov-field w-40" bind:value={name} placeholder="New {what}" aria-label="Name of the new {what}" aria-invalid={taken} title={taken ? `There is already a ${what} with the identifier ${id}` : undefined} data-testid="{testid}-new" />
    <Select class="w-32" bind:value={kind} aria-label="Type of the new {what}" data-testid="{testid}-kind">
      {#each KINDS as k (k.kind)}<option value={k.kind} title={k.about}>{k.name}</option>{/each}
    </Select>
    {#if kind === 'choice'}<Tags class="min-w-48 flex-1" label="Values" placeholder="Values, e.g. light, heavy" {values} onchange={(v) => (values = v)} testid="{testid}-new-values" />{/if}
    <Button size="xs" variant="outline" type="submit" disabled={!ready} data-testid="{testid}-add"><Plus />Add {what}</Button>
  </form>
{/if}

<style>
  .fields {
    border-radius: var(--radius-md);
    box-shadow: inset 0 0 0 1px var(--border);
  }
  li + li {
    border-top: 1px solid var(--border);
  }
  .line {
    display: grid;
    grid-template-columns: auto minmax(6rem, 1.2fr) 7.5rem minmax(0, 1.4fr) auto auto;
    align-items: center;
    gap: 0.25rem;
    padding: 0.1875rem 0.25rem;
  }
  .details {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 0.25rem 0.75rem 0.625rem 2rem;
  }
</style>
