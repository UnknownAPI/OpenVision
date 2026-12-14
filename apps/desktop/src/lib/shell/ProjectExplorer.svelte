<script lang="ts">
  // The folder one works in: its files by folder, what is wrong with them and
  // who uses them. The service looks and judges; this shows its answer.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import Database from '@lucide/svelte/icons/database';
  import File from '@lucide/svelte/icons/file';
  import FlaskConical from '@lucide/svelte/icons/flask-conical';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Image from '@lucide/svelte/icons/image';
  import Plus from '@lucide/svelte/icons/plus';
  import Link2 from '@lucide/svelte/icons/link-2';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import Package from '@lucide/svelte/icons/package';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Search from '@lucide/svelte/icons/search';
  import Workflow from '@lucide/svelte/icons/workflow';
  import { tick, untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import type { Category } from '$lib/bindings/Category';
  import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
  import type { AppModel } from '$lib/state/app.svelte';
  import More from '$lib/data/More.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import { itemOf } from '$lib/properties/files';
  import { scrolled } from './kept';
  import { treeOf, type Branch } from './tree';

  let { model }: { model: AppModel } = $props();
  const bench = $derived(model.bench);
  const project = $derived(model.bench.project);

  const SIGNS: Record<Category, typeof File> = { workflow: Workflow, resource: Package, dataset: Database, test: ListChecks, evidence: FlaskConical, image: Image, other: File };
  /** The same signs as in the list. */
  const KINDS: [Category | 'problems', string, typeof File][] = [
    ['workflow', 'Workflows', Workflow],
    ['resource', 'Models, patterns, calibrations', Package],
    ['dataset', 'Datasets', Database],
    ['test', 'Tests', ListChecks],
    ['evidence', 'Studies and trainings', FlaskConical],
    ['image', 'Images', Image],
    ['problems', 'With problems', CircleAlert],
  ];
  const QUERY = 'project.query';

  $effect(() => {
    void project.folder;
    untrack(() => {
      if (project.sought === null) project.query = project.memory.get(QUERY, '');
      if (project.folder !== null && project.entries === null) void project.load();
    });
  });

  let waits: ReturnType<typeof setTimeout> | undefined;
  function typed() {
    project.memory.set(QUERY, project.query);
    clearTimeout(waits);
    waits = setTimeout(() => void project.load(), 150);
  }
  const chosen = $derived(project.problems ? 'problems' : project.category);
  /** Only this kind; chosen again, all of them. */
  function kind(of: Category | 'problems') {
    const on = of !== chosen;
    project.problems = on && of === 'problems';
    project.category = on && of !== 'problems' ? of : null;
    void project.load();
  }

  const searched = $derived(project.query.trim() !== '' || project.category !== null || project.problems);
  // Folders that were closed or opened by hand; the first level is open by itself.
  let folds = $state<Record<string, boolean>>({});
  const opened = (branch: Branch) => searched || (folds[branch.path] ?? project.memory.get(`fold:${branch.path}`, branch.depth === 0));
  function fold(branch: Branch) {
    const next = !opened(branch);
    folds[branch.path] = next;
    project.memory.set(`fold:${branch.path}`, next);
  }
  let rows = $state<HTMLElement>();
  $effect(() => {
    const { sought } = project;
    if (sought === null || !rows) return;
    folds = {};
    void tick().then(() => {
      const row = rows?.querySelector<HTMLElement>(`[data-testid="file-${CSS.escape(sought.path)}"]`);
      row?.scrollIntoView({ block: 'nearest' });
      row?.focus();
      if (project.sought === sought) project.sought = null;
    });
  });
  const tree = $derived(treeOf(project.entries ?? []));
  const here = $derived(project.inside(model.doc?.path ?? null));
  const open = $derived(new Set(bench.documents.map((d) => project.inside(d.doc?.path ?? null))));

  /** The name is what one wants to change, not the folder or the ending. */
  function ready(field: HTMLInputElement) {
    const from = field.value.lastIndexOf('/') + 1;
    const ending = field.value.indexOf('.', from);
    field.focus();
    field.setSelectionRange(from, ending < 0 ? field.value.length : ending);
  }
  let made = $state('');
  let refused = $state<string | null>(null);
  async function create(kind: 'workflow' | 'dataset') {
    refused = await project.create(kind, made);
    if (refused === null) made = '';
  }
  let planned: ReturnType<typeof setTimeout> | undefined;

  /** What can be seen, in order: as far as the arrow keys go. */
  function key(event: KeyboardEvent) {
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const now = (event.target as HTMLElement).closest<HTMLElement>('[role=treeitem]');
    if (!now) return;
    if (event.key === 'F2' && now.dataset.path) {
      event.preventDefault();
      void project.rename(now.dataset.path);
      return;
    }
    if (by !== 0) {
      event.preventDefault();
      const all = [...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role=treeitem]')];
      all[all.indexOf(now) + by]?.focus();
    } else if ((event.key === 'ArrowRight' && now.ariaExpanded === 'false') || (event.key === 'ArrowLeft' && now.ariaExpanded === 'true')) {
      event.preventDefault();
      now.click();
    }
  }
</script>

<section class="flex h-full min-h-0 flex-col" data-testid="project-explorer">
  {#if project.folder === null}
    <div class="flex flex-col items-start gap-2 p-4 text-xs text-muted-foreground">
      <p>The workflows, models, calibrations, datasets and images of a folder, what is wrong with them and what uses what.</p>
      <Button variant="outline" size="sm" onclick={() => project.choose()} data-testid="open-folder"><FolderOpen />Open folder…</Button>
    </div>
  {:else}
    <div class="flex shrink-0 items-center gap-1 pr-2 pl-4">
      <button class="min-w-0 flex-1 truncate py-1 text-left text-xs font-semibold" title="{project.folder}: choose another folder" onclick={() => project.choose()} data-testid="project-name">{project.name}</button>
      <More testid="project-create" label="New in this folder" icon={Plus} stays>
        <form
          class="flex flex-col gap-1.5 p-1"
          onsubmit={(event) => {
            event.preventDefault();
            void create('workflow');
          }}
        >
          <Input class="h-7 text-xs" placeholder="name, or folder/name" aria-label="Name of what is new" bind:value={made} oninput={() => (refused = null)} spellcheck={false} data-testid="create-name" />
          {#if refused}<p class="ov-text text-[11px] text-destructive" role="alert" data-testid="create-refused">{refused}</p>{/if}
          <div class="flex gap-1">
            <Button size="xs" type="submit" disabled={made.trim() === ''} data-testid="create-workflow">Workflow</Button>
            <Button size="xs" variant="outline" disabled={made.trim() === ''} onclick={() => create('dataset')} data-testid="create-dataset">Dataset</Button>
          </div>
        </form>
      </More>
      <Button variant="ghost" size="icon-sm" title="Look again" aria-label="Look again" onclick={() => project.load()}><RefreshCw class={project.loading ? 'animate-spin' : ''} /></Button>
    </div>
    <div class="relative px-3 pb-1.5">
      <Search class="pointer-events-none absolute top-[9px] left-5.5 size-3.5 text-muted-foreground" />
      <Input class="h-8 rounded-[10px] pl-8 text-xs" placeholder="Files, functions, node types" aria-label="Search the project" bind:value={project.query} oninput={typed} spellcheck={false} data-testid="project-query" />
    </div>
    <div class="flex shrink-0 gap-0.5 px-3 pb-1.5" role="group" aria-label="Only one kind of file">
      {#each KINDS as [of, name, Sign] (of)}
        <button class="flex h-6 flex-1 items-center justify-center rounded-md {of === chosen ? 'bg-chosen text-primary' : 'text-muted-foreground hover:bg-accent hover:text-foreground'}" title={name} aria-label={name} aria-pressed={of === chosen} onclick={() => kind(of)} data-testid="project-kind-{of}"><Sign size={14} /></button>
      {/each}
    </div>
    <div class="min-h-0 flex-1 overflow-y-auto px-2 pb-3 text-xs" use:scrolled={[project.memory, 'project']}>
      {#if project.error}<p class="ov-text px-2 py-1 text-destructive" role="alert">{project.error}</p>{/if}
      <!-- svelte-ignore a11y_interactive_supports_focus -->
      <div role="tree" aria-label="Files of the project" onkeydown={key} bind:this={rows}>
        {@render branch(tree)}
      </div>
      {#if project.entries?.length === 0 && !project.error}<p class="px-2 py-2 text-muted-foreground">{searched ? 'Nothing in this folder is like that.' : 'Nothing here that OpenVision knows.'}</p>{/if}
      {#if project.total > (project.entries?.length ?? 0)}<p class="px-2 py-2 text-muted-foreground">{project.entries?.length} of {project.total}: search for the others.</p>{/if}
      {#if project.tied.length > 0 && !searched}
        <details class="mt-2 px-2 text-muted-foreground" data-testid="project-tied">
          <summary class="cursor-pointer">{project.tied.length === 1 ? 'One file needs' : `${project.tied.length} files need`} something outside this folder</summary>
          <p class="ov-text py-1">Copied to another place or computer, they do not find it. Put it into the folder and name it from there.</p>
          {#each project.tied as entry (entry.path)}<button class="block max-w-full truncate hover:text-foreground hover:underline" title={entry.references.filter((r) => r.outside).map((r) => r.path).join('\n')} onclick={() => project.reveal(entry.path)}>{entry.path}</button>{/each}
        </details>
      {/if}
      {#if project.truncated}<p class="px-2 py-2 text-warning">The folder has more files than are looked at.</p>{/if}
    </div>
  {/if}
</section>

{#snippet branch(of: Branch)}
  {#each of.folders as folder (folder.path)}
    {@const isOpen = opened(folder)}
    <button class="row" style:padding-left="{folder.depth * 14 + 4}px" role="treeitem" aria-selected="false" aria-expanded={isOpen} onclick={() => fold(folder)} data-testid="folder-{folder.path}">
      <ChevronRight size={13} class="shrink-0 text-muted-foreground transition-[rotate] duration-[var(--motion-press)] {isOpen ? 'rotate-90' : ''}" /><span class="truncate">{folder.name}</span>
    </button>
    {#if isOpen}{@render branch(folder)}{/if}
  {/each}
  {#each of.files as entry (entry.path)}{@render file(entry, of.depth + 1)}{/each}
{/snippet}

{#snippet file(entry: ProjectEntry, depth: number)}
  {@const Sign = SIGNS[entry.category]}
  {@const name = entry.path.split('/').pop()}
  {@const changed = model.bench.versions.byPath.get(entry.path)}
  {@const item = itemOf(model.filePorts, project.folder, entry)}
  <div class="group relative">
    <button
      class="row"
      class:on={entry.path === here}
      style:padding-left="{depth * 14 + 4}px"
      role="treeitem"
      aria-selected={entry.path === here}
      title={[entry.name, entry.path, ...(entry.problems ?? []).map((p) => p.message)].filter(Boolean).join('\n')}
      onpointerdown={(event) => item && carry.press(event, item, model)}
      onclick={(event) => {
        // The end of a drag is no click.
        if (event.detail > 0 && item && carry.moved) return;
        void project.open(entry);
      }}
      data-path={entry.path}
      data-testid="file-{entry.path}"
    >
      <Sign size={14} class="shrink-0 text-muted-foreground" />
      <span class="truncate" class:font-semibold={open.has(entry.path)}>{name}</span>
      {#if changed}<span class="size-1.5 shrink-0 rounded-full {changed.conflicted ? 'bg-destructive' : 'bg-primary'}" title={changed.conflicted ? 'Changed by both sides of a merge' : changed.untracked ? 'Not in version control yet' : 'Not as in the last commit'} data-testid="uncommitted-{entry.path}"></span><span class="sr-only">, not as committed</span>{/if}
      {#if entry.problems?.length}<CircleAlert size={13} class="shrink-0 text-destructive" aria-label="{entry.problems.length} problems" />{/if}
    </button>
    {#if item}<button class="users add" title="Read it in the graph shown" aria-label="Read {name} in the graph" onclick={() => carry.add(item, model)} data-testid="use-{entry.path}"><Plus size={13} /></button>{/if}
    <button class="users" class:shown={project.usage?.path === entry.path} title="What is wrong with it, what uses it, another name" aria-label="About {name}" aria-expanded={project.usage?.path === entry.path} onclick={() => project.showUsers(entry.path)}><Link2 size={13} /></button>
  </div>
  {#if project.usage?.path === entry.path}
    {@const { used_by: users, may_concern: concerned } = project.usage.usage}
    <div class="ov-text mb-1 pr-2 text-[11px] text-muted-foreground" style:padding-left="{depth * 14 + 24}px" data-testid="file-users">
      {#each entry.problems ?? [] as problem, i (i)}<p class="text-destructive">{problem.message}</p>{/each}
      {#each entry.references.filter((r) => r.missing) as missing (missing.path + missing.from)}<p class="text-destructive">{missing.from} names {missing.path}, which is not there.</p>{/each}
      {#each entry.references.filter((r) => r.outside && !r.missing) as away (away.path + away.from)}<p class="text-warning">{away.from} names {away.path} by its full path or outside the folder: elsewhere it is not found.</p>{/each}
      {#if project.renaming?.path === entry.path}
        {@const { plan } = project.renaming}
        <form
          class="my-1 flex flex-col gap-1"
          onsubmit={(event) => {
            event.preventDefault();
            void project.finishRename();
          }}
        >
          <input
            class="h-7 w-full rounded-md bg-field px-1.5 font-mono text-[11px] text-foreground outline-none focus:ring-1 focus:ring-ring"
            aria-label="New name of {name}"
            spellcheck="false"
            use:ready
            bind:value={project.renaming.to}
            oninput={() => {
              clearTimeout(planned);
              planned = setTimeout(() => void project.planRename(), 150);
            }}
            onkeydown={(event) => {
              event.stopPropagation();
              if (event.key === 'Escape') project.renaming = null;
            }}
            data-testid="rename-to"
          />
          {#if plan && plan.refused.length > 0}
            {#each plan.refused as reason, i (i)}<p class="text-destructive">{reason.message}</p>{/each}
          {:else if project.unsaved.length > 0}
            <p class="text-warning">Save first: {project.unsaved.join(', ')}</p>
          {:else if plan}
            <p data-testid="rename-plan">
              {#if plan.changes.length > 0}Also changed, so that nothing is lost: {plan.changes.map((c) => c.path.split('/').pop()).join(', ')}.{:else}No other file changes.{/if}
              {#if plan.records.length > 0}Records keep the old name: {plan.records.map((r) => r.split('/').pop()).join(', ')}.{/if}
            </p>
          {/if}
          <div class="flex gap-1">
            <Button type="submit" size="xs" disabled={!plan || plan.refused.length > 0 || project.unsaved.length > 0} data-testid="rename-done">Rename</Button>
            <Button variant="ghost" size="xs" onclick={() => (project.renaming = null)}>Cancel</Button>
          </div>
        </form>
      {/if}
      {#if users.length > 0}<div>Used by</div>{/if}
      {#each users as user, i (i)}
        <button class="block max-w-full truncate hover:text-foreground hover:underline" title={user.path} onclick={() => { const found = project.all.find((e) => e.path === user.path); if (found) void project.open(found); }}>{user.path.split('/').pop()}</button>
      {:else}Nothing here uses it.{/each}
      {#if concerned.length > users.length}<div>A change may concern {concerned.length} files.</div>{/if}
      {#if project.renaming?.path !== entry.path}<button class="mt-0.5 underline decoration-dotted underline-offset-2 hover:text-foreground" title="Another name or folder; what names it is changed along (F2)" onclick={() => project.rename(entry.path)} data-testid="rename">Rename or move</button>{/if}
    </div>
  {/if}
{/snippet}

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    height: calc(var(--spacing) * 6.75);
    padding-right: 28px;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .row:hover {
    background: var(--accent);
  }
  .row.on {
    background: var(--chosen);
  }
  .users {
    position: absolute;
    right: 4px;
    top: 4px;
    padding: 3px;
    border-radius: 6px;
    color: var(--muted-foreground);
    opacity: 0;
  }
  .add {
    right: 24px;
  }
  .group:hover .row {
    padding-right: 46px;
  }
  .group:hover .users,
  .users:focus-visible,
  .users.shown {
    opacity: 1;
  }
  .users:hover {
    color: var(--foreground);
    background: var(--accent);
  }
</style>
