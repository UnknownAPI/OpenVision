<script lang="ts">
  // What suggests labels and shapes, for which samples, and what becomes of
  // many of them at once: one option of it at a time. What a preview found is
  // shown before it is stored, and no suggestion is ground truth before a
  // person accepts it.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import Parameters from './Parameters.svelte';
  import SampleChoice from './SampleChoice.svelte';
  import { withValue, words } from './show';
  import WorkflowForm from './WorkflowForm.svelte';

  export type SuggestPart = 'scope' | 'workflow' | 'inputs' | 'variables' | 'outputs' | 'existing' | 'preview' | 'parameters' | 'many' | 'propagate';
  let { data, types, part }: { data: DataModel; types: TypeMap; part: SuggestPart } = $props();
  const form = $derived(data.forms.suggest);
  const now = $derived(form.set.now);
  const choice = $derived(data.proposing);
  const classes = $derived(data.overview!.header.schema.classes);
  const found = $derived(data.reports.proposal?.found ?? null);
  /** Whatever was chosen that has parameters of its own. */
  const steps = $derived(
    [
      { what: 'Import format', id: data.forms.import.set.now.format, of: data.forms.import.set.now },
      { what: 'Export format', id: data.forms.export.set.now.format, of: data.forms.export.set.now },
      { what: 'Analysis', id: data.forms.check.set.now.analyzer, of: data.forms.check.set.now },
    ].flatMap((s) => {
      const c = data.contributions.find((c) => c.id === s.id);
      return c && c.parameters.length > 0 ? [{ ...s, title: c.title, fields: c.parameters }] : [];
    }),
  );
  function look(samples: string[]): void {
    void data.lead(samples);
  }
</script>

