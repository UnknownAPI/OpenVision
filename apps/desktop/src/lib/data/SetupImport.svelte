<script lang="ts">
  // Takes images and annotations in. Nothing is stored before the person
  // has seen what would be.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Duplicates } from '$lib/bindings/data/Duplicates';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { GroupRule } from '$lib/bindings/data/GroupRule';
  import type { ImportReport } from '$lib/bindings/data/ImportReport';
  import type { ImportRequest } from '$lib/bindings/data/ImportRequest';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import Parameters from './Parameters.svelte';
  import { withValue } from './show';

  let { data }: { data: DataModel } = $props();
  const formats = $derived(data.contributions.filter((c) => c.format?.imports));
  const header = $derived(data.overview!.header);

  let source = $state<string | null>(null);
  let format = $state('');
  let parameters = $state.raw<Record<string, FieldValue>>({});
  let include = $state('');
  let link = $state(false);
  let duplicates = $state<Duplicates>('skip');
  let partition = $state('');
  let tags = $state('');
  let grouping = $state<'' | GroupRule['by']>('');
  let separator = $state('_');
  let parts = $state(1);
  let groupField = $state('');
  let confirmed = $state(false);
  /** Where classes of the files go, once they are known. */
  let classes = $state.raw<Record<string, string>>({});
  let report = $state.raw<ImportReport | null>(null);
  /** What the report is about. Only that may be imported. */
  let reported = $state('');
  const current = $derived(report !== null && !report.done && source !== null && reported === JSON.stringify(request()));
  const contribution = $derived(formats.find((f) => f.id === format));

  function group(): GroupRule | null {
    if (grouping === 'folder') return { by: 'folder' };
    if (grouping === 'name') return { by: 'name', separator, parts };
    return grouping === 'field' && groupField ? { by: 'field', field: groupField } : null;
  }
  function request(): Loose<ImportRequest> {
    const lines = include.split('\n').map((l) => l.trim()).filter(Boolean);
    const list = tags.split(',').map((t) => t.trim()).filter(Boolean);
    const rule = group();
    return {
      source: source!,
      duplicates,
      link,
      parameters,
      classes,
      ...(format ? { format } : {}),
      ...(lines.length ? { include: lines } : {}),
      ...(partition ? { partition } : {}),
      ...(list.length ? { tags: list } : {}),
      ...(rule ? { group: rule } : {}),
      ...(confirmed ? { state: 'accepted' } : {}),
    };
  }
  async function pick(folder: boolean): Promise<void> {
    const path = folder ? await data.app.backend.pickFolder() : await data.api.pickFile('Annotations', ['json', 'csv', 'xml', 'yaml', 'txt', 'jsonl']);
    if (path === null) return;
    source = path;
    report = null;
    classes = {};
  }
  async function preview(): Promise<void> {
    const asked = request();
    report = await data.long('Reading the files', { op: 'preview_import', ...asked });
    reported = JSON.stringify(asked);
  }
  async function take(): Promise<void> {
    const made = await data.long('Importing', { op: 'import', ...request() });
    if (!made) return;
    report = made.report;
    await data.refresh();
  }
  /** A class of the files becomes a new class, one of the dataset, or nothing (`''`). */
  function give(from: string, to: string): void {
    const { [from]: _, ...rest } = classes;
    classes = to === 'new' ? rest : { ...rest, [from]: to === '-' ? '' : to };
  }
</script>

