<script lang="ts">
  // The Learning Center: everything that explains something, with room to
  // read. Navigation on the left, the page in the middle, its outline on the
  // right when there is room. The same pages are shown beside the work (F1).
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import BookOpen from '@lucide/svelte/icons/book-open';
  import Compass from '@lucide/svelte/icons/compass';
  import FlaskConical from '@lucide/svelte/icons/flask-conical';
  import House from '@lucide/svelte/icons/house';
  import LifeBuoy from '@lucide/svelte/icons/life-buoy';
  import Route from '@lucide/svelte/icons/route';
  import Search from '@lucide/svelte/icons/search';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import SquareFunction from '@lucide/svelte/icons/square-function';
  import X from '@lucide/svelte/icons/x';
  import type { Component } from 'svelte';
  import { tick } from 'svelte';
  import { still } from '$lib/shell/motion';
  import { Button } from '$lib/components/ui/button';
  import { Select } from '$lib/components/ui/select';
  import type { Found } from '$lib/bindings/Found';
  import type { LearningKind } from '$lib/bindings/LearningKind';
  import type { AppModel } from '$lib/state/app.svelte';
  import { SECTIONS, sectionOf, type SectionId } from './learn.svelte';
  import LearnPage from './LearnPage.svelte';

  let { model }: { model: AppModel } = $props();
  const learn = $derived(model.bench.learn);
  const way = $derived(model.bench.way);

  const ICONS: Record<SectionId, Component> = {
    home: House,
    paths: Route,
    methods: Compass,
    algorithms: SquareFunction,
    concepts: BookOpen,
    demonstrations: SlidersHorizontal,
    examples: FlaskConical,
    problems: LifeBuoy,
  };
  const KIND_NAMES: Record<LearningKind, string> = {
    path: 'Learning path',
    comparison: 'Method choice',
    node: 'Algorithm',
    concept: 'Concept',
    guide: 'Guide',
    demonstration: 'Demonstration',
    example: 'Example',
    tutorial: 'Tutorial',
    problem: 'Troubleshooting',
  };

  // What the list of everything holds; the nodes come by themselves.
  $effect(() => {
    if (learn.found.length === 0 && !learn.query) void learn.search();
    void learn.loadPaths();
  });
  const everything = $derived(learn.index ?? learn.found);
  /** The part of the Learning Center one is in: that of the page, if one is open. */
  const here = $derived<SectionId>(learn.page ? sectionOf(learn.page.entry?.kind ?? 'node') : learn.section);
  const searching = $derived(learn.query.trim() !== '' && !learn.page);
  const entriesOf = (section: SectionId) => {
    const kinds = SECTIONS.find((s) => s.id === section)?.kinds as readonly LearningKind[] | undefined;
    return everything.filter((f) => kinds?.includes(f.kind));
  };
  const byTopic = (all: Found[]) => {
    const groups = new Map<string, Found[]>();
    for (const f of all) groups.set(f.topic ?? 'Other', [...(groups.get(f.topic ?? 'Other') ?? []), f]);
    return [...groups];
  };
  let allNodes = $state(false);
  const nodes = $derived((learn.nodes ?? []).filter((n) => allNodes || n.explained));
  /** What the navigation lists under the part one is in. */
  const siblings = $derived.by((): Found[] => {
    if (here === 'home') return [];
    if (here === 'algorithms') {
      const category = learn.page?.node?.definition.category;
      return category ? (learn.nodes ?? []).filter((n) => n.topic === category && (n.explained || n.id === learn.page?.id)) : [];
    }
    return entriesOf(here);
  });
  $effect(() => {
    if (here === 'algorithms') void learn.loadNodes();
  });

  // The outline of the page: its headings, found once it is shown.
  let article: HTMLElement | undefined = $state();
  let outline = $state<{ text: string; at: HTMLElement }[]>([]);
  $effect(() => {
    void learn.page;
    void tick().then(() => {
      const headings = [...(article?.querySelectorAll<HTMLElement>('article h3') ?? [])];
      outline = headings.map((at) => ({ text: at.textContent ?? '', at }));
    });
  });
  let reading: HTMLElement | undefined = $state();
  $effect(() => {
    void learn.page?.id;
    void here;
    reading?.scrollTo({ top: 0 });
  });

  let query: HTMLInputElement | undefined = $state();
  const kinds = $derived([...new Set(learn.found.map((f) => f.kind))]);
  function searchFor(text: string) {
    if (learn.page) learn.list();
    learn.query = text;
    void learn.search();
  }
  const nextPath = $derived(learn.paths.find((p) => learn.progress(p)[0] > 0 && learn.progress(p)[0] < learn.progress(p)[1]));
