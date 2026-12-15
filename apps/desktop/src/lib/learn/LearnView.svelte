<script lang="ts">
  // Everything that explains something, found by words: guides, concepts,
  // nodes, problems, examples, tutorials. One page is open at a time.
  import { Select } from '$lib/components/ui/select';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import Maximize2 from '@lucide/svelte/icons/maximize-2';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import type { Found } from '$lib/bindings/Found';
  import type { LearningKind } from '$lib/bindings/LearningKind';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import LearnPage from './LearnPage.svelte';

  let { model }: { model: AppModel } = $props();
  const learn = $derived(model.bench.learn);

  const KINDS: [LearningKind, string, string][] = [
    ['path', 'Learning paths', 'Learning path'],
    ['tutorial', 'Tutorials', 'Tutorial'],
    ['comparison', 'Choosing a method', 'Method choice'],
    ['guide', 'Guides', 'Guide'],
    ['demonstration', 'Demonstrations', 'Demonstration'],
    ['example', 'Examples', 'Example'],
    ['concept', 'Concepts', 'Concept'],
    ['problem', 'Troubleshooting', 'Troubleshooting'],
    ['node', 'Algorithms', 'Algorithm'],
  ];
  const named = (kind: LearningKind) => KINDS.find(([k]) => k === kind)![2];
  const plain = $derived(learn.query.trim() === '' && learn.kind === null);
  let folded = $state<Record<string, boolean>>({ concept: true, problem: true, demonstration: true, comparison: true });

  // Nothing is asked for before the panel is looked at once.
  const shown = $derived(model.shell.side === 'learn' || learn.beside);
  $effect(() => {
    if (shown && learn.found.length === 0 && plain) void learn.search();
  });
</script>

{#snippet row(entry: Found, kind: boolean)}
  <li>
    <button class="row" onclick={() => learn.open(entry.id)} data-testid="learn-{entry.id}">
      <span class="flex items-baseline gap-2"><span class="min-w-0 flex-1 truncate font-medium">{entry.title}</span>{#if kind}<span class="shrink-0 text-2xs text-muted-foreground">{named(entry.kind)}</span>{/if}</span>
      <span class="summary">{entry.summary}</span>
      {#if entry.where_}<span class="block truncate text-2xs text-primary">{entry.where_}</span>{/if}
    </button>
  </li>
{/snippet}

<section class="flex h-full min-h-0 flex-col text-xs" aria-label="Learn" data-testid="learn">
  {#if learn.page}
    <header class="flex shrink-0 items-center gap-1 px-2 pb-1">
      <Button variant="ghost" size="icon-xs" aria-label="Back" title="Back" onclick={() => learn.back()} data-testid="learn-back"><ArrowLeft /></Button>
      <button class="min-w-0 flex-1 truncate text-left text-muted-foreground hover:underline" onclick={() => learn.list()} data-testid="learn-all">All topics</button>
      <Button variant="ghost" size="icon-xs" aria-label="Open in the Learning Center" title="Open in the Learning Center" onclick={() => learn.enter()} data-testid="learn-expand"><Maximize2 /></Button>
      {#if learn.beside}<Button variant="ghost" size="icon-xs" aria-label="Close" title="Close" onclick={() => (learn.beside = false)}><X /></Button>{/if}
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto px-3 pb-6">{#key learn.page.id}<LearnPage {model} view={learn.page} />{/key}</div>
  {:else}
    <div class="flex shrink-0 items-center gap-1 px-3 pt-1 pb-2">
      <label class="flex h-7 items-center gap-1.5 rounded-md bg-field px-2 focus-within:outline-2 focus-within:outline-ring">
        <Search class="size-3.5 shrink-0 text-muted-foreground" />
        <input class="min-w-0 flex-1 bg-transparent outline-none" placeholder="Search topics, nodes and error codes" aria-label="Search the Learning Center" spellcheck="false" bind:value={learn.query} oninput={() => learn.search()} data-testid="learn-query" />
        {#if learn.query || learn.kind}
          <Select class="max-w-20 bg-transparent text-muted-foreground" aria-label="Only" bind:value={learn.kind} onchange={() => learn.search()} data-testid="learn-kind">
            <option value={null}>All</option>
            {#each KINDS as [kind, name] (kind)}<option value={kind}>{name}</option>{/each}
          </Select>
        {/if}
      </label>
      <Button variant="ghost" size="icon-xs" aria-label="Open the Learning Center" title="Open the Learning Center" onclick={() => learn.enter()} data-testid="learn-expand"><Maximize2 /></Button>
    </div>
    <div class="ov-text min-h-0 flex-1 overflow-y-auto px-1.5 pb-4" use:scrolled={[model.shell.memory, 'learn']}>
      {#if learn.problem}<p class="px-2 text-destructive" role="alert">{learn.problem}</p>{/if}
      {#if plain}
        {#if learn.lesson}
          <button class="row going" onclick={() => learn.open(learn.lesson!.id)} data-testid="learn-go-on">
            <span class="block font-medium">Continue tutorial</span>
            <span class="summary">You are at step {learn.lesson.at + 1}.</span>
          </button>
        {/if}
        {#if learn.recent.length > 0}
          <h3 class="head">Recently viewed</h3>
          <ul>{#each learn.recent.slice(0, 4) as entry (entry.id)}{@render row(entry, true)}{/each}</ul>
        {/if}
        {#each KINDS as [kind, name] (kind)}
          {@const entries = learn.found.filter((f) => f.kind === kind)}
          {#if entries.length > 0}
            <h3 class="head"><button aria-expanded={!folded[kind]} onclick={() => (folded[kind] = !folded[kind])}>{name}<span class="ml-1.5 text-muted-foreground">{entries.length}</span></button></h3>
            {#if !folded[kind]}<ul>{#each entries as entry (entry.id)}{@render row(entry, false)}{/each}</ul>{/if}
          {/if}
        {/each}
      {:else}
        <ul aria-label="Found">{#each learn.found as entry (entry.id)}{@render row(entry, learn.kind === null)}{/each}</ul>
        {#if learn.found.length === 0 && !learn.problem}<p class="px-2 py-2 text-muted-foreground">No matching topics. Try fewer words.</p>{/if}
        {#if learn.total > learn.found.length}<p class="px-2 py-2 text-muted-foreground">{learn.total - learn.found.length} more. Another word narrows it.</p>{/if}
      {/if}
    </div>
  {/if}
</section>

<style>
  .row {
    display: block;
    width: 100%;
    padding: 0.375rem 0.5rem;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .row:hover {
    background: var(--accent);
  }
  .going {
    margin-bottom: 0.25rem;
    background: var(--chosen);
  }
  .summary {
    display: -webkit-box;
    overflow: hidden;
    color: var(--muted-foreground);
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .head {
    padding: 0.625rem 0.5rem 0.125rem;
    font-size: var(--text-2xs);
    font-weight: 600;
  }
</style>
