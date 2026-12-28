<script lang="ts">
  // Where the work on the dataset stands: one line that says what waits
  // next, and behind it every step with the way to it. The service counts;
  // this only says it in words and leads there.
  import Check from '@lucide/svelte/icons/check';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import type { Query } from '$lib/bindings/data/Query';
  import type { JourneyLine } from '$lib/bindings/training/JourneyLine';
  import type { DataModel } from '$lib/state/data.svelte';
  import More from './More.svelte';

  let { data }: { data: DataModel } = $props();
  const journey = $derived(data.journey);
  type Step = JourneyLine['step'];
  const of = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

  const STEPS: Record<Step, { title: string; waits: (s: JourneyLine) => string; done: (s: JourneyLine) => string; go: (s: JourneyLine) => void }> = {
    images: { title: 'Pictures', waits: () => 'Import images', done: (s) => of(s.count, 'sample'), go: () => data.go('setup') },
    classes: { title: 'Classes', waits: () => 'Make a class', done: (s) => of(s.count, 'class', 'classes'), go: () => data.go('setup') },
    annotate: { title: 'Label', waits: (s) => `Label ${of(s.count, 'sample')}`, done: () => 'everything is annotated', go: (s) => label(s) },
    review: { title: 'Review', waits: (s) => `Review ${of(s.count, 'sample')}`, done: () => 'nothing waits for a decision', go: (s) => annotate(s) },
    divide: { title: 'Divide', waits: (s) => `Divide ${of(s.count, 'sample')}`, done: () => 'every sample has a partition', go: () => data.go('setup') },
    leakage: { title: 'Lock test data', waits: (s) => `${of(s.count, 'thing')} in two partitions`, done: () => 'no file or group is in two partitions', go: () => data.shows('leakage') },
    freeze: { title: 'Freeze', waits: () => 'Freeze a version', done: (s) => `${s.about ?? ''} holds all of it`, go: (s) => (s.standing === 'done' ? data.shows('versions') : void (data.freezing = true)) },
    train: { title: 'Train', waits: () => 'Train a model', done: (s) => `${of(s.count, 'training')} with ${s.about ?? ''}`, go: (s) => train(s) },
    evaluate: { title: 'Evaluate', waits: (s) => `Evaluate with ${s.about ?? 'a version'}`, done: (s) => of(s.count, 'study', 'studies') + ` with ${s.about ?? ''}`, go: (s) => evaluate(s) },
    improve: { title: 'Select next samples', waits: (s) => `Look at ${of(s.count, 'chosen sample')}`, done: () => '', go: (s) => improve(s) },
  };

  /** All that must hold, as the filter shows it. */
  const conditions = (query: Query | undefined) => (query?.condition ? [query.condition] : []);
  /** What is said of a whole picture is said in Label; what is drawn on it, in the editor. */
  function label(s: JourneyLine): void {
    if (data.label.labels.length === 0) annotate(s);
    else if (s.count > 0) void data.leadTo(conditions(s.samples), 'label');
    else data.go('label');
  }
  function annotate(s: JourneyLine): void {
    if (s.count > 0) void data.annotateAmong(null, conditions(s.samples));
    else data.go('annotate');
  }
  function train(s: JourneyLine): void {
    data.go('train');
    if (s.count > 0 || !s.about) return;
    data.train.view = 'new';
    if (data.train.version !== s.about) void data.train.begin(s.about);
  }
  function evaluate(s: JourneyLine): void {
    data.go('evaluate');
    data.evaluate.about = s.about ?? null;
    data.evaluate.part = s.count > 0 ? 'study' : 'new';
  }
  function improve(s: JourneyLine): void {
    data.go('train');
    if (s.about) void data.train.openQueue(s.about);
    else data.train.view = 'select';
  }

  const next = $derived(journey?.steps.find((s) => s.step === journey.next) ?? null);
  const done = $derived(journey?.steps.filter((s) => s.standing === 'done').length ?? 0);
</script>

{#if journey}
  <More testid="data-journey" label="Dataset progress" wide>
    {#snippet trigger()}
      <span class="max-w-52 truncate" data-testid="journey-next">{next ? `Next: ${STEPS[next.step].waits(next)}` : 'No open reviews'}</span>
      <ChevronDown class="size-3 opacity-60" />
    {/snippet}
    <ol aria-label="Steps" class="flex flex-col">
      {#each journey.steps as s (s.step)}
        {@const step = STEPS[s.step]}
        <li>
          <button
            class="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left hover:bg-accent disabled:opacity-50 disabled:hover:bg-transparent"
            class:bg-chosen={s.step === journey.next}
            disabled={s.standing === 'later'}
            title={s.standing === 'later' ? 'Something before it is missing' : undefined}
            onclick={() => step.go(s)}
            data-testid="journey-{s.step}"
            data-standing={s.standing}
          >
            <span class="grid size-3.5 shrink-0 place-items-center">
              {#if s.standing === 'done'}<Check class="size-3.5 text-muted-foreground" />
              {:else}<span class="size-1.5 rounded-full {s.standing === 'open' ? 'bg-primary' : 'border border-muted-foreground'}"></span>{/if}
            </span>
            <span class="min-w-0 flex-1 truncate">{s.standing === 'open' ? step.waits(s) : step.title}</span>
            <span class="shrink-0 text-muted-foreground">{s.standing === 'done' ? step.done(s) : s.standing === 'optional' ? 'if you need it' : ''}</span>
          </button>
        </li>
      {/each}
    </ol>
    <p class="px-2 pt-1 text-2xs text-muted-foreground" data-testid="journey-done">{done} of {journey.steps.length} are done. The order is only a recommendation.</p>
  </More>
{/if}