</script>

{#snippet card(f: Found, detail = '')}
  <li>
    <button class="card" onclick={() => learn.open(f.id)} data-testid="learn-{f.id}">
      <span class="block font-medium">{f.title}</span>
      <span class="summary">{f.summary}</span>
      {#if detail}<span class="mt-1 block text-2xs text-muted-foreground">{detail}</span>{/if}
      {#if f.where_}<span class="mt-1 block truncate text-2xs text-primary">{f.where_}</span>{/if}
    </button>
  </li>
{/snippet}
{#snippet rows(all: Found[], kind = false)}
  <ul class="rows">
    {#each all as f (f.id)}
      <li>
        <button class="row" onclick={() => learn.open(f.id)} data-testid="learn-{f.id}">
          <span class="flex items-baseline gap-2"><span class="font-medium">{f.title}</span>{#if kind}<span class="text-2xs text-muted-foreground">{KIND_NAMES[f.kind]}</span>{/if}</span>
          <span class="summary">{f.summary}</span>
          {#if f.where_}<span class="block truncate text-2xs text-primary">{f.where_}</span>{/if}
        </button>
      </li>
    {/each}
  </ul>
{/snippet}

<div class="center" data-testid="learning-center">
  <nav class="nav" aria-label="Learning Center">
    <div class="flex items-center gap-1 px-1 pb-2">
      <Button variant="ghost" size="icon-sm" aria-label="Back" title="Back (Alt+Left)" disabled={!way.canBack} onclick={() => way.go(-1)} data-testid="learn-back"><ArrowLeft /></Button>
      <span class="flex-1 truncate font-semibold">Learning Center</span>
      <Button variant="ghost" size="icon-sm" aria-label="Close the Learning Center" title="Close the Learning Center" onclick={() => learn.exit()} data-testid="learn-close"><X /></Button>
    </div>
    <label class="search">
      <Search class="size-3.5 shrink-0 text-muted-foreground" />
      <input bind:this={query} class="min-w-0 flex-1 bg-transparent outline-none" placeholder="Search" aria-label="Search the Learning Center" spellcheck="false" value={learn.query} oninput={(e) => searchFor(e.currentTarget.value)} onkeydown={(e) => e.key === 'Escape' && learn.query && (e.stopPropagation(), searchFor(''))} data-testid="learn-query" />
    </label>
    <ul class="mt-2">
      {#each [{ id: 'home' as const, name: 'Home' }, ...SECTIONS] as section (section.id)}
        {@const Icon = ICONS[section.id]}
        {@const on = here === section.id && !searching}
        <li>
          <button class="section" aria-current={on ? 'page' : undefined} onclick={() => learn.go(section.id)} data-testid="learn-section-{section.id}"><Icon class="size-4 shrink-0" />{section.name}</button>
          {#if on && siblings.length > 0 && siblings.length < 40}
            <ul class="siblings">
              {#each siblings as f (f.id)}
                <li><button class="sibling" aria-current={learn.page?.id === f.id ? 'page' : undefined} onclick={() => learn.open(f.id)}>{f.title}</button></li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="mt-auto px-2 pt-4 text-2xs text-muted-foreground">Everything here is part of this installation and works without a network connection.</p>
  </nav>

  <div class="reading" bind:this={reading}>
    {#if learn.page}
      <div class="with-outline" bind:this={article}>
        <div class="column">{#key learn.page.id}<LearnPage {model} view={learn.page} full />{/key}</div>
        {#if outline.length > 2}
          <aside class="toc" aria-label="On this page">
            <p class="mb-1 font-semibold">On this page</p>
            <ul>{#each outline as o, i (i)}<li><button onclick={() => o.at.scrollIntoView({ behavior: still() ? 'auto' : 'smooth', block: 'start' })}>{o.text}</button></li>{/each}</ul>
          </aside>
        {/if}
      </div>
    {:else if searching}
      <div class="column">
        <h2 class="title">Search results</h2>
        {#if kinds.length > 1}
          <div class="mt-3 flex max-w-60"><Select aria-label="Show only" bind:value={learn.kind} onchange={() => learn.search()} data-testid="learn-kind"><option value={null}>All kinds</option>{#each kinds as k (k)}<option value={k}>{KIND_NAMES[k]}</option>{/each}</Select></div>
        {/if}
        {#if learn.problem}<p class="mt-3 text-destructive" role="alert">{learn.problem}</p>{/if}
        {@render rows(learn.found, true)}
        {#if learn.found.length === 0 && !learn.problem}<p class="mt-4 text-muted-foreground">Nothing matches “{learn.query}”. Try fewer or more general words, or another term for the same thing.</p>{/if}
        {#if learn.total > learn.found.length}<p class="mt-3 text-muted-foreground">{learn.total - learn.found.length} more. Another word narrows the search.</p>{/if}
      </div>
    {:else if learn.section === 'home'}
      <div class="column wide">
        <h2 class="title">Learning Center</h2>
        <p class="lead">Machine vision methods, the algorithms of OpenVision, and how to build inspections that can be trusted.</p>
        <label class="search big">
          <Search class="size-4 shrink-0 text-muted-foreground" />
          <input class="min-w-0 flex-1 bg-transparent outline-none" placeholder="Search for a method, node, parameter or error code" aria-label="Search the Learning Center" spellcheck="false" oninput={(e) => (searchFor(e.currentTarget.value), query?.focus())} />
        </label>
        {#if learn.lesson || nextPath}
          <h3 class="head">Continue</h3>
          <ul class="cards">
            {#if learn.lesson}{@render card({ id: learn.lesson.id, kind: 'tutorial', title: 'Continue the tutorial', summary: `You are at step ${learn.lesson.at + 1}.` })}{/if}
            {#if nextPath}{@render card({ id: nextPath.id, kind: 'path', title: nextPath.entry?.title ?? '', summary: nextPath.entry?.summary ?? '' }, `${learn.progress(nextPath)[0]} of ${learn.progress(nextPath)[1]} steps viewed`)}{/if}
          </ul>
        {/if}
        <h3 class="head">Learning paths</h3>
        <ul class="cards">
          {#each learn.paths as p (p.id)}
            {@const [seen, all] = learn.progress(p)}
            {@render card({ id: p.id, kind: 'path', title: p.entry?.title ?? '', summary: p.entry?.summary ?? '' }, seen > 0 ? `${seen} of ${all} steps viewed` : `${all} steps`)}
          {/each}
        </ul>
        <h3 class="head">Choosing a method</h3>
        <ul class="cards">{#each entriesOf('methods') as f (f.id)}{@render card(f)}{/each}</ul>
        <h3 class="head">Try a parameter</h3>
        <ul class="cards">{#each entriesOf('demonstrations') as f (f.id)}{@render card(f)}{/each}</ul>
        {#if learn.recent.length > 0}
          <h3 class="head">Recently viewed</h3>
          {@render rows(learn.recent.slice(0, 5), true)}
        {/if}
      </div>
    {:else if learn.section === 'algorithms'}
      <div class="column wide">
        <h2 class="title">Algorithms</h2>
        <p class="lead">{allNodes ? 'Every node of this installation, by category.' : 'Nodes with detailed guidance: how they work, their parameters, typical mistakes and alternatives. Every other node has its reference page as well.'}</p>
        <div class="mt-3 flex gap-1" role="group" aria-label="Show">
          <Button size="xs" variant={allNodes ? 'ghost' : 'secondary'} aria-pressed={!allNodes} onclick={() => (allNodes = false)}>With guidance</Button>
          <Button size="xs" variant={allNodes ? 'secondary' : 'ghost'} aria-pressed={allNodes} onclick={() => (allNodes = true)} data-testid="learn-all-nodes">All nodes{learn.nodes ? ` (${learn.nodes.length})` : ''}</Button>
        </div>
        {#each byTopic(nodes) as [category, all] (category)}
          <h3 class="head">{category}</h3>
          <ul class="cards">{#each all as f (f.id)}{@render card(f)}{/each}</ul>
        {/each}
      </div>
    {:else}
      {@const section = SECTIONS.find((s) => s.id === learn.section)}
      <div class="column wide">
        <h2 class="title">{section?.name}</h2>
        <p class="lead">{section?.about}</p>
        {#each byTopic(entriesOf(learn.section)) as [topic, all] (topic)}
          <h3 class="head">{topic}</h3>
          <ul class="cards">{#each all as f (f.id)}{@render card(f)}{/each}</ul>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .center {
    display: flex;
    height: 100%;
    min-height: 0;
    font-size: var(--text-xs);
    container-type: inline-size;
  }
  .nav {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: 15rem;
    padding: 0.625rem 0.5rem;
    overflow-y: auto;
  }
  .search {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 0.375rem;
    height: 1.875rem;
    padding: 0 0.5rem;
    border-radius: var(--radius-md);
    background: var(--field);
  }
  .search:focus-within {
    outline: 2px solid var(--ring);
  }
  .search.big {
    height: 2.5rem;
    margin-top: 1.25rem;
    padding: 0 0.75rem;
    font-size: var(--text-sm);
  }
  .section {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    width: 100%;
    padding: 0.375rem 0.5rem;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .section:hover,
  .sibling:hover {
    background: var(--accent);
  }
  .section[aria-current] {
    background: var(--chosen);
    font-weight: 600;
  }
  .siblings {
    margin: 0.125rem 0 0.375rem 1.125rem;
    padding-left: 0.625rem;
    border-left: 1px solid var(--border);
  }
  .sibling {
    display: block;
    width: 100%;
    padding: 0.1875rem 0.5rem;
    overflow: hidden;
    border-radius: var(--radius-sm);
    color: var(--muted-foreground);
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sibling[aria-current] {
    color: var(--foreground);
    font-weight: 600;
  }
  .reading {
    flex: 1;
    min-width: 0;
    padding: 1.5rem 2rem 3rem;
    overflow-y: auto;
    border-radius: var(--radius-xl);
    background: var(--panel);
  }
  .column {
    max-width: 46rem;
    margin: 0 auto;
  }
  .column.wide {
    max-width: 60rem;
  }
  .with-outline {
    display: flex;
    gap: 2rem;
    justify-content: center;
  }
  .with-outline > .column {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .toc {
    position: sticky;
    top: 0;
    display: none;
    flex-shrink: 0;
    align-self: flex-start;
    width: 11rem;
    padding-top: 2.5rem;
    color: var(--muted-foreground);
  }
  .toc button {
    padding: 0.125rem 0;
    text-align: left;
  }
  .toc button:hover {
    color: var(--foreground);
  }
  .title {
    font-size: var(--text-base);
    font-weight: 600;
    letter-spacing: -0.01em;
  }
  .lead {
    margin-top: 0.25rem;
    color: var(--muted-foreground);
    font-size: var(--text-sm);
  }
  .head {
    margin: 1.5rem 0 0.5rem;
    font-size: var(--text-sm);
    font-weight: 600;
  }
  .cards {
    display: grid;
    gap: 0.5rem;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
  }
  .card {
    display: block;
    width: 100%;
    height: 100%;
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius-lg);
    background: var(--field);
    text-align: left;
  }
  .card:hover {
    background: var(--accent);
  }
  .rows {
    margin-top: 0.75rem;
  }
  .row {
    display: block;
    width: 100%;
    padding: 0.5rem 0.625rem;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .row:hover {
    background: var(--accent);
  }
  .summary {
    display: -webkit-box;
    margin-top: 0.125rem;
    overflow: hidden;
    color: var(--muted-foreground);
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  @container (min-width: 1180px) {
    .toc {
      display: block;
    }
  }
  @container (max-width: 760px) {
    .nav {
      width: 12rem;
    }
    .reading {
      padding: 1rem 1.25rem 2rem;
    }
  }
</style>
