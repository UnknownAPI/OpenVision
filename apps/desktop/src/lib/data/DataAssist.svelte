<script lang="ts">
  // Proposals: what workflows and models find in the samples. They are
  // looked at before they are stored, and are never known to be right
  // until a person says so.
  import type { Carrier } from '$lib/bindings/data/Carrier';
  import type { Existing } from '$lib/bindings/data/Existing';
  import type { PropagateRequest } from '$lib/bindings/data/PropagateRequest';
  import type { Proposal } from '$lib/bindings/data/Proposal';
  import type { ProposeRequest } from '$lib/bindings/data/ProposeRequest';
  import type { Query } from '$lib/bindings/data/Query';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { Source } from '$lib/bindings/data/Source';
  import type { WorkflowUse } from '$lib/bindings/data/WorkflowUse';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { words } from './show';
  import WorkflowForm from './WorkflowForm.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const classes = $derived(data.overview!.header.schema.classes);
  const choice = $derived(data.proposing);

  /** What the filter finds, or what is selected of it. */
  const where = $derived.by((): Query => {
    if (data.selectedCount === 0 || data.allSelected) return data.query;
    return { condition: { is: 'listed', samples: [...data.selected] } };
  });
  const count = $derived(data.selectedCount || data.total);
  const which = $derived(`${count} samples ${data.selectedCount > 0 ? 'selected' : 'the filter finds'}`);

  let existing = $state<Existing>('replace_same');
  let found = $state.raw<{ proposal: Proposal; stored: boolean; again: () => Promise<void> } | null>(null);
  // What is stored is what was shown, also when the form or the filter changed since.
  function propose(): void {
    if (!choice.use) return;
    const request: Loose<ProposeRequest> = { query: where as Loose<Query>, rules: choice.rules as Loose<ProposeRequest['rules']>, existing };
    const workflow = choice.use as Loose<WorkflowUse>;
    const go = async (apply: boolean): Promise<void> => {
      const made = await data.long(apply ? 'Storing proposals' : 'Looking', { op: 'propose', workflow, request, apply });
      if (made) found = { proposal: made.proposal, stored: apply, again: () => go(true) };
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
      const made = await data.long(apply ? 'Storing proposals' : 'Carrying over', { op: 'propagate', request, apply, ...workflow });
      if (made) found = { proposal: made.proposal, stored: apply, again: () => go(true) };
      if (made && apply) await data.refresh();
    };
    void go(false);
  }

  let cls = $state('');
  let source = $state('');
  let least = $state('');
  let most = $state('');
  const limit = (t: string) => (t.trim() === '' || !Number.isFinite(Number(t)) ? undefined : Number(t));
  async function review(state: ReviewState): Promise<void> {
    const [minimum_score, maximum_score] = [limit(least), limit(most)];
    const done = await data.edit({
      edit: 'review_proposals',
      samples: data.selectedCount > 0 ? data.selection : { query: data.query },
      state,
      ...(cls ? { class: cls } : {}),
      ...(source ? { source: source as Source } : {}),
      ...(minimum_score === undefined ? {} : { minimum_score }),
      ...(maximum_score === undefined ? {} : { maximum_score }),
    });
    if (done) data.notice = `${done.summary}: ${done.annotations.length} annotations.`;
  }
  function look(samples: string[]): void {
    void data.filter([{ is: 'listed', samples }]);
    data.tab = 'samples';
  }
</script>

