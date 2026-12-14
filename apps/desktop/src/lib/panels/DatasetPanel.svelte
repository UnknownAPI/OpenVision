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
  import X from '@lucide/svelte/icons/x';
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
  <div class="flex flex-wrap items-center gap-1 border-b px-2 py-1">
    {#if view}
      <span class="font-semibold" data-testid="dataset-name">{view.dataset.name}</span>
      <span class="text-muted-foreground">{view.dataset.samples.length} samples</span>
    {:else}
      <span class="text-muted-foreground">No dataset open.</span>
    {/if}
    <Button variant="ghost" size="xs" onclick={() => data.create()} data-testid="dataset-new">New…</Button>
    <Button variant="ghost" size="xs" onclick={() => data.open()} data-testid="dataset-open">Open…</Button>
    {#if view}
      <Button variant="ghost" size="xs" onclick={() => data.importFolder()} data-testid="dataset-import">Import folder…</Button>
      <Button variant="ghost" size="xs" onclick={() => data.importFiles()} data-testid="dataset-import-files">Import files…</Button>
      <Button variant="ghost" size="xs" onclick={() => data.close()} aria-label="Close the dataset"><X class="size-3" /></Button>
      <span class="mx-1 h-4 w-px bg-border"></span>
      <label class="flex items-center gap-1" title="The workflow input that receives each sample's file">
        input
        <Select
          class="rounded bg-field px-1"
          value={data.target ?? ''}
          onchange={(e) => (data.input = e.currentTarget.value || null)}
          data-testid="dataset-input"
        >
          {#if !data.target}<option value="">—</option>{/if}
          {#each data.stringInputs as id (id)}<option value={id}>{id}</option>{/each}
        </Select>
      </label>
      <label class="flex items-center gap-1" title="The boolean output that accepts (true) or rejects (false) a part">
        verdict
        <Select
          class="rounded bg-field px-1"
          value={data.verdictOutput ?? ''}
          onchange={(e) => (data.verdict = e.currentTarget.value || null)}
          data-testid="dataset-verdict"
        >
          {#if !data.verdictOutput}<option value="">—</option>{/if}
          {#each data.boolOutputs as id (id)}<option value={id}>{id}</option>{/each}
        </Select>
      </label>
      <label class="flex items-center gap-1" title="A string output naming each part's outcome (good, to clean, unknown …), one of the dataset's outcomes; none: classify by the verdict">
        outcome
        <Select
          class="rounded bg-field px-1"
          value={data.outcomeOutput ?? ''}
          onchange={(e) => (data.outcome = e.currentTarget.value)}
          data-testid="dataset-outcome"
        >
          <option value="">— (verdict)</option>
          {#each data.stringOutputs as id (id)}<option value={id}>{id}</option>{/each}
        </Select>
      </label>
      {#if data.batchRunning}
        <Button variant="ghost" size="xs" disabled={data.stopping} title={data.stopping ? 'Stopping after the current computation' : undefined} onclick={() => data.cancelBatch()} data-testid="batch-cancel">{data.stopping ? 'Stopping…' : 'Cancel batch'}</Button>
        <span class="text-muted-foreground" data-testid="batch-progress">{data.progress?.results.length ?? 0} of {data.progress?.total ?? 0}</span>
      {:else}
        <Button
          variant="ghost"
          size="xs"
          disabled={!data.target || (!data.verdictOutput && !data.outcomeOutput) || data.samples.length === 0 || !model.doc?.valid}
          title={!data.target ? 'The workflow has no string input for the image path' : !data.verdictOutput && !data.outcomeOutput ? 'Choose the boolean output that is the verdict, or an outcome output' : 'Run the workflow over the listed samples'}
          onclick={() => data.runBatch()}
          data-testid="batch-run">Run batch</Button
        >
      {/if}
      {#if data.results.size > 0}
        <span data-testid="batch-counts">
          {#if counts.classified > 0}
            {#each [...counts.byOutcome] as [id, n] (id)}
              {@const o = outcomeOf(id)}
              <span style:color={o.color} title={o.description} data-testid="batch-count-{id}">{n} {o.name}</span> ·
            {/each}
          {/if}
          {#if counts.accepted + counts.rejected > 0 || counts.classified === 0}
            <span class={OUTCOME_CLASS.accepted}>{counts.accepted} accepted</span> ·
            <span class={OUTCOME_CLASS.rejected}>{counts.rejected} rejected</span> ·
          {/if}
          <span class={OUTCOME_CLASS.invalid}>{counts.invalid} invalid</span>
          {#if counts.cancelled > 0}· <span class={OUTCOME_CLASS.cancelled}>{counts.cancelled} cancelled</span>{/if}
          {#if disagreements > 0}· <button class="text-destructive underline decoration-dotted underline-offset-2" aria-pressed={data.said === 'wrong'} title="Show only these samples" onclick={() => (data.said = data.said === 'wrong' ? null : 'wrong')} data-testid="batch-wrong">{disagreements} disagree with expected</button>{/if}
        </span>
        {#each byExpected as row (row.expected)}
          <span class="text-muted-foreground" data-testid="batch-expected-{row.expected}"
            >expected {row.expected}:
            {#each row.cells as cell, i (cell.id)}{i > 0 ? ', ' : ''}<span style:color={cell.color} title={cell.description}>{cell.n} {cell.name}</span>{/each}</span
          >
        {/each}
      {/if}
    {/if}
  </div>

  {#if view}
    <div class="flex items-center gap-1 border-b px-2 py-1">
      <Button variant="ghost" size="xs" onclick={() => data.step(-1)} aria-label="Previous sample"><ChevronLeft class="size-3" /></Button>
      <Button variant="ghost" size="xs" onclick={() => data.step(1)} aria-label="Next sample"><ChevronRight class="size-3" /></Button>
      <input
        class="w-40 rounded bg-field px-1"
        placeholder="Filter by name"
        value={data.text}
        oninput={(e) => (data.text = e.currentTarget.value)}
        aria-label="Filter samples by name"
      />
      <Select class="rounded bg-field px-1" value={data.expected ?? ''} onchange={(e) => (data.expected = (e.currentTarget.value || null) as Expected | null)} aria-label="Filter by expected">
        <option value="">any expected</option>
        {#each EXPECTED as e (e)}<option value={e}>{e}</option>{/each}
      </Select>
      <Select class="rounded bg-field px-1" value={data.tag ?? ''} onchange={(e) => (data.tag = e.currentTarget.value || null)} aria-label="Filter by tag">
        <option value="">any tag</option>
        {#each data.tags as tag (tag)}<option value={tag}>{tag}</option>{/each}
      </Select>
      {#if data.results.size > 0 || data.said !== null}
        <Select class="rounded bg-field px-1" value={data.said ?? ''} onchange={(e) => (data.said = (e.currentTarget.value || null) as typeof data.said)} aria-label="Filter by batch result" data-testid="dataset-said">
          <option value="">any outcome</option>
          <option value="wrong">not as expected</option>
          <option value="invalid">invalid</option>
          <option value="accepted">accepted</option>
          <option value="rejected">rejected</option>
        </Select>
      {/if}
      <span class="text-muted-foreground">{data.samples.length} listed</span>
      {#if view.check.missing.length + view.check.changed.length > 0}
        <span class="text-destructive" data-testid="dataset-file-check">{view.check.missing.length} missing, {view.check.changed.length} changed since import</span>
      {/if}
    </div>
    <div class="min-h-0 flex-1 overflow-auto" bind:this={list} bind:clientHeight={high} onscroll={(e) => (top = e.currentTarget.scrollTop)}>
      <table class="w-full" aria-rowcount={data.samples.length + 1}>
        <thead class="sticky top-0 bg-muted text-left text-[11px] text-muted-foreground">
          <tr>
            <th class="w-12 px-1 font-normal"></th>
            <th class="px-2 font-normal">Sample</th>
            <th class="px-2 font-normal" title="Expected classification">Expected</th>
            <th class="px-2 font-normal">Tags</th>
            <th class="px-2 font-normal" title="Result of the last batch">Outcome</th>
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
                  class="rounded bg-field px-1"
                  value={sample.expected ?? 'unknown'}
                  onchange={(e) => data.setExpected(sample.id, e.currentTarget.value as Expected)}
                  aria-label="Expected for {sample.name}"
                >
                  {#each EXPECTED as e (e)}<option value={e}>{e}</option>{/each}
                </Select>
                {#if data.outcomes.length > 0}
                  <Select
                    class="rounded bg-field px-1"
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
                  <button class="mr-1 rounded bg-muted px-1" title="Remove tag {tag}" onclick={() => data.toggleTag(sample, tag)}>{tag} ×</button>
                {/each}
                {#if data.selected === sample.id}
                  <input
                    class="w-20 rounded bg-field px-1"
                    placeholder="add tag"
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
                <button class="text-muted-foreground hover:text-foreground" onclick={() => data.remove([sample.id])} aria-label="Remove sample {sample.name}">
                  <X class="size-3" />
                </button>
              </td>
            </tr>
          {:else}
            <tr><td class="p-3 text-muted-foreground" colspan="6">{view.dataset.samples.length > 0 ? 'No matching samples.' : 'No samples. Import images to begin.'}</td></tr>
          {/each}
          {#if last < data.samples.length}<tr aria-hidden="true" style:height="{(data.samples.length - last) * LINE}px"></tr>{/if}
        </tbody>
      </table>
    </div>
  {:else}
    <div class="p-3 text-muted-foreground">
      A dataset lists image files to step through and to run the workflow over as a batch. Create one, or open a
      <span class="font-mono">.ovdata.json</span> manifest.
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
