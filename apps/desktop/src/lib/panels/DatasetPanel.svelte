<script lang="ts">
  // The dataset beside the document (docs/datasets.md): browse samples,
  // show one in the editor (its file becomes the run input and the workflow
  // runs), step through them, classify them by hand, and run the workflow
  // over all listed samples as a batch. Expected classifications (what a
  // person says) and batch outcomes (what the workflow said) stay in
  // separate columns; accepted, rejected and invalid are never merged.
  import { Select } from '$lib/components/ui/select';
  import { untrack } from 'svelte';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import ImagePlus from '@lucide/svelte/icons/image-plus';
  import X from '@lucide/svelte/icons/x';
  import More from '$lib/data/More.svelte';
  import { titled } from '$lib/data/show';
  import { Button } from '$lib/components/ui/button';
  import type { Expected } from '$lib/bindings/Expected';
  import type { Outcome } from '$lib/bindings/Outcome';
  import { carry } from '$lib/graph/carry.svelte';
  import type { Item } from '$lib/graph/item';
  import { pictureOf } from '$lib/shell/sample';
  import type { AppModel } from '$lib/state/app.svelte';
  import SampleThumbnail from './SampleThumbnail.svelte';

  let { model }: { model: AppModel } = $props();
  const data = $derived(model.datasets);
  const view = $derived(data.view);
  let newTag = $state('');

  // A long list is drawn where it is looked at; its lines are of one height then.
  const DRAW_ALL_UP_TO = 300;
  const LINE = 46;
  let top = $state(0);
  let high = $state(400);
  let list = $state<HTMLElement>();
  const part = $derived(data.samples.length > DRAW_ALL_UP_TO);
  const first = $derived(part ? Math.min(data.samples.length, Math.max(0, Math.floor(top / LINE) - 5)) : 0);
  const last = $derived(part ? Math.min(data.samples.length, Math.ceil((top + high) / LINE) + 5) : data.samples.length);
  /** The sample gone to by the arrows is in sight. */
  $effect(() => {
    const at = data.selected;
    if (at === null || !list) return;
    untrack(() => {
      const index = data.samples.findIndex((s) => s.id === at);
      if (!part || index < 0) return list?.querySelector(`[data-testid="sample-${at}"]`)?.scrollIntoView?.({ block: 'nearest' });
      const y = index * LINE;
      if (list && (y < list.scrollTop || y + 2 * LINE > list.scrollTop + high)) list.scrollTop = Math.max(0, y - high / 2);
    });
  });
  /** A sample in the hand: to Run, Debug, the viewer, an input. */
  function take(event: PointerEvent, { id, name }: { id: string; name: string }): void {
    const file = view?.files[id];
    if (file) carry.press(event, { kind: 'sample', id, name, definition: null, picture: pictureOf(file, name, id) } satisfies Item, model);
  }

  const EXPECTED: Expected[] = ['unknown', 'good', 'defective'];
  const OUTCOME_CLASS: Record<Outcome, string> = {
    accepted: 'text-success',
    rejected: 'text-warning',
    classified: '',
    invalid: 'text-destructive font-semibold',
    cancelled: 'text-muted-foreground',
  };
  const counts = $derived.by(() => {
    const totals = { accepted: 0, rejected: 0, classified: 0, invalid: 0, cancelled: 0 };
    const byOutcome = new Map<string, number>();
    for (const result of data.results.values()) {
      totals[result.outcome] += 1;
      if (result.classification) byOutcome.set(result.classification, (byOutcome.get(result.classification) ?? 0) + 1);
    }
    return { ...totals, byOutcome };
  });
  /** An outcome id as people read it, with its colour. */
  const outcomeOf = (id: string) => {
    const definition = data.outcomes.find((o) => o.id === id);
    return { name: definition?.name ?? id, color: definition?.color ?? null, description: definition?.description ?? '' };
  };
  const disagreements = $derived([...data.results.values()].filter((r) => r.agrees === false).length);
  /**
   * The finished batch against the expected good/defective labels, every
   * result kept apart (unknown, manual review and invalid included): the
   * backend's `by_expected`, the same as `ov batch` and MCP report.
   */
  const byExpected = $derived(
    Object.entries(data.report?.by_expected ?? {}).map(([expected, found]) => ({
      expected,
      cells: Object.entries(found ?? {}).map(([id, n]) => ({ id, n: n ?? 0, ...(id === 'accepted' || id === 'rejected' || id === 'invalid' ? { name: id, color: null, description: '' } : outcomeOf(id)) })),
    })),
  );

  /** The results as parts of one bar. */
  const shares = $derived([
    ...[...counts.byOutcome].map(([id, n]) => ({ id, n, look: 'bg-muted-foreground', color: outcomeOf(id).color })),
    { id: ' accepted', n: counts.accepted, look: 'bg-success', color: null },
    { id: ' rejected', n: counts.rejected, look: 'bg-warning', color: null },
    { id: ' invalid', n: counts.invalid, look: 'bg-destructive', color: null },
    { id: ' cancelled', n: counts.cancelled, look: 'bg-muted-foreground/40', color: null },
  ]);
  /** Why a batch cannot run; `null`: it can. */
  const missing = $derived(
    data.samples.length === 0
      ? (view?.dataset.samples.length ?? 0) > 0 ? 'No sample matches the filter.' : 'Import images first.'
      : !model.doc?.valid ? 'Fix the problems of the workflow first.'
        : !data.target ? (data.stringInputs.length > 0 ? 'Select the input that receives the image path.' : 'The workflow needs a String input for the image path.')
          : !data.verdictOutput && !data.outcomeOutput ? (data.boolOutputs.length > 0 ? 'Select the output that gives the verdict.' : 'The workflow needs a Boolean output for the verdict.') : null,
  );

  function onkeydown(event: KeyboardEvent): void {
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement) return;
    if (event.key === 'ArrowDown' || event.key === 'j') {
      event.preventDefault();
      void data.step(1);
    } else if (event.key === 'ArrowUp' || event.key === 'k') {
      event.preventDefault();
      void data.step(-1);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="flex h-full min-h-0 flex-col text-xs" data-testid="dataset-panel" tabindex="0" role="region" aria-label="Dataset" {onkeydown}>
  {#if view}
    <!-- The samples at the left, what the workflow is to do with them and what it found at the right. -->
    <div class="flex min-h-0 flex-1">
    <div class="@container flex min-w-0 flex-1 flex-col">
    <div class="flex shrink-0 flex-wrap items-center gap-1 px-2 pb-1.5">
      <span class="mr-1 min-w-0 truncate font-semibold" data-testid="dataset-name">{view.dataset.name}</span>
      {#if view.dataset.samples.length > 0}
      <div class="order-last flex w-full items-center gap-1 @2xl:order-none @2xl:w-auto">
      <input class="ov-field w-0 min-w-0 flex-1 @2xl:w-36 @2xl:flex-none" type="search" placeholder="Find sample" value={data.text} oninput={(e) => (data.text = e.currentTarget.value)} aria-label="Filter samples by name" />
      <Select class="w-30 shrink" value={data.expected ?? ''} onchange={(e) => (data.expected = (e.currentTarget.value || null) as Expected | null)} aria-label="Filter by expected">
        <option value="">Any expected</option>
        {#each EXPECTED as e (e)}<option value={e}>{titled(e)}</option>{/each}
      </Select>
      {#if data.tags.length > 0}
        <Select class="w-28" value={data.tag ?? ''} onchange={(e) => (data.tag = e.currentTarget.value || null)} aria-label="Filter by tag">
          <option value="">Any tag</option>
          {#each data.tags as tag (tag)}<option value={tag}>{tag}</option>{/each}
        </Select>
      {/if}
      {#if data.results.size > 0 || data.said !== null}
        <Select class="w-30 shrink" value={data.said ?? ''} onchange={(e) => (data.said = (e.currentTarget.value || null) as typeof data.said)} aria-label="Filter by batch result" data-testid="dataset-said">
          <option value="">Any result</option>
          <option value="wrong">Not as expected</option>
          <option value="invalid">Invalid</option>
          <option value="accepted">Accepted</option>
          <option value="rejected">Rejected</option>
        </Select>
      {/if}
      </div>
      {/if}
      <span class="text-muted-foreground" data-testid="dataset-count">{data.samples.length === view.dataset.samples.length ? `${data.samples.length} samples` : `${data.samples.length} of ${view.dataset.samples.length} samples`}</span>
      {#if view.check.missing.length + view.check.changed.length > 0}
        <span class="text-destructive" data-testid="dataset-file-check">{view.check.missing.length} missing, {view.check.changed.length} changed since import</span>
      {/if}
      <span class="ml-auto flex items-center gap-0.5">
        {#if view.dataset.samples.length > 0}
        <Button variant="ghost" size="icon-sm" onclick={() => data.step(-1)} title="Previous sample (Up)" aria-label="Previous sample"><ChevronLeft /></Button>
        <Button variant="ghost" size="icon-sm" onclick={() => data.step(1)} title="Next sample (Down)" aria-label="Next sample"><ChevronRight /></Button>
        {/if}
        <Button variant="ghost" size={view.dataset.samples.length > 0 ? 'icon-sm' : 'xs'} onclick={() => data.importFolder()} title="Import a folder of images…" aria-label="Import folder" data-testid="dataset-import"><FolderPlus />{#if view.dataset.samples.length === 0}Import folder…{/if}</Button>
        <Button variant="ghost" size={view.dataset.samples.length > 0 ? 'icon-sm' : 'xs'} onclick={() => data.importFiles()} title="Import image files…" aria-label="Import files" data-testid="dataset-import-files"><ImagePlus />{#if view.dataset.samples.length === 0}Import files…{/if}</Button>
        <More testid="dataset-more" label="More dataset actions">
          <button onclick={() => data.create()} data-testid="dataset-new">New dataset…</button>
          <button onclick={() => data.open()} data-testid="dataset-open">Open dataset…</button>
          <button onclick={() => data.close()} aria-label="Close the dataset">Close dataset</button>
        </More>
      </span>
    </div>
    <div class="min-h-0 flex-1 overflow-auto" bind:this={list} bind:clientHeight={high} onscroll={(e) => (top = e.currentTarget.scrollTop)}>
      {#if view.dataset.samples.length === 0}
        <p class="ov-text p-3 text-center text-muted-foreground">No samples yet. Import a folder or image files.</p>
      {:else}
      <table class="w-full" aria-rowcount={data.samples.length + 1}>
        <thead class="sticky top-0 z-10 bg-panel text-left text-[11px] text-muted-foreground">
          <tr>
            <th class="w-12 px-1 font-normal"></th>
            <th class="px-2 font-normal">Sample</th>
            <th class="px-2 font-normal" title="Expected classification">Expected</th>
            <th class="px-2 font-normal">Tags</th>
            <th class="px-2 font-normal" title="Result of the last batch">Result</th>
            <th class="px-2 font-normal"></th>
          </tr>
        </thead>
        <tbody>
          {#if first > 0}<tr aria-hidden="true" style:height="{first * LINE}px"></tr>{/if}
          {#each data.samples.slice(first, last) as sample, i (sample.id)}
            {@const result = data.results.get(sample.id)}
            <tr class="border-b" class:line={part} style:height={part ? `${LINE}px` : undefined} aria-rowindex={first + i + 2} class:bg-accent={data.selected === sample.id} data-testid="sample-{sample.id}">
              <td class="px-1 py-0.5" onpointerdown={(event) => take(event, sample)}>
                <SampleThumbnail {model} sample={sample.id} version={`${sample.path}:${sample.checksum ?? ''}:${data.changed.has(sample.id)}`} />
              </td>
              <td class="px-2">
                <button
                  class="text-left hover:underline"
                  title={view.files[sample.id]}
                  onpointerdown={(event) => take(event, sample)}
                  onclick={(event) => (event.detail > 0 && carry.moved ? undefined : data.select(sample.id))}
                  aria-label="Show sample {sample.name}"
                >
                  {sample.name}
                </button>
                <span class="font-mono text-[11px] text-muted-foreground">{sample.id}</span>
                {#if data.missing.has(sample.id)}<span class="text-destructive">missing</span>{/if}
                {#if data.changed.has(sample.id)}<span class="text-warning">changed</span>{/if}
              </td>
              <td class="px-2">
                <Select
                  class="w-28"
                  value={sample.expected ?? 'unknown'}
                  onchange={(e) => data.setExpected(sample.id, e.currentTarget.value as Expected)}
                  aria-label="Expected for {sample.name}"
                >
                  {#each EXPECTED as e (e)}<option value={e}>{titled(e)}</option>{/each}
                </Select>
                {#if data.outcomes.length > 0}
                  <Select
                    class="w-28"
                    value={sample.expected_outcome ?? ''}
                    onchange={(e) => data.setExpectedOutcome(sample.id, e.currentTarget.value || null)}
                    aria-label="Expected outcome for {sample.name}"
                    data-testid="expected-outcome-{sample.id}"
                  >
                    <option value="">—</option>
                    {#each data.outcomes as o (o.id)}<option value={o.id}>{o.name}</option>{/each}
                  </Select>
                {/if}
              </td>
              <td class="px-2">
                {#each sample.tags ?? [] as tag (tag)}
                  <button class="mr-1 inline-flex h-5 items-center gap-0.5 rounded-md bg-muted px-1.5 hover:bg-accent" title="Remove tag {tag}" onclick={() => data.toggleTag(sample, tag)}>{tag}<X class="size-3 text-muted-foreground" /></button>
                {/each}
                {#if data.selected === sample.id}
                  <input
                    class="ov-field w-24"
                    placeholder="Add tag"
                    bind:value={newTag}
                    onkeydown={(e) => {
                      if (e.key === 'Enter' && newTag.trim()) {
                        void data.toggleTag(sample, newTag.trim());
                        newTag = '';
                      }
                    }}
                    aria-label="Add a tag to {sample.name}"
                  />
                {/if}
              </td>
              <td class="px-2" data-testid="outcome-{sample.id}">
                {#if result}
                  {#if result.classification}
                    {@const o = outcomeOf(result.classification)}
                    <span class="font-semibold" style:color={o.color} title={o.description}>{o.name}</span>
                  {:else}
                    <span class={OUTCOME_CLASS[result.outcome]} title={result.reason ?? ''}>{result.outcome}</span>
                  {/if}
                  {#if result.agrees === false}<span class="text-destructive" title="The verdict disagrees with the expected classification">≠ expected</span>{/if}
                  {#if result.reason}<span class="text-muted-foreground">{result.reason}</span>{/if}
                {/if}
              </td>
              <td class="px-2 text-right">
                <Button variant="ghost" size="icon-sm" onclick={() => data.remove([sample.id])} title="Remove from the dataset. The file is kept." aria-label="Remove sample {sample.name}"><X /></Button>
              </td>
            </tr>
          {:else}
            <tr><td class="p-3 text-muted-foreground" colspan="6">No matching samples.</td></tr>
          {/each}
          {#if last < data.samples.length}<tr aria-hidden="true" style:height="{(data.samples.length - last) * LINE}px"></tr>{/if}
        </tbody>
      </table>
      {/if}
    </div>
    </div>
    <aside class="m-1 mt-0 w-[min(16rem,42%)] shrink-0 overflow-y-auto rounded-lg bg-field p-2" aria-label="Batch run" data-testid="batch">
      <div class="flex items-center gap-2 pb-1">
        <h3 class="flex-1 font-semibold">Batch run</h3>
        {#if data.batchRunning}
          <span class="text-muted-foreground tabular-nums" data-testid="batch-progress">{data.progress?.results.length ?? 0} of {data.progress?.total ?? 0}</span>
          <Button variant="outline" size="xs" disabled={data.stopping} title={data.stopping ? 'Stopping after the current computation' : undefined} onclick={() => data.cancelBatch()} data-testid="batch-cancel">{data.stopping ? 'Stopping…' : 'Cancel'}</Button>
        {:else}
          <Button size="xs" disabled={missing !== null} title={missing ?? 'Run the workflow on the listed samples'} onclick={() => data.runBatch()} data-testid="batch-run">{data.samples.length === 0 ? 'Run' : `Run ${data.samples.length} sample${data.samples.length === 1 ? '' : 's'}`}</Button>
        {/if}
      </div>
      {#if data.batchRunning}<progress class="mb-1 block h-1 w-full" max={data.progress?.total || 1} value={data.progress?.results.length ?? 0} aria-label="Samples finished"></progress>
      {:else if missing}<p class="ov-text pb-1 text-warning" data-testid="batch-missing">{missing}</p>{/if}

      {#if data.results.size > 0}
        {@const all = data.results.size}
        <div class="mb-1 flex h-1.5 gap-px overflow-hidden rounded-full" aria-hidden="true">
          {#each shares as s (s.id)}{#if s.n > 0}<span class={s.look} style:background={s.color} style:width="{(100 * s.n) / all}%"></span>{/if}{/each}
        </div>
        <div class="flex flex-wrap gap-x-3 pb-1" data-testid="batch-counts">
          {#if counts.classified > 0}
            {#each [...counts.byOutcome] as [id, n] (id)}
              {@const o = outcomeOf(id)}
              <span class="flex items-center gap-1" title={o.description} data-testid="batch-count-{id}"><i class="size-2 rounded-full bg-muted-foreground" style:background={o.color}></i>{n} {o.name}</span>
            {/each}
          {/if}
          {#if counts.accepted + counts.rejected > 0 || counts.classified === 0}
            <span class={OUTCOME_CLASS.accepted}>{counts.accepted} accepted</span>
            <span class={counts.rejected > 0 ? OUTCOME_CLASS.rejected : 'text-muted-foreground'}>{counts.rejected} rejected</span>
          {/if}
          <span class={counts.invalid > 0 ? OUTCOME_CLASS.invalid : 'text-muted-foreground'}>{counts.invalid} invalid</span>
          {#if counts.cancelled > 0}<span class={OUTCOME_CLASS.cancelled}>{counts.cancelled} cancelled</span>{/if}
          {#if disagreements > 0}<button class="text-destructive underline decoration-dotted underline-offset-2" aria-pressed={data.said === 'wrong'} title="Show only these samples" onclick={() => (data.said = data.said === 'wrong' ? null : 'wrong')} data-testid="batch-wrong">{disagreements} disagree with expected</button>{/if}
        </div>
        {#each byExpected as row (row.expected)}
          <p class="ov-text text-muted-foreground" data-testid="batch-expected-{row.expected}">Expected {row.expected}: {#each row.cells as cell, i (cell.id)}{i > 0 ? ', ' : ''}<span class="text-foreground" title={cell.description}>{cell.n} {cell.name}</span>{/each}</p>
        {/each}
      {/if}

      <div class="mt-1 flex flex-col gap-0.5">
        <label class="ov-row" title="The workflow input that receives the file of each sample">
          <span>Image input</span>
          <Select class="w-full" value={data.target ?? ''} onchange={(e) => (data.input = e.currentTarget.value || null)} data-testid="dataset-input">
            {#if !data.target}<option value="">Select…</option>{/if}
            {#each data.stringInputs as id (id)}<option value={id}>{id}</option>{/each}
          </Select>
        </label>
        <label class="ov-row" title="The Boolean output that accepts (true) or rejects (false) a part">
          <span>Verdict</span>
          <Select class="w-full" value={data.verdictOutput ?? ''} onchange={(e) => (data.verdict = e.currentTarget.value || null)} data-testid="dataset-verdict">
            {#if !data.verdictOutput}<option value="">Select…</option>{/if}
            {#each data.boolOutputs as id (id)}<option value={id}>{id}</option>{/each}
          </Select>
        </label>
        {#if data.stringOutputs.length > 0}
          <label class="ov-row" title="The output that names the outcome of each part, one of the outcomes of the dataset">
            <span>Outcome</span>
            <Select class="w-full" value={data.outcomeOutput ?? ''} onchange={(e) => (data.outcome = e.currentTarget.value)} data-testid="dataset-outcome">
              <option value="">From the verdict</option>
              {#each data.stringOutputs as id (id)}<option value={id}>{id}</option>{/each}
            </Select>
          </label>
        {/if}
      </div>
    </aside>
    </div>
  {:else}
    <div class="ov-text flex flex-1 flex-col items-center justify-center gap-2 p-3 text-center">
      <p class="font-semibold">No dataset open</p>
      <p class="max-w-md text-muted-foreground">A dataset lists images to step through in the editor, and to run the workflow on as a batch.</p>
      <div class="flex gap-1">
        <Button size="xs" onclick={() => data.create()} data-testid="dataset-new">New dataset…</Button>
        <Button variant="outline" size="xs" onclick={() => data.open()} data-testid="dataset-open">Open dataset…</Button>
      </div>
    </div>
  {/if}
</div>

<style>
  /* One height for all of them: what is too long is cut. */
  .line td {
    max-width: 22rem;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
