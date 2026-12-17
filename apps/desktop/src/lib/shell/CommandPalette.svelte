<script lang="ts">
  // One list for everything that can be done, opened or gone to: commands, open
  // workflows, files of the project, nodes of the graph and nodes to add. What
  // was done last stands first while nothing is typed.
  import Search from '@lucide/svelte/icons/search';
  import { onMount } from 'svelte';
  import { fileName } from '$lib/format';
  import { carry } from '$lib/graph/carry.svelte';
  import { allCommands, can, shownKeys } from './commands';
  import { best, type Named } from './find';
  import type { Workbench } from './workbench.svelte';

  let { bench }: { bench: Workbench } = $props();

  interface Entry extends Named {
    id: string;
    group: string;
    keys?: string;
    on?: boolean;
    run: () => unknown;
  }
  const RECENT = 'palette.recent';
  const MOST = 40;

  let query = $state('');
  let at = $state(0);
  let list: HTMLElement | undefined = $state();
  let field: HTMLInputElement;
  const before = document.activeElement as HTMLElement | null;
  const recent = $derived(bench.shell.memory.get(RECENT, '').split('\n').filter(Boolean));

  const commands = $derived<Entry[]>(allCommands(bench)
    .filter((c) => c.id !== 'go.anything' && can(bench, c))
    .map((c) => ({ id: c.id, name: c.name, also: `${c.also ?? ''} ${c.group}`, group: c.group, keys: shownKeys(bench.shell, c), ...(c.on ? { on: c.on(bench) } : {}), run: () => c.run(bench) })));
  const open = $derived<Entry[]>(bench.documents.length < 2 ? [] : bench.documents.map((m) => ({ id: `tab ${m.id}`, name: fileName(m.doc?.path ?? null), also: m.doc?.path ?? '', group: 'Open', run: () => bench.show(m) })));
  const files = $derived<Entry[]>(
    bench.project.all
      .filter((e) => e.category === 'workflow' || e.category === 'resource' || e.category === 'dataset')
      .map((e) => ({ id: `file ${e.path}`, name: e.path.split('/').pop()!, also: `${e.path} ${e.name ?? ''} ${e.category}`, group: e.path.includes('/') ? e.path.slice(0, e.path.lastIndexOf('/')) : bench.project.name, run: () => bench.project.open(e) })),
  );
  const model = $derived(bench.active);
  const atWork = $derived(!bench.studio.open && !bench.data.open && !bench.learn.center);
  const nodes = $derived<Entry[]>(atWork ? model.graph.nodes.map((n) => ({ id: `node ${n.id}`, name: n.id, also: n.data.title, group: 'In this graph', run: () => model.focusNode(n.id) })) : []);
  const kinds = $derived<Entry[]>(atWork ? (model.catalog?.nodes ?? []).map(({ definition: d }) => ({ id: `add ${d.id}`, name: `Add ${d.display_name}`, also: `${d.id} ${d.category ?? ''}`, group: 'Node', run: () => carry.add({ kind: 'node', id: d.id, name: d.display_name, definition: d }, model) })) : []);

  const lessons = $derived<Entry[]>((bench.learn.index ?? []).map((l) => ({ id: `learn ${l.id}`, name: l.title, also: l.summary, group: 'Learn', run: () => bench.learn.open(l.id) })));

  const found = $derived.by<Entry[]>(() => {
    const text = query.trim();
    if (text.startsWith('>')) return best(text.slice(1), commands, 100);
    if (text.startsWith('?')) return best(text.slice(1), lessons, 100);
    if (text.startsWith('@')) return best(text.slice(1), nodes, 100);
    if (text) return best(text, [...open, ...files, ...commands, ...nodes, ...kinds, ...lessons], MOST);
    const all = new Map([...open, ...files, ...commands].map((entry) => [entry.id, entry]));
    const last = recent.flatMap((id) => all.get(id) ?? []);
    return [...new Set([...last, ...open, ...files.slice(0, 6), ...commands])].slice(0, MOST);
  });

  onMount(() => {
    field.focus();
    void bench.learn.loadIndex();
    if (bench.project.folder !== null && bench.project.entries === null) void bench.project.load();
  });

  function choose(entry: Entry | undefined) {
    if (!entry) return;
    bench.shell.memory.set(RECENT, [entry.id, ...recent.filter((id) => id !== entry.id)].slice(0, 12).join('\n').slice(0, 480));
    close();
    void entry.run();
  }
  function close() {
    bench.shell.palette = false;
    before?.focus?.({ preventScroll: true });
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') close();
    else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      at = (at + (event.key === 'ArrowDown' ? 1 : -1) + found.length) % Math.max(1, found.length);
      list?.children[at]?.scrollIntoView({ block: 'nearest' });
    } else if (event.key === 'Enter' && found[at]) choose(found[at]);
    else if (event.key === 'Tab') field.focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<div class="fixed inset-0 z-50" role="presentation" onpointerdown={close}></div>
<div class="ov-float box" role="dialog" aria-label="Command palette" data-testid="palette">
  <label class="flex h-12 items-center gap-2 px-3.5 text-muted-foreground">
    <Search size={15} />
    <input
      class="min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none"
      placeholder="Search commands, files and nodes"
      aria-label="Command palette"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant="palette-{at}"
      spellcheck="false"
      bind:this={field}
      bind:value={query}
      oninput={() => (at = 0)}
      onkeydown={key}
      data-testid="palette-query"
    />
  </label>
  <div class="max-h-[min(380px,60vh)] overflow-y-auto px-2 pb-2" id="palette-list" role="listbox" aria-label="Found" bind:this={list}>
    {#each found as entry, i (entry.id)}
      <button class="item" class:at={i === at} id="palette-{i}" role="option" aria-selected={i === at} tabindex="-1" onpointermove={() => (at = i)} onclick={() => choose(entry)} data-testid="palette-item">
        <span class="min-w-0 flex-1 truncate">{entry.name}{#if entry.on}<span class="text-muted-foreground"> · on</span>{/if}</span>
        <span class="max-w-[45%] truncate text-muted-foreground">{entry.group}</span>
        {#if entry.keys}<span class="ov-key">{entry.keys}</span>{/if}
      </button>
    {:else}
      <p class="px-2 py-3 text-muted-foreground">No matches.</p>
    {/each}
  </div>
</div>

<style>
  .box {
    position: fixed;
    z-index: 51;
    top: 84px;
    left: 50%;
    width: min(580px, calc(100vw - 32px));
    margin-left: max(-290px, calc(-50vw + 16px));
    overflow: hidden;
    font-size: var(--text-xs);
    transition:
      opacity var(--motion-menu) var(--ease),
      translate var(--motion-menu) var(--ease);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: calc(var(--spacing) * 8);
    padding: 0 8px;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .item.at {
    background: var(--chosen);
  }
  .item:active {
    background: var(--pressed);
  }
  /* In by a transition: Escape while it comes takes it away from where it is. */
  @starting-style {
    .box {
      opacity: 0;
      translate: 0 -6px;
    }
  }
</style>
