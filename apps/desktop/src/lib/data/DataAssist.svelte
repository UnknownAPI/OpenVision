<script lang="ts">
  // Proposals: what workflows and models find in the samples. They are
  // looked at before they are stored, and are never known to be right
  // until a person says so. Built as the samples are: the filter above says
  // what they are made for, the list at the left the ways to make or review
  // them, the middle what a preview found, the side the settings of the way
  // chosen.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Carrier } from '$lib/bindings/data/Carrier';
  import type { Existing } from '$lib/bindings/data/Existing';
  import type { PropagateRequest } from '$lib/bindings/data/PropagateRequest';
  import type { ProposeRequest } from '$lib/bindings/data/ProposeRequest';
  import type { Query } from '$lib/bindings/data/Query';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { Source } from '$lib/bindings/data/Source';
  import type { WorkflowUse } from '$lib/bindings/data/WorkflowUse';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { Section } from '$lib/components/ui/section';
  import DataFilter from './DataFilter.svelte';
  import SampleChoice from './SampleChoice.svelte';
  import { words } from './show';
  import WorkflowForm from './WorkflowForm.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const WAYS = [
    { id: 'generate', title: 'Generate with a workflow' },
    { id: 'propagate', title: 'Propagate from a sample' },
    { id: 'review', title: 'Review in bulk' },
  ] as const;
  type Way = (typeof WAYS)[number]['id'];
  let way = $state<Way>('generate');
  const classes = $derived(data.overview!.header.schema.classes);
  const choice = $derived(data.proposing);

  /** What the filter finds, or what is selected of it. */
  const where = $derived.by((): Query => {
    if (data.selectedCount === 0 || data.allSelected) return data.query;
    return { condition: { is: 'listed', samples: [...data.selected] } };
  });
  const count = $derived(data.selectedCount || data.total);
  const which = $derived(`${count} ${data.selectedCount > 0 ? 'selected ' : ''}sample${count === 1 ? '' : 's'}`);
  const held = $derived(!data.draft || data.busy !== null);
  /** The one thing that is missing before proposals can be looked at. */
  const missing = $derived(!data.draft ? 'A frozen version cannot be changed' : !choice.use ? '' : choice.rules.length === 0 ? 'Map at least one output to a target' : !choice.ready ? 'Assign all required inputs' : '');

  let existing = $state<Existing>('replace_same');
  const found = $derived(data.reports.proposal?.found ?? null);
  // What is stored is what was shown, also when the form or the filter changed since.
  function propose(): void {
    if (!choice.use) return;
    const request: Loose<ProposeRequest> = { query: where as Loose<Query>, rules: choice.rules as Loose<ProposeRequest['rules']>, existing };
    const workflow = choice.use as Loose<WorkflowUse>;
    const go = async (apply: boolean): Promise<void> => {
      const made = await data.long(apply ? 'Storing proposals' : 'Previewing proposals', { op: 'propose', workflow, request, apply });
      if (made) data.report('proposal', { proposal: made.proposal, stored: apply, again: () => go(true) });
      if (made && apply) await data.refresh();
    };
    void go(false);
  }

  let from = $state('');
  let by = $state<'matrix' | 'workflow'>('matrix');
  let dx = $state(0);
  let dy = $state(0);
  let output = $state('');
  let inverse = $state(false);
  function propagate(): void {
    const carrier: Loose<Carrier> = by === 'matrix' ? { by, matrix: [1, 0, dx, 0, 1, dy, 0, 0, 1] } : { by, output, inverse };
    const request: Loose<PropagateRequest> = { from: from.trim(), annotations: [], to: where as Loose<Query>, carrier };
    const workflow = by === 'workflow' && choice.use ? { workflow: choice.use as Loose<WorkflowUse> } : {};
    const go = async (apply: boolean): Promise<void> => {
      const made = await data.long(apply ? 'Storing proposals' : 'Previewing proposals', { op: 'propagate', request, apply, ...workflow });
      if (made) data.report('proposal', { proposal: made.proposal, stored: apply, again: () => go(true) });
      if (made && apply) await data.refresh();
    };
    void go(false);
  }

  let cls = $state('');
  let source = $state('');
  let least = $state<number | null>(null);
  let most = $state<number | null>(null);
  async function review(state: ReviewState): Promise<void> {
    const done = await data.edit({
      edit: 'review_proposals',
      samples: data.selectedCount > 0 ? data.selection : { query: data.query },
      state,
      ...(cls ? { class: cls } : {}),
      ...(source ? { source: source as Source } : {}),
      ...(least === null ? {} : { minimum_score: least }),
      ...(most === null ? {} : { maximum_score: most }),
    });
    if (done) data.notice = `${done.summary}: ${done.annotations.length} annotations.`;
  }
  function look(samples: string[]): void {
    void data.lead(samples);
  }
