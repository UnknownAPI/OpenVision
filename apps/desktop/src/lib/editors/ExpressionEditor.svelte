<script lang="ts">
  // Multiline editor for one expression. The backend parses and types the
  // draft while it is being written (`check_expression`); this component
  // shows what it answers and sends the text on Apply. It knows nothing
  // about the language beyond how names are spelled.
  import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
  import type { ExpressionProblem } from '$lib/bindings/ExpressionProblem';
  import type { ExpressionTarget } from '$lib/bindings/ExpressionTarget';
  import { Popup } from '$lib/components/ui/popup';
  import { Button } from '$lib/components/ui/button';
  import { complete, namesIn, spelled, suggest, type Suggestion } from '$lib/expression';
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

  const names = $derived(namesIn(model.current, model.catalog));
  /** The text the list was closed for; it opens again with the next letter. */
  let closed = $state<string | null>(null);
  const suggestions = $derived(focused && closed !== draft ? suggest(names, draft, caret) : []);
  let marked = $state(0);
  const chosen = $derived(Math.min(marked, suggestions.length - 1));
  $effect(() => {
    void draft;
    marked = 0;
  });
  const listId = $props.id();
  let shade = $state<HTMLElement | null>(null);
  /** Where the backend found something wrong. */
  const wrong = $derived((check?.problems ?? []).flatMap((p) => (p.start !== null && p.end !== null ? [[p.start, Math.max(p.end, p.start + 1)] as const] : [])));
  const parts = $derived.by(() => {
    let at = 0;
    return spelled(draft).flatMap((part) => {
      const from = at;
      at += part.text.length;
      // Cut where a problem begins or ends, so that only what is wrong is marked.
      const cuts = [from, ...wrong.flat().filter((c) => c > from && c < at).sort((a, b) => a - b), at];
      return cuts.slice(1).map((end, i) => ({ as: part.as, text: draft.slice(cuts[i], end), wrong: wrong.some(([a, b]) => cuts[i]! >= a && cuts[i]! < b) }));
    });
  });
  /** Nodes it reads are gone to with a click. */
  const nodeOf = (name: string) => check?.nodes.find((id) => name === `$${id}`) ?? null;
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
    const plain = !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey;
    if (suggestions.length > 0 && plain && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault();
      marked = (chosen + (event.key === 'ArrowDown' ? 1 : -1) + suggestions.length) % suggestions.length;
      return;
    }
    if (suggestions.length > 0 && event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closed = draft;
      return;
    }
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      apply();
    } else if (event.key === 'Tab' && !event.shiftKey && suggestions[chosen]) {
      event.preventDefault();
      pick(suggestions[chosen]);
    } else if (event.key === 'Escape' && changed) {
      event.preventDefault();
      event.stopPropagation();
      draft = text;
    }
  }
</script>

{#snippet said(problem: ExpressionProblem)}
  <button
    type="button"
    class="text-left text-[11px] text-destructive hover:underline"
    title="{problem.message}{problem.start === null ? '' : '. Click: select the affected text'}"
    data-testid="expression-problem"
    onclick={() => show(problem)}
  >
    {#if problem.line !== null}<span class="font-mono">{problem.line}:{problem.column}</span>{/if}
    {problem.message} <span class="font-mono opacity-70">[{problem.code}]</span>
  </button>
{/snippet}

<div class="flex flex-col gap-1" data-testid="expression-editor">
  <div class="relative">
  <!-- The same text in colour, under the one that is typed into. -->
  <pre bind:this={shade} class="shade pointer-events-none absolute inset-0 overflow-hidden rounded-md bg-field px-1.5 py-1 font-mono text-xs leading-snug" aria-hidden="true">{#each parts as part, i (i)}<span class={part.as} class:wrong={part.wrong}>{part.text}</span>{/each}{'\n'}</pre>
  <textarea
    bind:this={area}
    class="relative block w-full resize-y bg-transparent px-1.5 py-1 font-mono text-xs leading-snug text-transparent caret-foreground outline-none focus-visible:outline-2 focus-visible:outline-ring"
    class:border-destructive={check !== null && !check.valid}
    rows={Math.min(6, Math.max(2, draft.split('\n').length))}
    aria-label={label}
    aria-controls="{listId}-names"
    aria-autocomplete="list"
    aria-activedescendant={suggestions.length > 0 ? `${listId}-${chosen}` : undefined}
    onscroll={() => { if (shade && area) shade.scrollTop = area.scrollTop; }}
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
    <!-- Over what follows: nothing moves while one writes. -->
    <Popup anchor={area ?? undefined} fit role="presentation" onclose={() => (focused = false)}>
    <div id="{listId}-names" class="flex flex-col p-1" role="listbox" aria-label="Completions for {label}" data-testid="expression-suggestions">
      {#each suggestions as suggestion, index (suggestion.insert)}
        <button
          type="button"
          role="option"
          id="{listId}-{index}"
          tabindex="-1"
          aria-selected={index === chosen}
          class="flex items-baseline gap-2 rounded-md px-1.5 py-0.5 text-left hover:bg-accent"
          class:bg-accent={index === chosen}
          title={index === chosen ? 'Tab inserts this; the arrows choose another' : ''}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => pick(suggestion)}
        >
          <span class="font-mono text-xs">{suggestion.insert}</span>
          <span class="truncate text-[11px] text-muted-foreground">{suggestion.detail}</span>
        </button>
      {/each}
    </div>
    </Popup>
  {/if}
  </div>

  <div class="flex items-center gap-1.5 text-[11px]" data-testid="expression-status">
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

  <!-- This line is there before the answer is: what stands below does not move
       when it comes, also not under a hand that is about to press it. -->
  <div class="h-4 overflow-x-auto overflow-y-hidden text-[11px] leading-4 whitespace-nowrap [scrollbar-width:none]" data-testid="expression-about">
    {#if check && check.problems[0]}
      {@render said(check.problems[0])}
    {:else if reads.length > 0}
      <div class="text-muted-foreground" data-testid="expression-reads" title="What the expression reads: {reads.join(', ')}. Nodes it reads run first.">
        reads {#each reads as name, i (name)}{@const node = nodeOf(name)}{i > 0 ? ', ' : ''}{#if node}<button type="button" class="font-mono hover:text-foreground hover:underline" title="Show {node}" onclick={() => model.focusNode(node)}>{name}</button>{:else}<span class="font-mono">{name}</span>{/if}{/each}
      </div>
    {/if}
  </div>
  {#each check?.problems.slice(1) ?? [] as problem, index (index)}{@render said(problem)}{/each}
</div>

<style>
  .shade {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }
  .word {
    color: var(--primary);
  }
  .number,
  .text {
    color: var(--success);
  }
  .reference {
    color: var(--warning);
  }
  .function {
    color: color-mix(in oklab, var(--primary) 60%, var(--foreground));
  }
  .comment {
    color: var(--muted-foreground);
    font-style: italic;
  }
  .wrong {
    text-decoration: underline wavy var(--destructive);
    text-underline-offset: 3px;
  }
</style>
