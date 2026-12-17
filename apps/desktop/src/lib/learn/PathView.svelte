<script lang="ts">
  // The steps of a learning path in their order, each with why it comes, and
  // which of them were looked at. Viewing a step is all that is recorded: it
  // says nothing about what was understood.
  import Check from '@lucide/svelte/icons/check';
  import type { LearningPath } from '$lib/bindings/LearningPath';
  import type { LearningView } from '$lib/bindings/LearningView';
  import type { LearnModel } from './learn.svelte';

  let { learn, view, path }: { learn: LearnModel; view: LearningView; path: LearningPath } = $props();
  const seen = $derived(learn.viewed[view.id] ?? []);
  const next = $derived(path.steps.find((s) => !seen.includes(s.entry) && view.leads[s.entry]));
</script>

<div class="outcome"><span class="font-semibold">Goal:</span> {path.outcome}</div>
<p class="text-muted-foreground" data-testid="path-progress">{path.steps.filter((s) => seen.includes(s.entry)).length} of {path.steps.length} steps viewed{#if next}. <button class="link" onclick={() => learn.open(next.entry)} data-testid="path-next">Continue with {view.leads[next.entry]?.title}</button>{/if}</p>
<ol class="path" data-testid="path">
  {#each path.steps as step, i (step.entry)}
    {@const to = view.leads[step.entry]}
    {@const done = seen.includes(step.entry)}
    <li>
      <span class="sign" class:done>{#if done}<Check class="size-3" aria-label="Viewed" />{:else}{i + 1}{/if}</span>
      <div class="min-w-0">
        {#if to}<button class="link font-medium" onclick={() => learn.open(step.entry)} data-testid="path-step-{i + 1}">{to.title}</button>{:else}<span class="text-muted-foreground">Not part of this build</span>{/if}
        <p class="text-muted-foreground">{step.why}</p>
      </div>
    </li>
  {/each}
</ol>

<style>
  .outcome {
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius-lg);
    background: var(--field);
  }
  .path > li {
    position: relative;
    display: flex;
    gap: 0.75rem;
    padding: 0.375rem 0;
  }
  .path > li:not(:last-child)::before {
    position: absolute;
    top: 1.75rem;
    bottom: -0.375rem;
    left: 0.6875rem;
    border-left: 1px solid var(--input);
    content: '';
  }
  .sign {
    display: grid;
    flex-shrink: 0;
    width: 1.375rem;
    height: 1.375rem;
    place-items: center;
    border-radius: 999px;
    background: var(--field);
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
  }
  .sign.done {
    background: var(--chosen);
    color: var(--primary);
  }
  .link {
    color: var(--primary);
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
