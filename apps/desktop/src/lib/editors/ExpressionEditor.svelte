<script lang="ts">
  // Multiline editor for one expression. The backend parses and types the
  // draft while it is being written (`check_expression`); this component
  // shows what it answers and sends the text on Apply. It knows nothing
  // about the language beyond how names are spelled.
  import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
  import type { ExpressionProblem } from '$lib/bindings/ExpressionProblem';
  import type { ExpressionTarget } from '$lib/bindings/ExpressionTarget';
  import { Button } from '$lib/components/ui/button';
  import { complete, namesIn, suggest, type Suggestion } from '$lib/expression';
  import { formatType } from '$lib/types';
  import type { AppModel } from '$lib/state/app.svelte';

  let {
    model,
    target,
    text,
    seed = '',
    label,
    onapply,
    oncancel,
  }: {
    model: AppModel;
    target: ExpressionTarget;
    /** The expression currently stored; '' when none is yet. */
    text: string;
    /** What the draft starts as while nothing is stored. */
    seed?: string;
    label: string;
    onapply: (text: string) => void;
    /** Shown as "Cancel" while nothing is stored yet. */
    oncancel?: () => void;
  } = $props();

  let draft = $state('');
  let caret = $state(0);
  let focused = $state(false);
  let check = $state.raw<ExpressionCheck | null>(null);
  let area = $state<HTMLTextAreaElement | null>(null);

  // A new stored text (apply, undo, another selection) replaces the draft.
  $effect(() => {
    draft = text === '' ? seed : text;
  });

  const key = $derived(JSON.stringify(target));
  // The document revision is part of the request: a renamed variable or a
  // removed node changes the answer for the same text.
  const revision = $derived(model.doc?.revision ?? 0);

  $effect(() => {
    const request = { target: JSON.parse(key) as ExpressionTarget, text: draft, revision };
    let current = true;
    const timer = setTimeout(async () => {
      const answer = await model.checkExpression(request.target, request.text);
      if (current) check = answer;
    }, 120);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });

  const names = $derived(namesIn(model.doc?.workflow ?? null, model.catalog));
  const suggestions = $derived(focused ? suggest(names, draft, caret) : []);
  const changed = $derived(draft !== text);
  const reads = $derived(
    check
      ? [...check.variables, ...check.inputs.map((id) => `@${id}`), ...check.nodes.map((id) => `$${id}`)]
      : [],
  );

  function track(event: Event) {
    caret = (event.currentTarget as HTMLTextAreaElement).selectionStart ?? draft.length;
  }

  function pick(suggestion: Suggestion) {
    const next = complete(draft, caret, suggestion.insert);
    draft = next.text;
    caret = next.caret;
    area?.focus();
    queueMicrotask(() => area?.setSelectionRange(next.caret, next.caret));
  }

  function show(problem: ExpressionProblem) {
    if (problem.start === null || problem.end === null || !area) return;
    area.focus();
    area.setSelectionRange(problem.start, Math.max(problem.end, problem.start));
  }

  function apply() {
    if (changed || text === '') onapply(draft);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      apply();
    } else if (event.key === 'Tab' && suggestions[0]) {
      event.preventDefault();
      pick(suggestions[0]);
    } else if (event.key === 'Escape' && changed) {
      event.preventDefault();
      event.stopPropagation();
      draft = text;
    }
  }
</script>

<div class="flex flex-col gap-1" data-testid="expression-editor">
  <textarea
    bind:this={area}
    class="w-full resize-y border bg-background px-1.5 py-1 font-mono text-xs leading-snug outline-none focus:border-primary"
    class:border-destructive={check !== null && !check.valid}
    rows={Math.min(6, Math.max(2, draft.split('\n').length))}
    aria-label={label}
    spellcheck={false}
    autocapitalize="off"
    autocomplete="off"
    placeholder="e.g. abs(@measured - nominal) <= tolerance"
    value={draft}
    oninput={(event) => {
      draft = event.currentTarget.value;
      track(event);
    }}
    onkeyup={track}
    onclick={track}
    onkeydown={keydown}
    onfocus={() => (focused = true)}
    onblur={() => (focused = false)}
  ></textarea>

  {#if suggestions.length > 0}
    <div class="flex flex-col border bg-popover" role="listbox" aria-label="Completions for {label}" data-testid="expression-suggestions">
      {#each suggestions as suggestion, index (suggestion.insert)}
        <button
          type="button"
          role="option"
          aria-selected={index === 0}
          class="flex items-baseline gap-2 px-1.5 py-0.5 text-left hover:bg-accent"
          class:bg-accent={index === 0}
          title={index === 0 ? 'Tab inserts this' : ''}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => pick(suggestion)}
        >
          <span class="font-mono text-xs">{suggestion.insert}</span>
          <span class="truncate text-[10px] text-muted-foreground">{suggestion.detail}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="flex items-center gap-1.5 text-[10px]" data-testid="expression-status">
    {#if check === null}
      <span class="text-muted-foreground">checking…</span>
    {:else}
      <span class="font-mono" class:text-success={check.valid} class:text-destructive={!check.valid} data-testid="expression-type">
        {check.ty ? formatType(check.ty, model.types) : 'no type'}
      </span>
      {#if check.expected}
        <span class="text-muted-foreground">expected: <span class="font-mono">{formatType(check.expected, model.types)}</span></span>
      {/if}
    {/if}
    <span class="ml-auto flex gap-1">
      {#if changed && text !== ''}
        <Button variant="ghost" size="xs" title="Discard the changes (Esc)" onclick={() => (draft = text)}>Revert</Button>
      {:else if text === '' && oncancel}
        <Button variant="ghost" size="xs" onclick={oncancel}>Cancel</Button>
      {/if}
      <Button variant={changed ? 'default' : 'outline'} size="xs" disabled={!changed} title="Store the expression (Ctrl+Enter)" onclick={apply}>
        Apply
      </Button>
    </span>
  </div>

  {#if check}
    {#each check.problems as problem, index (index)}
      <button
        type="button"
        class="text-left text-[10px] text-destructive hover:underline"
        title={problem.start === null ? '' : 'Select the affected text'}
        data-testid="expression-problem"
        onclick={() => show(problem)}
      >
        {#if problem.line !== null}<span class="font-mono">{problem.line}:{problem.column}</span>{/if}
        {problem.message} <span class="font-mono opacity-70">[{problem.code}]</span>
      </button>
    {/each}
    {#if reads.length > 0}
      <div class="truncate text-[10px] text-muted-foreground" data-testid="expression-reads" title="What the expression reads. Nodes it reads run first.">
        reads <span class="font-mono">{reads.join(', ')}</span>
      </div>
    {/if}
  {/if}
</div>