</script>

{#snippet existingRow()}
  <label class="ov-row"><span>Existing proposals</span>
    <Select bind:value={existing}>
      <option value="replace_same">Replace proposals of this workflow</option>
      <option value="keep">Keep all</option>
      <option value="only_unannotated">Skip annotated samples</option>
    </Select>
  </label>
{/snippet}

<div class="flex h-full min-h-0 flex-col" data-testid="data-assist">
  <!-- What the proposals are made for: the filter of the samples, and the selection in it. -->
  <div class="flex min-h-9 shrink-0 items-center gap-1.5 px-3 pb-1.5" data-testid="assist-filter">
    <DataFilter {data} />
    <span class="shrink-0 text-muted-foreground" data-testid="assist-scope" title="A proposal is not ground truth until a person accepts it.">
      For {which}{data.selectedCount > 0 ? '' : data.asked.length > 0 ? ' matching the filter' : ', the entire dataset'}
    </span>
  </div>
  <div class="flex min-h-0 flex-1 border-t">
    <nav class="ov-side w-52 pt-2" aria-label="Ways to propose">
      <ul>
        {#each WAYS as w (w.id)}
          {@const now = w.id === 'generate' ? (choice.use ? (choice.face?.name ?? 'Workflow chosen') : 'No workflow') : w.id === 'propagate' ? (from ? from : 'No source sample') : 'Accept or reject many'}
          <li data-chosen={way === w.id}>
            <button class="flex min-w-0 flex-1 flex-col px-2.5 py-1.5 text-left" aria-current={way === w.id} onclick={() => (way = w.id)} data-testid="assist-way-{w.id}">
              <span class:font-medium={way === w.id}>{w.title}</span>
              <span class="truncate text-[11px] text-muted-foreground">{now}</span>
            </button>
          </li>
        {/each}
      </ul>
    </nav>
    <!-- What was found: the one thing looked at. -->
    <div class="flex min-w-0 flex-1 flex-col gap-3 overflow-y-auto p-4" data-testid="assist-found-list">
      {#if found}
        {@const p = found.proposal}
        <div class="flex flex-col gap-2" data-testid="proposal" data-stored={found.stored}>
          <div class="flex items-center gap-2">
            <h3 class="font-semibold">{found.stored ? 'Proposals created' : 'Preview'}</h3>
            {#if !found.stored}<span class="text-muted-foreground">Not stored</span>{/if}
            {#if !found.stored}
              <Button class="ml-auto" size="xs" disabled={p.annotations + p.values === 0 || data.busy !== null} onclick={() => found?.again()} data-testid="propose-store">Create proposals</Button>
            {/if}
          </div>
          <p data-testid="proposal-counts">
            {p.annotations} annotations{p.values > 0 ? ` and ${p.values} values` : ''} on {p.with_proposals} of {p.samples} samples{p.replaced > 0 ? `, replacing ${p.replaced} earlier proposals` : ''}.
          </p>
          {#if p.left_out > 0}<p class="text-muted-foreground">{p.left_out} results excluded by the output mapping.</p>{/if}
          {#if p.locked > 0}<p class="text-muted-foreground">{p.locked} samples in locked partitions were not changed.</p>{/if}
          {#if p.annotated > 0}<p class="text-muted-foreground">{p.annotated} annotated samples were skipped.</p>{/if}
          {#each Object.entries(p.problem_counts) as [code, n] (code)}<p class="text-destructive">{words(code)}: {n} samples</p>{/each}
          {#if p.problems.length > 0}
            <ul class="max-h-80 overflow-y-auto rounded-md bg-field p-1.5" aria-label="Samples with problems">
              {#each p.problems as q, i (i)}
                <li class="ov-text"><button class="font-mono underline" onclick={() => look([q.sample])}>{q.sample}</button> {q.message}</li>
              {/each}
            </ul>
          {/if}
        </div>
      {:else}
        <p class="ov-text max-w-md text-muted-foreground" data-testid="assist-empty">
          {way === 'review' ? 'Choose which proposals to accept or reject at the right; each choice is one undo step.' : 'Set up a way to propose at the right and preview it: what it would store is shown here before anything is stored.'}
          A proposal is not ground truth until a person accepts it.
        </p>
      {/if}
    </div>
    <!-- The settings of the way chosen. -->
    <aside class="flex w-80 shrink-0 flex-col gap-3 overflow-y-auto border-l p-3" aria-label="Settings">
      {#if way === 'generate'}
        <Section title="Generate proposals with a workflow" testid="assist-generate">
          <WorkflowForm {data} {choice} {types} />
          {#if choice.use}{@render existingRow()}{/if}
          <div class="mt-1 flex items-center gap-2">
            <Button size="xs" disabled={held || !choice.use || missing !== ''} onclick={propose} data-testid="propose-try">Preview proposals</Button>
            {#if missing}<span class="text-muted-foreground">{missing}</span>{/if}
          </div>
        </Section>
      {:else if way === 'propagate'}
        <Section title="Propagate annotations from a sample" testid="assist-propagate" note="For images of the same scene, shifted or rotated. Confirmed annotations of the source sample become proposals on the others.">
          <div class="ov-row"><span>Source sample</span><SampleChoice {data} class="w-full" bind:value={from} label="Source sample" testid="propagate-from" /></div>
          <label class="ov-row"><span>Alignment</span>
            <Select bind:value={by}>
              <option value="matrix">Known offset</option>
              <option value="workflow">Registration by a workflow</option>
            </Select>
          </label>
          {#if by === 'matrix'}
            <div class="ov-row"><span>Offset</span>
              <div class="flex items-center gap-2">
                <span class="text-muted-foreground">X</span><NumberField class="w-20" bind:value={dx} unit="px" label="Offset X" />
                <span class="text-muted-foreground">Y</span><NumberField class="w-20" bind:value={dy} unit="px" label="Offset Y" />
              </div>
            </div>
          {:else if !choice.use}
            <p class="text-muted-foreground">Choose the registration workflow under <button class="underline" onclick={() => (way = 'generate')}>Generate with a workflow</button>.</p>
          {:else}
            <label class="ov-row"><span>Transform output</span>
              <Select bind:value={output}>
                <option value="">Not selected</option>
                {#each choice.face?.outputs ?? [] as o (o.id)}<option value={o.id}>{o.id}</option>{/each}
              </Select>
            </label>
            <label class="ov-row"><span>Direction</span>
              <Select value={inverse ? 'back' : 'on'} onchange={(e) => (inverse = e.currentTarget.value === 'back')}>
                <option value="on">Source image to target image</option>
                <option value="back">Target image to source image</option>
              </Select>
            </label>
          {/if}
          <Button
            class="mt-1 self-start"
            size="xs"
            disabled={from.trim() === '' || (by === 'workflow' && (!choice.ready || output === '')) || held}
            onclick={propagate}
            data-testid="propagate-try">Preview proposals</Button
          >
        </Section>
      {:else}
        <Section title="Review proposals in bulk" testid="review-many" note="Changes only proposals that are not reviewed yet, as one undo step.">
          <label class="ov-row"><span>Class</span>
            <Select bind:value={cls} aria-label="Class">
              <option value="">All classes</option>
              {#each classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </Select>
          </label>
          <label class="ov-row"><span>Source</span>
            <Select bind:value={source} aria-label="Source">
              <option value="">All sources</option>
              <option value="classical">Classical workflow</option>
              <option value="model">Model</option>
              <option value="propagation">Propagation</option>
              <option value="import">Import</option>
            </Select>
          </label>
          <div class="ov-row"><span>Score</span>
            <div class="flex items-center gap-1.5">
              <NumberField class="w-20" optional bind:value={least} placeholder="Minimum" label="Minimum score" />
              <span class="text-muted-foreground">to</span>
              <NumberField class="w-20" optional bind:value={most} placeholder="Maximum" label="Maximum score" />
            </div>
          </div>
          <div class="mt-1 flex flex-wrap gap-2">
            <Button size="xs" disabled={!data.draft} onclick={() => review('accepted')} data-testid="review-many-accept">Accept matching</Button>
            <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => review('rejected')}>Reject matching</Button>
            <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => review('awaiting_review')}>Mark for review</Button>
          </div>
        </Section>
      {/if}
    </aside>
  </div>
</div>
