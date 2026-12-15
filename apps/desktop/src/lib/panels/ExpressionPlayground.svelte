<script lang="ts">
  // An expression tried against the values of the last run (docs/expressions.md):
  // its type and value, or the problem with its code. The language of
  // workflows, nothing else: nothing runs and the document does not change.
  import type { ExpressionAnswer } from '$lib/bindings/ExpressionAnswer';
  import { Button } from '$lib/components/ui/button';
  import { typeLabel } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  let text = $state('');
  let answer = $state.raw<ExpressionAnswer | null>(null);
  /** The document the answer is of: another one shows none. */
  let of = $state<AppModel | null>(null);
  const shown = $derived(of === model ? answer : null);
  const stale = $derived(shown?.revision != null && model.run !== null && shown.revision !== model.run.revision);

  async function evaluate(): Promise<void> {
    const asked = text.trim();
    if (asked === '') return;
    const here = model;
    await here.attempt(async () => {
      const got = await here.backend.evaluateExpression(asked);
      // A late answer for something typed before is not shown.
      if (text.trim() === asked && model === here) [answer, of] = [got, here];
    });
  }
</script>

<section class="mt-3" aria-label="Expression" data-testid="expression-playground">
  <h3 class="pb-1 font-semibold">Expression</h3>
  <form
    class="flex items-center gap-2"
    onsubmit={(event) => {
      event.preventDefault();
      void evaluate();
    }}
  >
    <input class="ov-field w-80 min-w-0 font-mono" bind:value={text} placeholder="e.g. $count.count / 2 + @divisor" aria-label="Expression to evaluate over the last run" spellcheck="false" autocomplete="off" data-testid="expression-input" />
    <Button size="xs" variant="outline" type="submit" disabled={text.trim() === ''} data-testid="expression-evaluate">Evaluate</Button>
  </form>
  {#if shown}
    <div class="mt-1 flex flex-wrap items-baseline gap-x-2" data-testid="expression-answer" data-code={shown.problem?.code ?? ''} data-expression={shown.expression}>
      {#if shown.ty}<span class="font-mono text-muted-foreground" data-testid="expression-type">{typeLabel(shown.ty, model.types)}</span>{/if}
      {#if shown.value}<span data-testid="expression-value"><ValueView value={shown.value} types={model.types} /></span>{/if}
      {#if shown.problem}
        <span class="text-destructive" data-testid="expression-problem">{shown.problem.message}{shown.problem.column !== null ? ` (column ${shown.problem.column})` : ''}</span>
        <span class="font-mono text-2xs text-muted-foreground">[{shown.problem.code}]</span>
      {/if}
      {#if stale}<span class="text-warning">values of an earlier run</span>{/if}
    </div>
  {:else}
    <p class="ov-text mt-1 text-2xs text-muted-foreground">Reads outputs as <span class="font-mono">$node.port</span>, inputs as <span class="font-mono">@input</span> and variables by name, as the last run left them. Nothing is run.</p>
  {/if}
</section>
