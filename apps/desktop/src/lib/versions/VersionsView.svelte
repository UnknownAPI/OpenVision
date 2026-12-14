<script lang="ts">
  // What of the folder is not committed, what the next commit has, and what
  // came before. Files are said by what they mean; their lines are shown
  // where that is all that is known.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import GitBranch from '@lucide/svelte/icons/git-branch';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import type { ChangedFile } from '$lib/bindings/workbench/ChangedFile';
  import type { FileState } from '$lib/bindings/workbench/FileState';
  import { Button } from '$lib/components/ui/button';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import ConflictReview from './ConflictReview.svelte';
  import Difference from './Difference.svelte';

  let { model }: { model: AppModel } = $props();
  const bench = $derived(model.bench);
  const versions = $derived(bench.versions);
  const status = $derived(versions.status);
  const shown = $derived(model.shell.side === 'versions');
  const here = $derived(bench.project.inside(model.doc?.path ?? null));

  $effect(() => {
    void bench.project.folder;
    if (shown) untrack(() => void versions.load());
  });
  $effect(() => {
    if (versions.past && versions.status && versions.commits === null) untrack(() => void versions.history());
  });

  const SIGNS: Record<FileState, [string, string]> = {
    added: ['+', 'new'],
    modified: ['~', 'changed'],
    deleted: ['−', 'gone'],
    renamed: ['→', 'renamed'],
    retyped: ['~', 'of another kind'],
  };
  const name = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  const folder = (path: string) => (path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '');
  const when = (date: string) => new Date(date).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  const workflow = (path: string) => path.endsWith('.ovflow.json');
  const there = (path: string) => bench.project.all.some((e) => e.path === path);
  /** Files that would be committed although the project finds something wrong with them. */
  const doubtful = $derived(versions.staged.filter((f) => bench.project.all.some((e) => e.path === f.path && (e.problems?.length ?? 0) > 0)));
</script>

