<script lang="ts">
  // What the dataset is, and what is recorded of every sample.
  import type { FieldKind } from '$lib/bindings/data/FieldKind';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { identifier } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);
  const offered = $derived(data.contributions.flatMap((c) => (c.field && !header.fields.some((f) => f.id === c.field!.id) ? [c.field] : [])));
  const KINDS: FieldKind[] = ['text', 'number', 'integer', 'boolean', 'timestamp', 'choice'];
  const ABOUT = [
    ['name', 'Name'],
    ['description', 'Description'],
    ['license', 'Licence'],
    ['owner', 'Owner'],
    ['source', 'Where it is from'],
    ['attribution', 'How to name its authors'],
  ] as const;

  let name = $state('');
  let kind = $state<FieldKind>('text');
  let unit = $state('');
  let allowed = $state('');

  const store = (fields: MetadataField[], drop: string[] = []) => data.edit({ edit: 'set_fields', fields: fields as Loose<MetadataField[]>, drop });
  async function remove(field: MetadataField): Promise<void> {
    if (await data.app.backend.confirm(`Remove “${field.name}” and what is recorded in it of every sample? Versions keep it, and undo brings it back.`)) await store(header.fields.filter((x) => x.id !== field.id), [field.id]);
  }
  async function add(): Promise<void> {
    const values = allowed.split(',').map((v) => v.trim()).filter(Boolean);
    const made: MetadataField = { id: identifier(name).replaceAll('-', '_'), name: name.trim(), kind, ...(unit.trim() ? { unit: unit.trim() } : {}), ...(kind === 'choice' ? { allowed: values } : {}) };
    if (made.id && (await store([...header.fields, made]))) name = '';
  }
</script>

<div class="flex max-w-3xl flex-col gap-4" data-testid="setup-fields-view">
  {#key data.overview!.revision}
    <div class="flex flex-col gap-1">
      {#each ABOUT as [part, title] (part)}
        <label class="flex items-center gap-2"><span class="w-40 shrink-0">{title}</span><input class="ov-select flex-1" disabled={!data.draft} value={header[part]} onchange={(e) => data.edit({ edit: 'describe', [part]: e.currentTarget.value.trim() })} data-testid="about-{part}" /></label>
      {/each}
    </div>
  {/key}
  <h2 class="font-semibold">Recorded of every sample</h2>
  <table class="text-left">
    <thead class="text-muted-foreground"><tr><th class="px-2 font-normal">name</th><th class="px-2 font-normal">id</th><th class="px-2 font-normal">what it holds</th><th class="px-2 font-normal">must be there</th><th></th></tr></thead>
    <tbody>
      {#each header.fields as f (f.id)}
        <tr class="border-t" title={f.description} data-testid="field-{f.id}">
          <td class="px-2">{f.name}</td><td class="px-2 font-mono">{f.id}</td>
          <td class="px-2">{f.kind}{f.unit ? ` in ${f.unit}` : ''}{f.allowed ? `: ${f.allowed.join(', ')}` : ''}</td>
          <td class="px-2"><input type="checkbox" disabled={!data.draft} checked={f.required ?? false} onchange={(e) => store(header.fields.map((x) => (x.id === f.id ? { ...f, required: e.currentTarget.checked } : x)))} aria-label="{f.name} must be there" /></td>
          <td class="px-2"><Button size="xs" variant="ghost" disabled={!data.draft} onclick={() => remove(f)}>Remove with its values</Button></td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if data.draft}
    <form
      class="flex flex-wrap items-center gap-2"
      onsubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <input class="ov-select w-40" bind:value={name} placeholder="new field" aria-label="Name of the new field" data-testid="field-new" />
      <select class="ov-select" bind:value={kind} aria-label="What it holds" data-testid="field-kind">{#each KINDS as k (k)}<option value={k}>{k}</option>{/each}</select>
      {#if kind === 'number' || kind === 'integer'}<input class="ov-select w-16" bind:value={unit} placeholder="unit" aria-label="Unit" />{/if}
      {#if kind === 'choice'}<input class="ov-select w-48" bind:value={allowed} placeholder="values, with commas" aria-label="Values" />{/if}
      <Button size="xs" type="submit" disabled={identifier(name) === ''} data-testid="field-add">Add</Button>
    </form>
    {#if offered.length > 0}
      <div class="flex flex-wrap items-center gap-1">
        Usual ones:
        {#each offered as f (f.id)}<Button size="xs" variant="outline" title={f.description} onclick={() => store([...header.fields, f])} data-testid="field-offer-{f.id}">{f.name}</Button>{/each}
      </div>
    {/if}
  {/if}
</div>