<div class="grid h-full content-start gap-4 overflow-y-auto p-4 lg:grid-cols-2" data-testid="data-assist">
  <section class="flex flex-col gap-2 border p-3 rounded-lg">
    <h2 class="font-semibold">Let a workflow propose</h2>
    <p class="text-muted-foreground">It runs on the {which}. What it finds is a proposal until a person accepts it.</p>
    <WorkflowForm {data} {choice} {types} />
    <label class="flex items-center gap-2">
      Earlier proposals
      <select class="ov-select" bind:value={existing}>
        <option value="replace_same">replace those of the same workflow</option>
        <option value="keep">keep all</option>
        <option value="only_unannotated">only samples without annotations</option>
      </select>
    </label>
    <Button
      class="self-start"
      size="xs"
      disabled={!choice.ready || choice.rules.length === 0 || !data.draft || data.busy !== null}
      onclick={propose}
      data-testid="propose-try">Try it</Button
    >
  </section>

  <section class="flex flex-col gap-2 border p-3 rounded-lg">
    <h2 class="font-semibold">Carry annotations over to other images</h2>
    <p class="text-muted-foreground">For the same scene moved or turned: the confirmed annotations of one sample become proposals on the {which}.</p>
    <label class="flex items-center gap-2">From sample <input class="ov-select w-32 font-mono" bind:value={from} placeholder={data.annotate.id ?? 's000001'} data-testid="propagate-from" /></label>
    <label class="flex items-center gap-2">
      Motion
      <select class="ov-select" bind:value={by}>
        <option value="matrix">a known shift</option>
        <option value="workflow">found by the workflow chosen for proposals</option>
      </select>
    </label>
    {#if by === 'matrix'}
      <div class="flex gap-2">
        <label>x <input type="number" class="ov-select w-20" bind:value={dx} /></label>
        <label>y <input type="number" class="ov-select w-20" bind:value={dy} /></label> pixels
      </div>
    {:else}
      <label class="flex items-center gap-2">
        Output with the transform
        <select class="ov-select" bind:value={output}>
          <option value="">…</option>
          {#each choice.face?.outputs ?? [] as o (o.id)}<option value={o.id}>{o.id}</option>{/each}
        </select>
      </label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={inverse} />it leads from the other image back to this one</label>
    {/if}
    <Button
      class="self-start"
      size="xs"
      disabled={from.trim() === '' || (by === 'workflow' && (!choice.ready || output === '')) || !data.draft || data.busy !== null}
      onclick={propagate}
      data-testid="propagate-try">Try it</Button
    >
  </section>

  {#if found}
    {@const p = found.proposal}
    <section class="flex flex-col gap-2 border p-3 rounded-lg" data-testid="proposal" data-stored={found.stored}>
      <h2 class="font-semibold">{found.stored ? 'Stored' : 'It would make'}</h2>
      <p data-testid="proposal-counts">
        {p.annotations} annotations{p.values > 0 ? ` and ${p.values} values` : ''} on {p.with_proposals} of {p.samples} samples{p.replaced > 0 ? `, in place of ${p.replaced} earlier proposals` : ''}.
      </p>
      {#if p.left_out > 0}<p>{p.left_out} results were left out by the rules.</p>{/if}
      {#if p.locked > 0}<p>{p.locked} samples are in locked partitions and stay as they are.</p>{/if}
      {#if p.annotated > 0}<p>{p.annotated} samples have annotations already and were left alone.</p>{/if}
      {#each Object.entries(p.problem_counts) as [code, n] (code)}<p class="text-destructive">{words(code)}: {n} samples</p>{/each}
      {#if p.problems.length > 0}
        <ul class="max-h-40 overflow-y-auto border p-1 rounded-md">
          {#each p.problems as q, i (i)}
            <li class="ov-text"><button class="font-mono underline" onclick={() => look([q.sample])}>{q.sample}</button> {q.message}</li>
          {/each}
        </ul>
      {/if}
      {#if !found.stored}
        <Button class="self-start" size="xs" disabled={p.annotations + p.values === 0 || data.busy !== null} onclick={() => found?.again()} data-testid="propose-store">Store them as proposals</Button>
      {/if}
    </section>
  {/if}

  <section class="flex flex-col gap-2 border p-3 rounded-lg" data-testid="review-many">
    <h2 class="font-semibold">Review many proposals</h2>
    <p class="text-muted-foreground">Only of the {which}, and only those not reviewed yet. One step to undo.</p>
    <div class="flex flex-wrap gap-2">
      <select class="ov-select" bind:value={cls} aria-label="Class">
        <option value="">any class</option>
        {#each classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
      </select>
      <select class="ov-select" bind:value={source} aria-label="Source">
        <option value="">any source</option>
        {#each ['classical', 'model', 'propagation', 'import'] as s (s)}<option value={s}>{s}</option>{/each}
      </select>
      <input class="ov-select w-20" bind:value={least} placeholder="score from" aria-label="Least score" />
      <input class="ov-select w-20" bind:value={most} placeholder="to" aria-label="Greatest score" />
    </div>
    <div class="flex gap-2">
      <Button size="xs" disabled={!data.draft} onclick={() => review('accepted')} data-testid="review-many-accept">Accept</Button>
      <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => review('rejected')}>Reject</Button>
      <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => review('awaiting_review')}>Put up for review</Button>
    </div>
  </section>
</div>
