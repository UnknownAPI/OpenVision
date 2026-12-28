<script lang="ts">
  // How images and annotations come in, a part of it at a time. Nothing is
  // stored before the person has seen what would be.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { DataModel } from '$lib/state/data.svelte';
  import ImportReport from './ImportReport.svelte';
  import Parameters from './Parameters.svelte';
  import { withValue } from './show';

  let { data, part }: { data: DataModel; part: 'source' | 'assign' | 'preview' } = $props();
  const header = $derived(data.overview!.header);
  const formats = $derived(data.contributions.filter((c) => c.format?.imports));
  const form = $derived(data.forms.import);
  const now = $derived(form.set.now);
  const contribution = $derived(formats.find((f) => f.id === now.format));
</script>

<div class="flex max-w-3xl flex-col gap-1" data-testid="setup-import-view">
  {#if part === 'source'}
    <p class="ov-text pb-1 text-muted-foreground">{form.source ?? 'A folder of images or an annotation file, chosen in the step above.'}</p>
    <label class="ov-row">
      <span>Format</span>
      <Select bind:value={now.format} data-testid="import-format">
        <option value="">Detect automatically</option>
        {#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}
      </Select>
    </label>
    {#if contribution}
      <p class="text-muted-foreground">{contribution.description}</p>
      <Parameters fields={contribution.parameters} values={now.parameters} onchange={(id, v) => (now.parameters = withValue(now.parameters, id, v))} />
    {/if}
    <label class="ov-row"><span class="self-start pt-1">File patterns</span><textarea class="ov-field h-12" bind:value={now.include} placeholder="Optional, one per line, e.g. good/**/*.png"></textarea></label>
  {:else if part === 'assign'}
    <label class="ov-row">
      <span>Partition</span>
      <Select bind:value={now.partition}>
        <option value="">As specified in the files</option>
        {#each header.partitions.filter((p) => !p.locked) as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </Select>
    </label>
    <label class="ov-row">
      <span>Duplicate images</span>
      <Select bind:value={now.duplicates}>
        <option value="skip">Skip</option>
        <option value="merge">Merge new data</option>
        <option value="add">Import as new samples</option>
      </Select>
    </label>
    <div class="ov-row" title="Samples of one group show the same part and always stay in the same partition">
      <span>Group samples by</span>
      <div class="flex flex-wrap items-center gap-2">
      <Select bind:value={now.grouping} aria-label="Group samples by" data-testid="import-grouping">
        <option value="">No grouping</option>
        <option value="folder">Folder</option>
        <option value="name">File name prefix</option>
        <option value="field">Metadata field</option>
      </Select>
      {#if now.grouping === 'name'}
        first <NumberField whole min={1} class="w-16" bind:value={now.parts} label="Number of segments" /> segments, separated by
        <input class="ov-field w-8" bind:value={now.separator} aria-label="Separator" />
      {:else if now.grouping === 'field'}
        <Select bind:value={now.groupField} aria-label="Metadata field">
          <option value="">Select a field</option>
          {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
        </Select>
      {/if}
      </div>
    </div>
    <label class="ov-row"><span>Tags</span><input class="ov-field" bind:value={now.tags} placeholder="Optional, separated by commas" /></label>
    <label class="flex items-center gap-1.5 pt-1"><input type="checkbox" bind:checked={now.link} />Link images in place instead of copying them</label>
    <label class="flex items-center gap-1.5" title="Otherwise every annotation has to be reviewed before it counts as ground truth"><input type="checkbox" bind:checked={now.confirmed} data-testid="import-confirmed" />Annotations are confirmed ground truth</label>
  {:else}
    <p class="ov-text pb-1 text-muted-foreground">What would come in is always shown before anything is stored. Classes the files name can become new ones, one of the dataset, or nothing.</p>
    <ImportReport {data} full />
  {/if}
</div>
