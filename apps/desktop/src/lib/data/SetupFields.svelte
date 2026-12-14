<script lang="ts">
  // What the dataset is, and the metadata recorded with every sample.
  import Plus from '@lucide/svelte/icons/plus';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import type { Loose } from '$lib/backend/data';
  import type { DataModel } from '$lib/state/data.svelte';
  import FieldList from './FieldList.svelte';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);
  const offered = $derived(data.contributions.flatMap((c) => (c.field && !header.fields.some((f) => f.id === c.field!.id) ? [c.field] : [])));
  const ABOUT = [
    ['name', 'Name', ''],
    ['description', 'Description', 'What the samples show, and what the dataset is for'],
    ['license', 'License', 'e.g. CC BY 4.0'],
    ['owner', 'Owner', 'Person or team responsible'],
    ['source', 'Source', 'Where the samples come from'],
    ['attribution', 'Attribution', 'How to credit the authors'],
  ] as const;

  const store = async (fields: MetadataField[], drop: string[] = []) => (await data.edit({ edit: 'set_fields', fields: fields as Loose<MetadataField[]>, drop })) !== null;
  async function remove(field: MetadataField): Promise<void> {
    if (await data.app.backend.confirm(`Delete the field “${field.name}” and its value in every sample? Frozen versions keep both. You can undo this.`, { action: 'Delete field', danger: true })) await store(header.fields.filter((x) => x.id !== field.id), [field.id]);
  }
</script>

<div class="flex max-w-3xl flex-col gap-6" data-testid="setup-fields-view">
  <section class="flex max-w-xl flex-col gap-1">
    <h2 class="pb-1 text-sm font-semibold">Dataset</h2>
    {#each ABOUT as [part, title, hint] (part)}
      <label class="ov-row"><span>{title}</span><input class="ov-field" disabled={!data.draft} value={header[part]} placeholder={hint} onchange={(e) => data.edit({ edit: 'describe', [part]: e.currentTarget.value.trim() })} data-testid="about-{part}" /></label>
    {/each}
  </section>
  <section class="flex flex-col gap-2">
    <div>
      <h2 class="text-sm font-semibold">Sample metadata</h2>
      <p class="text-muted-foreground">Fields recorded with every sample, for example the camera or the production line. Samples can be filtered, grouped and divided by them.</p>
    </div>
    <FieldList what="field" testid="field" disabled={!data.draft} fields={header.fields} onchange={store} onremove={remove} />
    {#if data.draft && offered.length > 0}
      <div class="flex flex-wrap items-center gap-1.5 pt-1">
        <span class="text-muted-foreground">Suggested</span>
        {#each offered as f (f.id)}<button class="ov-chip" title={f.description} onclick={() => store([...header.fields, f])} data-testid="field-offer-{f.id}"><Plus class="size-3" />{f.name}</button>{/each}
      </div>
    {/if}
  </section>
</div>