{#snippet go()}
  <div class="mt-1 flex items-center gap-2">
    <Button size="xs" disabled={form.held || form.missing !== ''} onclick={() => form.propose()} data-testid="propose-try">Preview suggestions</Button>
    {#if form.missing}<span class="text-muted-foreground">{form.missing}</span>{/if}
  </div>
{/snippet}

<div class="flex max-w-2xl flex-col gap-1" data-testid="suggest-{part}">
  {#if part === 'scope'}
    <p data-testid="assist-scope">For {form.scope}.</p>
    <p class="ov-text text-muted-foreground">Select several pictures (Ctrl or Shift and a click) to have suggestions for those alone, or filter them. Samples in locked partitions are never changed.</p>
    <div class="flex gap-2 pt-1">
      {#if data.selectedCount > 1}<Button size="xs" variant="outline" onclick={() => data.clearSelection()}>Select none</Button>{/if}
      <Button size="xs" variant="outline" onclick={() => data.shows('filter')}>Filter samples…</Button>
    </div>
  {:else if part === 'workflow'}
    <WorkflowForm {data} {choice} {types} part="pick" />
    <p class="ov-text text-muted-foreground">It runs from its file, as it was last saved. A workflow that uses a model is chosen the same way.</p>
    {#if choice.use}{@render go()}{/if}
  {:else if part === 'inputs' || part === 'variables' || part === 'outputs'}
    <WorkflowForm {data} {choice} {types} {part} />
    {#if !choice.use}<Button size="xs" variant="outline" class="self-start" onclick={() => data.shows('suggest-workflow')}>Choose the workflow…</Button>
    {:else}{@render go()}{/if}
  {:else if part === 'existing'}
    <label class="ov-row"><span>Existing suggestions</span>
      <Select bind:value={now.existing} aria-label="Existing suggestions" data-testid="suggest-existing-choice">
        <option value="replace_same">Replace suggestions of this workflow</option>
        <option value="keep">Keep all</option>
        <option value="only_unannotated">Skip annotated samples</option>
      </Select>
    </label>
    <p class="ov-text text-muted-foreground">Nothing suggested replaces what a person said. Look-alikes only suggest where no label is, and replace their own earlier suggestions.</p>
  {:else if part === 'preview'}
    {#if found}
        {@const p = found.proposal}
        <div class="flex flex-col gap-2" data-testid="proposal" data-stored={found.stored}>
          <div class="flex items-center gap-2">
            <h3 class="ov-heading">{found.stored ? 'Suggestions stored' : 'Preview'}</h3>
            {#if !found.stored}<span class="text-muted-foreground">Not stored</span>{/if}
            {#if !found.stored}
              <Button class="ml-auto" size="xs" disabled={p.annotations + p.values === 0 || data.busy !== null} onclick={() => found.again()} data-testid="propose-store">Store the suggestions</Button>
            {/if}
          </div>
          <p data-testid="proposal-counts">
            {p.annotations} annotations{p.values > 0 ? ` and ${p.values} values` : ''} on {p.with_proposals} of {p.samples} samples{p.replaced > 0 ? `, replacing ${p.replaced} earlier suggestions` : ''}.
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
      <p class="ov-text text-muted-foreground" data-testid="assist-empty">Choose a source with “Suggest labels”. What it would suggest is counted here before anything is stored, with what was left out and why. A suggestion is not ground truth until a person accepts it.</p>
    {/if}
  {:else if part === 'parameters'}
    {#each steps as s (s.what)}
      <h4 class="ov-heading pt-1">{s.what}: {s.title}</h4>
      <Parameters fields={s.fields} values={s.of.parameters} onchange={(id, v) => (s.of.parameters = withValue(s.of.parameters, id, v))} />
    {:else}
      <p class="ov-text text-muted-foreground">Nothing chosen has parameters. An import or export format and an analysis bring their own; those of a workflow are its configuration variables.</p>
    {/each}
  {:else if part === 'propagate'}
    <p class="ov-text pb-1 text-muted-foreground">For images of the same scene, shifted or rotated. Confirmed annotations of the source sample become suggestions on {form.scope}.</p>
          <div class="ov-row"><span>Source sample</span><SampleChoice {data} class="w-full" bind:value={now.from} label="Source sample" testid="propagate-from" /></div>
          <label class="ov-row"><span>Alignment</span>
            <Select bind:value={now.by}>
              <option value="matrix">Known offset</option>
              <option value="workflow">Registration by a workflow</option>
            </Select>
          </label>
          {#if now.by === 'matrix'}
            <div class="ov-row"><span>Offset</span>
              <div class="flex items-center gap-2">
                <span class="text-muted-foreground">X</span><NumberField class="w-20" bind:value={now.dx} unit="px" label="Offset X" />
                <span class="text-muted-foreground">Y</span><NumberField class="w-20" bind:value={now.dy} unit="px" label="Offset Y" />
              </div>
            </div>
          {:else if !choice.use}
            <p class="text-muted-foreground">Choose the registration workflow under <button class="underline" onclick={() => data.shows('suggest-workflow')}>Another workflow as the source</button>.</p>
          {:else}
            <label class="ov-row"><span>Transform output</span>
              <Select bind:value={now.output}>
                <option value="">Not selected</option>
                {#each choice.face?.outputs ?? [] as o (o.id)}<option value={o.id}>{o.id}</option>{/each}
              </Select>
            </label>
            <label class="ov-row"><span>Direction</span>
              <Select value={now.inverse ? 'back' : 'on'} onchange={(e) => (now.inverse = e.currentTarget.value === 'back')}>
                <option value="on">Source image to target image</option>
                <option value="back">Target image to source image</option>
              </Select>
            </label>
          {/if}
          <Button
            class="mt-1 self-start"
            size="xs"
            disabled={now.from.trim() === '' || (now.by === 'workflow' && (!choice.ready || now.output === '')) || form.held}
            onclick={() => form.propagate()}
            data-testid="propagate-try">Preview proposals</Button
          >
  {:else}
    <p class="ov-text pb-1 text-muted-foreground">Changes only suggestions that are not reviewed yet, of {form.scope}, as one undo step.</p>
          <label class="ov-row"><span>Class</span>
            <Select bind:value={now.cls} aria-label="Class">
              <option value="">All classes</option>
              {#each classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </Select>
          </label>
          <label class="ov-row"><span>Source</span>
            <Select bind:value={now.source} aria-label="Source">
              <option value="">All sources</option>
              <option value="classical">Classical workflow</option>
              <option value="model">Model</option>
              <option value="propagation">Look-alikes and propagation</option>
              <option value="import">Import</option>
            </Select>
          </label>
          <div class="ov-row"><span>Score</span>
            <div class="flex items-center gap-1.5">
              <NumberField class="w-20" optional bind:value={now.least} placeholder="Minimum" label="Minimum score" />
              <span class="text-muted-foreground">to</span>
              <NumberField class="w-20" optional bind:value={now.most} placeholder="Maximum" label="Maximum score" />
            </div>
          </div>
          <div class="mt-1 flex flex-wrap gap-2">
            <Button size="xs" disabled={!data.draft} onclick={() => form.review('accepted')} data-testid="review-many-accept">Accept matching</Button>
            <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => form.review('rejected')}>Reject matching</Button>
            <Button size="xs" variant="outline" disabled={!data.draft} onclick={() => form.review('awaiting_review')}>Mark for review</Button>
          </div>
  {/if}
</div>