<div class="flex max-w-3xl flex-col gap-3" data-testid="setup-import-view">
  <Section title="Source" note="Select a folder of images or an annotation file in a supported format. Nothing is imported before you have seen the preview.">
  <div class="flex items-center gap-2">
    <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => pick(true)} data-testid="import-folder">Choose folder…</Button>
    <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => pick(false)} data-testid="import-file">Choose file…</Button>
    <span class="truncate" title={source ?? ''} data-testid="import-source">{source ?? ''}</span>
  </div>
  {#if source}
    <label class="ov-row">
      <span>Format</span>
      <Select bind:value={format} data-testid="import-format">
        <option value="">Detect automatically</option>
        {#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}
      </Select>
    </label>
    {#if contribution}
      <p class="text-muted-foreground">{contribution.description}</p>
      <Parameters fields={contribution.parameters} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
    {/if}
    <label class="ov-row"><span class="self-start pt-1">File patterns</span><textarea class="ov-field h-12" bind:value={include} placeholder="Optional, one per line, e.g. good/**/*.png"></textarea></label>
  {/if}
  </Section>
  {#if source}
  <Section title="Sample assignment">
    <label class="ov-row">
      <span>Partition</span>
      <Select bind:value={partition}>
        <option value="">As specified in the files</option>
        {#each header.partitions.filter((p) => !p.locked) as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </Select>
    </label>
    <label class="ov-row">
      <span>Duplicate images</span>
      <Select bind:value={duplicates}>
        <option value="skip">Skip</option>
        <option value="merge">Merge new data</option>
        <option value="add">Import as new samples</option>
      </Select>
    </label>
    <div class="ov-row" title="Samples of one group show the same part and always stay in the same partition">
      <span>Group samples by</span>
      <div class="flex flex-wrap items-center gap-2">
      <Select bind:value={grouping} aria-label="Group samples by" data-testid="import-grouping">
        <option value="">No grouping</option>
        <option value="folder">Folder</option>
        <option value="name">File name prefix</option>
        <option value="field">Metadata field</option>
      </Select>
      {#if grouping === 'name'}
        first <NumberField whole min={1} class="w-16" bind:value={parts} label="Number of segments" /> segments, separated by
        <input class="ov-field w-8" bind:value={separator} aria-label="Separator" />
      {:else if grouping === 'field'}
        <Select bind:value={groupField} aria-label="Metadata field">
          <option value="">Select a field</option>
          {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
        </Select>
      {/if}
      </div>
    </div>
    <label class="ov-row"><span>Tags</span><input class="ov-field" bind:value={tags} placeholder="Optional, separated by commas" /></label>
    <label class="flex items-center gap-1.5 pt-1"><input type="checkbox" bind:checked={link} />Link images in place instead of copying them</label>
    <label class="flex items-center gap-1.5" title="Otherwise every annotation has to be reviewed before it counts as ground truth"><input type="checkbox" bind:checked={confirmed} data-testid="import-confirmed" />Annotations are confirmed ground truth</label>
  </Section>
    <div class="flex gap-2">
      <Button size="xs" variant="outline" disabled={data.busy !== null} onclick={preview} data-testid="import-preview">Preview import</Button>
      <Button size="xs" disabled={data.busy !== null || !current} title={current ? '' : 'Preview the import first'} onclick={take} data-testid="import-do">Import</Button>
    </div>
  {/if}
  {#if report}
    <div class="flex flex-col gap-1 ov-part" data-testid="import-report" data-done={report.done}>
      {#if !report.done && !current}<p class="text-warning">Settings have changed. Preview again.</p>{/if}
      <p class="font-medium">
        {report.done ? 'Imported' : 'Preview'}: {report.added} samples with {report.annotations} annotations{report.merged ? `, ${report.merged} merged` : ''}{report.skipped
          ? `, ${report.skipped} skipped as duplicates`
          : ''}{report.failed ? `, ${report.failed} unreadable` : ''}.
      </p>
      {#if report.unannotated > 0}<p>{report.unannotated} samples have no annotations. The files do not say whether they are defect-free or not yet annotated.</p>{/if}
      {#if report.new_fields.length > 0}<p>New metadata fields: {report.new_fields.join(', ')}</p>{/if}
      {#if report.new_partitions.length > 0}<p>New partitions: {report.new_partitions.join(', ')}</p>{/if}
      {#if !report.done && (report.new_classes.length > 0 || Object.keys(classes).length > 0)}
        <p>Class mapping</p>
        {#each [...new Set([...report.new_classes, ...Object.keys(classes)])] as c (c)}
          <label class="ov-row">
            <span class="truncate font-mono">{c}</span>
            <Select value={c in classes ? classes[c] || '-' : 'new'} onchange={(e) => give(c, e.currentTarget.value)}>
              <option value="new">Create new class</option>
              <option value="-">Exclude</option>
              {#each header.schema.classes as k (k.id)}<option value={k.id}>{k.name}</option>{/each}
            </Select>
          </label>
        {/each}
      {/if}
      {#if report.problem_count > 0}
        <p>{report.problem_count} messages</p>
        <ul class="max-h-48 overflow-y-auto border p-1 rounded-md">
          {#each report.problems as p, i (i)}<li class="ov-text" class:text-destructive={p.level === 'error'}><span class="font-mono text-muted-foreground">{p.place}</span> {p.message}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>