{#snippet file(f: ChangedFile, staged: boolean)}
  {@const state = (staged ? f.staged : f.untracked ? 'added' : f.unstaged) ?? 'modified'}
  {@const from = staged ? 'head' : 'index'}
  {@const to = staged ? 'index' : 'working'}
  {@const key = `${f.path} ${from} ${to}`}
  <li>
    <div class="row" data-testid="{staged ? 'staged' : 'changed'}-{f.path}">
      <button
        class="flex min-w-0 flex-1 items-center gap-1.5 text-left"
        aria-expanded={versions.looked?.key === key}
        title="{f.path}: {SIGNS[state][1]}{f.from && staged ? `, was ${f.from}` : ''}"
        onclick={() => versions.look(f.path, from, to, staged ? (f.from ?? null) : null)}
        data-testid="look-{staged ? 'staged' : 'changed'}-{f.path}"
      >
        <span class="w-3 shrink-0 text-center font-mono text-muted-foreground" aria-hidden="true">{SIGNS[state][0]}</span>
        <span class="truncate" class:line-through={state === 'deleted'}>{name(f.path)}</span><span class="sr-only">{SIGNS[state][1]}</span>
        <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">{folder(f.path)}</span>
      </button>
      <button class="act" title={staged ? 'Leave it out of the next commit' : 'Into the next commit'} aria-label="{staged ? 'Leave out' : 'Stage'} {name(f.path)}" onclick={() => versions.stage([f], !staged)} data-testid="{staged ? 'unstage' : 'stage'}-{f.path}">
        {#if staged}<Minus class="size-3.5" />{:else}<Plus class="size-3.5" />{/if}
      </button>
    </div>
    {#if versions.looked?.key === key}
      <Difference looked={versions.looked} oncompare={workflow(f.path) && (state === 'modified' || state === 'renamed') && there(f.path) ? () => versions.compareInGraph(f.path, 'head', 'the last commit', f.from ?? null) : null} />
    {/if}
  </li>
{/snippet}

<section class="flex h-full min-h-0 flex-col text-xs" aria-label="Versions" data-testid="versions">
  {#if bench.project.folder === null}
    <div class="ov-text flex flex-col items-start gap-2 p-4 text-muted-foreground">
      <p>What changed in a folder since its last commit, and what was before. Open the folder first.</p>
      <Button variant="outline" size="sm" onclick={() => bench.project.choose()}>Open folder…</Button>
    </div>
  {:else if versions.conflict}
    <ConflictReview {versions} />
  {:else}
    <header class="flex shrink-0 items-center gap-1.5 pr-2 pb-1 pl-4">
      {#if status}
        <GitBranch class="size-3.5 shrink-0 text-muted-foreground" />
        <button class="min-w-0 truncate text-left font-semibold" title="{status.root}: show the branches" aria-expanded={versions.branches !== null} onclick={() => (versions.branches ? (versions.branches = null) : versions.loadBranches())} data-testid="branch">{status.branch ?? `at ${status.head?.slice(0, 7)}, on no branch`}</button>
        {#if status.upstream && (status.ahead || status.behind)}
          <span class="shrink-0 text-[11px] text-muted-foreground" title="Compared with {status.upstream} as it was last fetched" data-testid="ahead">{[status.ahead && `${status.ahead} ahead`, status.behind && `${status.behind} behind`].filter(Boolean).join(', ')}</span>
        {/if}
      {:else}<span class="min-w-0 truncate font-semibold">{bench.project.name}</span>{/if}
      <Button class="ml-auto" variant="ghost" size="icon-sm" title="Look again" aria-label="Look again" onclick={() => versions.load()}><RefreshCw class={versions.loading ? 'animate-spin motion-reduce:animate-none' : ''} /></Button>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto pb-4" use:scrolled={[bench.project.memory, 'versions']}>
      {#if versions.error}<p class="ov-text mx-3 mb-1 rounded-md bg-field p-2 whitespace-pre-wrap text-destructive" role="alert" data-testid="versions-error">{versions.error}</p>{/if}
      {#if versions.without}
        <p class="ov-text px-4 py-2 text-muted-foreground" data-testid="versions-without">
          {#if versions.without[0] === 'no-repository'}This folder is in no git repository. Everything else works without one; <code>git init</code> in the folder makes it one.{:else}{versions.without[1]}{/if}
        </p>
      {/if}
      {#if versions.branches}
        <ul class="px-3 pb-2" aria-label="Branches" data-testid="branches">
          {#each versions.branches as b (b.name)}
            <li class="flex items-baseline gap-2 px-1 py-0.5" title="{b.subject} ({when(b.date)})"><span class="truncate" class:font-semibold={b.current}>{b.name}</span><span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">{b.current ? 'this one' : b.subject}</span></li>
          {/each}
        </ul>
      {/if}
      {#if status}
        {#if status.underway}
          <p class="ov-text mx-3 my-1 rounded-md bg-field p-2" role="status" data-testid="underway">
            A {status.underway.replaceAll('_', '-')} is not finished. {versions.conflicted.length > 0 ? 'Decide about the files below, then stage them.' : 'It is finished or given up with git.'}
          </p>
        {/if}
        {#if versions.conflicted.length > 0}
          <div class="head"><h3>Changed by both sides</h3></div>
          <ul class="px-2" data-testid="conflicted">
            {#each versions.conflicted as f (f.path)}
              <li class="row">
                <span class="min-w-0 flex-1 truncate pl-1" title={f.path}>{name(f.path)}</span>
                {#if workflow(f.path)}<Button size="xs" variant="outline" onclick={() => versions.review(f.path)} data-testid="review-{f.path}">Decide…</Button>{/if}
                <button class="act shown" title="It is decided: into the next commit" aria-label="Stage {name(f.path)}" onclick={() => versions.stage([f], true)} data-testid="stage-{f.path}"><Plus class="size-3.5" /></button>
              </li>
            {/each}
          </ul>
        {/if}

        {#if versions.staged.length > 0}
          <div class="head"><h3>In the next commit</h3><button class="all" onclick={() => versions.stage(versions.staged, false)}>leave all out</button></div>
          <ul class="px-2" data-testid="staged">
            {#each versions.staged as f (f.path)}{@render file(f, true)}{/each}
          </ul>
          <form
            class="flex flex-col gap-1.5 px-3 pt-2"
            onsubmit={(event) => {
              event.preventDefault();
              void versions.commitStaged();
            }}
          >
            <input class="field" aria-label="What the commit does, in a line" placeholder="What it does, in a line" bind:value={versions.subject} oninput={() => (versions.written = true)} data-testid="commit-subject" />
            <textarea class="field min-h-14 resize-y" rows={Math.min(8, Math.max(2, versions.body.split('\n').length))} aria-label="More about the commit" placeholder="Why, if it is not plain" bind:value={versions.body} oninput={() => (versions.written = true)} data-testid="commit-body"></textarea>
            {#if status.staged_elsewhere.length > 0}
              <p class="ov-text text-[11px] text-warning" data-testid="staged-elsewhere">Also staged, outside this folder, and so in the commit: {status.staged_elsewhere.join(', ')}</p>
            {/if}
            {#if doubtful.length > 0}<p class="ov-text text-[11px] text-warning">With problems: {doubtful.map((f) => name(f.path)).join(', ')}</p>{/if}
            <div class="flex items-center gap-2">
              <Button size="xs" type="submit" disabled={versions.committing || versions.subject.trim() === '' || versions.conflicted.length > 0} data-testid="commit">{versions.committing ? 'Committing…' : `Commit${status.branch ? ` to ${status.branch}` : ''}`}</Button>
              {#if versions.written}<button type="button" class="all" title="The proposal from what is staged, instead of what is written" onclick={() => versions.propose()} data-testid="propose">propose again</button>{/if}
            </div>
          </form>
        {/if}

        <div class="head">
          <h3>Changed</h3>
          {#if versions.changed.length > 1}<button class="all" onclick={() => versions.stage(versions.changed, true)} data-testid="stage-all">stage all</button>{/if}
        </div>
        {#if versions.unsaved.length > 0}<p class="ov-text px-4 pb-1 text-[11px] text-warning" data-testid="versions-unsaved">Not saved, so not counted here: {versions.unsaved.join(', ')}</p>{/if}
        <ul class="px-2" data-testid="changed">
          {#each versions.changed as f (f.path)}{@render file(f, false)}{/each}
        </ul>
        {#if versions.changed.length === 0}<p class="px-4 pb-1 text-muted-foreground">{versions.staged.length + versions.conflicted.length > 0 ? 'Nothing else.' : 'Everything is as in the last commit.'}</p>{/if}

        <details class="mt-2" bind:open={versions.past} data-testid="history">
          <summary class="flex items-center gap-1 px-3 py-1 font-semibold"><ChevronRight size={13} class="transition-[rotate] duration-[var(--motion-press)] {versions.past ? 'rotate-90' : ''}" />History</summary>
          {#if versions.of}
            <p class="flex items-center gap-1 px-4 pb-1 text-[11px] text-muted-foreground"><span class="min-w-0 truncate">Commits of {versions.of}</span><button aria-label="Commits of everything" title="Commits of everything" onclick={() => versions.history(null)} data-testid="history-of-all"><X class="size-3" /></button></p>
          {:else if here}
            <p class="px-4 pb-1"><button class="all" onclick={() => versions.history(here)} data-testid="history-of-this">only those of {name(here)}</button></p>
          {/if}
          <ul class="px-2">
            {#each versions.commits ?? [] as c (c.id)}
              <li>
                <button class="block w-full rounded-md px-1.5 py-1 text-left hover:bg-accent" aria-expanded={versions.commit?.id === c.id} onclick={() => versions.open(c.id)} data-testid="commit-{c.id}">
                  <span class="block truncate">{c.subject}</span>
                  <span class="block truncate text-[11px] text-muted-foreground"><span class="font-mono">{c.id.slice(0, 7)}</span> {c.author}, {when(c.date)}</span>
                </button>
                {#if versions.commit?.id === c.id}
                  <div class="ov-text pb-1.5 pl-3">
                    {#if c.body}<p class="py-1 whitespace-pre-wrap text-muted-foreground">{c.body}</p>{/if}
                    <ul>
                      {#each versions.commit.files ?? [] as f (f.path)}
                        {@const parent = c.parents[0]}
                        {@const key = `${f.path} ${parent ?? ''} ${c.id}`}
                        <li>
                          <div class="row">
                            <button class="flex min-w-0 flex-1 items-center gap-1.5 text-left" disabled={!parent} aria-expanded={versions.looked?.key === key} title="{f.path}: {SIGNS[f.state][1]}" onclick={() => parent && versions.look(f.path, parent, c.id, f.from ?? null)} data-testid="committed-{f.path}">
                              <span class="w-3 shrink-0 text-center font-mono text-muted-foreground" aria-hidden="true">{SIGNS[f.state][0]}</span><span class="truncate">{name(f.path)}</span><span class="sr-only">{SIGNS[f.state][1]}</span>
                            </button>
                            {#if workflow(f.path) && f.state !== 'deleted' && there(f.path)}
                              <button class="all shrink-0" title="Open the workflow as it is now; the graph marks what is not as in this commit, and each difference can be made as it was" onclick={() => versions.compareInGraph(f.path, c.id, `commit ${c.id.slice(0, 7)}`)} data-testid="now-and-{f.path}">compare with now</button>
                            {/if}
                          </div>
                          {#if versions.looked?.key === key}<Difference looked={versions.looked} />{/if}
                        </li>
                      {/each}
                    </ul>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          {#if versions.commits?.length === 0}<p class="px-4 text-muted-foreground">No commit yet.</p>{/if}
          {#if versions.more}<button class="all px-4 py-1" onclick={() => versions.history(versions.of, true)}>older ones</button>{/if}
        </details>
      {/if}
    </div>
  {/if}
</section>

<style>
  summary {
    cursor: default;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    min-height: 1.75rem;
    padding: 0.125rem 0.375rem;
    border-radius: var(--radius-md);
  }
  .row:hover {
    background: var(--accent);
  }
  .act {
    flex: none;
    padding: 0.25rem;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
    opacity: 0.55;
  }
  .row:hover .act,
  .act.shown,
  .act:focus-visible {
    opacity: 1;
  }
  .act:hover {
    background: var(--field);
    color: var(--foreground);
  }
  .head {
    display: flex;
    align-items: baseline;
    padding: 0.5rem 1rem 0.25rem;
  }
  .head h3 {
    flex: 1;
    font-weight: 600;
  }
  .all {
    color: var(--muted-foreground);
    font-size: 11px;
    font-weight: 400;
  }
  .all:hover {
    color: var(--foreground);
    text-decoration: underline;
  }
  .field {
    width: 100%;
    padding: 0.3125rem 0.5rem;
    border-radius: var(--radius-md);
    background: var(--field);
    user-select: text;
  }
  .field:focus {
    outline: 2px solid var(--ring);
    outline-offset: -1px;
  }
</style>
