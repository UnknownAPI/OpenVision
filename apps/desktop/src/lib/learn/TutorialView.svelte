<script lang="ts">
  // A tutorial is done in the window, not in this panel: a step is done when
  // the workflow says so, however a person got there. Any step can be skipped.
  import Check from '@lucide/svelte/icons/check';
  import { Button } from '$lib/components/ui/button';
  import type { LearningView } from '$lib/bindings/LearningView';
  import type { Tutorial } from '$lib/bindings/Tutorial';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, view, tutorial }: { model: AppModel; view: LearningView; tutorial: Tutorial } = $props();
  const learn = $derived(model.bench.learn);
  const lesson = $derived(learn.lesson?.id === view.id ? learn.lesson : null);
  const over = $derived(lesson !== null && lesson.at >= tutorial.steps.length);
  let how = $state<number | null>(null);
</script>

{#if !lesson}
  <p>{tutorial.objective}</p>
  <p class="text-muted-foreground">{tutorial.needs.join(' ')} About {tutorial.minutes} minutes, {tutorial.steps.length} steps.</p>
  <Button size="xs" onclick={() => learn.begin(view, true)} data-testid="tutorial-begin">Begin</Button>
  <p class="text-[11px] text-muted-foreground">It opens a workflow of its own. What you have open stays as it is.</p>
{:else}
  {#if over}
    <div class="rounded-lg bg-field p-2" role="status" data-testid="tutorial-over">
      <p class="font-medium">{lesson.skipped.length === 0 ? 'Done.' : `At the end, with ${lesson.skipped.length} of ${tutorial.steps.length} steps skipped.`}</p>
      <p>{lesson.skipped.length === 0 ? tutorial.objective : 'Skipped steps can be done now as well; the list below leads to them.'}</p>
    </div>
  {:else if !learn.taught}
    <div class="rounded-lg bg-field p-2" data-testid="tutorial-elsewhere">
      <p>The tutorial is done in a workflow of its own, which is not the one shown.</p>
      <Button class="mt-1" size="xs" onclick={() => model.bench.open(`${lesson.folder}/${tutorial.open}`)}>Show it</Button>
    </div>
  {/if}
  <ol data-testid="tutorial">
    {#each tutorial.steps as step, i (i)}
      {@const at = i === lesson.at}
      <li class="step" class:at aria-current={at ? 'step' : undefined} data-testid="step-{i + 1}" data-state={at ? 'at' : i > lesson.at ? 'ahead' : lesson.skipped.includes(i) ? 'skipped' : 'done'}>
        <span class="sign">{#if i < lesson.at && !lesson.skipped.includes(i)}<Check class="size-3.5 text-success" aria-label="Done" />{:else}{i + 1}{/if}</span>
        <div class="min-w-0 flex-1">
          <p class="font-medium" class:text-muted-foreground={!at}>{step.title}{i < lesson.at && lesson.skipped.includes(i) ? ' (skipped)' : ''}</p>
          {#if at}
            <div aria-live="polite">
              <p>{step.text}</p>
              {#if how === i}<p class="text-muted-foreground" data-testid="step-how">{step.how}</p>{/if}
            </div>
            <div class="flex flex-wrap gap-1 pt-1">
              {#if step.how && how !== i}<Button size="xs" variant="ghost" onclick={() => (how = i)} data-testid="step-show-how">How</Button>{/if}
              {#if i > 0}<Button size="xs" variant="ghost" onclick={() => learn.backStep()} data-testid="step-back">Back</Button>{/if}
              {#if learn.held}<Button size="xs" variant="outline" onclick={() => learn.onward()} data-testid="step-on">Go on</Button>{:else}<Button size="xs" variant="ghost" onclick={() => learn.skip()} data-testid="step-skip">Skip</Button>{/if}
            </div>
          {/if}
        </div>
      </li>
    {/each}
  </ol>
  <div class="flex flex-wrap gap-1">
    <Button size="xs" variant="ghost" title="In a new folder; the one before stays" onclick={() => learn.begin(view, true)} data-testid="tutorial-again">Begin again</Button>
    <Button size="xs" variant="ghost" onclick={() => learn.leave()} data-testid="tutorial-leave">{over ? 'Close' : 'Leave it'}</Button>
  </div>
{/if}

<style>
  .step {
    display: flex;
    gap: 0.5rem;
    padding: 0.25rem 0.375rem;
    border-radius: var(--radius-md);
  }
  .step.at {
    margin: 0.125rem 0;
    padding: 0.5rem 0.375rem;
    background: var(--chosen);
  }
  .sign {
    display: grid;
    flex: none;
    place-items: center;
    width: 1rem;
    height: 1.125rem;
    color: var(--muted-foreground);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
</style>
