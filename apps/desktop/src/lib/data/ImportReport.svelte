<script lang="ts">
  // What an import would bring, or brought: the counts, where the classes of
  // the files go, and what could not be read.
  import { Select } from '$lib/components/ui/select';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, full = false }: { data: DataModel; /** It stands for itself, and says so when there is none. */ full?: boolean } = $props();
  const header = $derived(data.overview!.header);
  const form = $derived(data.forms.import);
  const report = $derived(form.report);
</script>

{#if report}
    <div class="flex flex-col gap-1" data-testid={full ? 'import-report-full' : 'import-report'} data-done={report.done}>
      {#if !report.done && !form.current}
        <p class="flex items-center gap-2 text-warning">Settings have changed. Preview again.</p>
      {/if}
      <p class="font-medium">
        {report.done ? 'Imported' : 'Preview'}: {report.added} samples with {report.annotations} annotations{report.merged ? `, ${report.merged} merged` : ''}{report.skipped
          ? `, ${report.skipped} skipped as duplicates`
          : ''}{report.failed ? `, ${report.failed} unreadable` : ''}.
      </p>
      {#if report.unannotated > 0}<p>{report.unannotated} samples have no annotations. The files do not say whether they are defect-free or not yet annotated.</p>{/if}
      {#if report.new_fields.length > 0}<p>New metadata fields: {report.new_fields.join(', ')}</p>{/if}
      {#if report.new_partitions.length > 0}<p>New partitions: {report.new_partitions.join(', ')}</p>{/if}
      {#if !report.done && (report.new_classes.length > 0 || Object.keys(form.classes).length > 0)}
        <p>Class mapping</p>
        {#each [...new Set([...report.new_classes, ...Object.keys(form.classes)])] as c (c)}
          <label class="ov-row">
            <span class="truncate font-mono">{c}</span>
            <Select value={c in form.classes ? form.classes[c] || '-' : 'new'} onchange={(e) => form.give(c, e.currentTarget.value)}>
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
{:else if full}
  <p class="text-muted-foreground">Nothing is chosen yet.</p>
{/if}
{#if full && form.source}
  <Button class="mt-1 self-start" size="xs" variant="outline" disabled={data.busy !== null || !data.draft} onclick={() => form.preview()} data-testid="import-preview-full">Preview again</Button>
{/if}
