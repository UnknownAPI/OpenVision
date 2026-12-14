<script lang="ts">
  // Takes images and annotations in. Nothing is stored before the person
  // has seen what would be.
  import type { Duplicates } from '$lib/bindings/data/Duplicates';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { GroupRule } from '$lib/bindings/data/GroupRule';
  import type { ImportReport } from '$lib/bindings/data/ImportReport';
  import type { ImportRequest } from '$lib/bindings/data/ImportRequest';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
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
  <p class="text-muted-foreground">From a folder of images or a file in a format an extension reads. Files are only read: nothing in them is run.</p>
  <div class="flex items-center gap-2">
    <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => pick(true)} data-testid="import-folder">Choose a folder…</Button>
    <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => pick(false)} data-testid="import-file">Choose a file…</Button>
    <span class="truncate" title={source ?? ''} data-testid="import-source">{source ?? ''}</span>
  </div>
  {#if source}
    <label class="flex items-center gap-2">
      <span class="w-32">Format</span>
      <select class="ov-select" bind:value={format} data-testid="import-format">
        <option value="">found from the files</option>
        {#each formats as f (f.id)}<option value={f.id}>{f.title}</option>{/each}
      </select>
    </label>
    {#if contribution}
      <p class="text-muted-foreground">{contribution.description}</p>
      <Parameters fields={contribution.parameters} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
    {/if}
    <label class="flex items-center gap-2">
      <span class="w-32">Images already here</span>
      <select class="ov-select" bind:value={duplicates}>
        <option value="skip">leave out</option>
        <option value="merge">add what is new to them</option>
        <option value="add">add as further samples</option>
      </select>
    </label>
    <div class="flex items-center gap-2">
      <span class="w-32">Shows the same part</span>
      <select class="ov-select" bind:value={grouping} aria-label="Shows the same part" data-testid="import-grouping">
        <option value="">not known</option>
        <option value="folder">images of one folder</option>
        <option value="name">names that begin alike</option>
        <option value="field">the same value of a field</option>
      </select>
      {#if grouping === 'name'}
        the first <input type="number" min="1" class="ov-select w-12" bind:value={parts} aria-label="Parts of the name" /> parts between
        <input class="ov-select w-8" bind:value={separator} aria-label="Separator" />
      {:else if grouping === 'field'}
        <select class="ov-select" bind:value={groupField} aria-label="Field of the part">
          <option value="">…</option>
          {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
        </select>
      {/if}
    </div>
    <label class="flex items-center gap-2">
      <span class="w-32">Partition</span>
      <select class="ov-select" bind:value={partition}>
        <option value="">as the files say</option>
        {#each header.partitions.filter((p) => !p.locked) as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
    </label>
    <label class="flex items-center gap-2"><span class="w-32">Tags</span><input class="ov-select flex-1" bind:value={tags} placeholder="with commas" /></label>
    <label class="flex items-start gap-2"><span class="w-32">Only files like</span><textarea class="ov-select h-12 flex-1" bind:value={include} placeholder="one pattern per line: good/**/*.png"></textarea></label>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={link} />leave the images where they are and remember their checksums</label>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={confirmed} data-testid="import-confirmed" />the annotations are known to be right (otherwise they await review)</label>
    <div class="flex gap-2">
      <Button size="xs" variant="outline" disabled={data.busy !== null} onclick={preview} data-testid="import-preview">See what it would add</Button>
      <Button size="xs" disabled={data.busy !== null || !current} onclick={take} data-testid="import-do">Import</Button>
    </div>
  {/if}
  {#if report}
    <div class="flex flex-col gap-1 border p-3 rounded-lg" data-testid="import-report" data-done={report.done}>
      {#if !report.done && !current}<p class="text-warning">The settings were changed since: see again what it would add.</p>{/if}
      <p class="font-medium">
        {report.done ? 'Imported' : 'It would import'}: {report.added} samples with {report.annotations} annotations{report.merged ? `, ${report.merged} completed` : ''}{report.skipped
          ? `, ${report.skipped} left out because the image is here`
          : ''}{report.failed ? `, ${report.failed} that cannot be read` : ''}.
      </p>
      {#if report.unannotated > 0}<p>{report.unannotated} samples without annotations: whether they are good or just not looked at, the files do not say.</p>{/if}
      {#if report.new_fields.length > 0}<p>New metadata fields: {report.new_fields.join(', ')}</p>{/if}
      {#if report.new_partitions.length > 0}<p>New partitions: {report.new_partitions.join(', ')}</p>{/if}
      {#if !report.done && (report.new_classes.length > 0 || Object.keys(classes).length > 0)}
        <p>Classes of the files. Give them to a class here or leave them out, then look again:</p>
        {#each [...new Set([...report.new_classes, ...Object.keys(classes)])] as c (c)}
          <label class="flex items-center gap-2">
            <span class="w-40 truncate font-mono">{c}</span>
            <select class="ov-select" value={c in classes ? classes[c] || '-' : 'new'} onchange={(e) => give(c, e.currentTarget.value)}>
              <option value="new">a new class</option>
              <option value="-">leave out</option>
              {#each header.schema.classes as k (k.id)}<option value={k.id}>{k.name}</option>{/each}
            </select>
          </label>
        {/each}
      {/if}
      {#if report.problem_count > 0}
        <p>{report.problem_count} things to know:</p>
        <ul class="max-h-48 overflow-y-auto border p-1 rounded-md">
          {#each report.problems as p, i (i)}<li class="ov-text" class:text-destructive={p.level === 'error'}><span class="font-mono text-muted-foreground">{p.place}</span> {p.message}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>
