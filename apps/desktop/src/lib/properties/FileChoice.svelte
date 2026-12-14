<script lang="ts">
  // The files of the project that a property can read, and the way to any other.
  // It lies over what follows, like every list of a property. The files are
  // those of the project index; nothing is looked for here.
  import { Popup } from '$lib/components/ui/popup';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import FolderSearch from '@lucide/svelte/icons/folder-search';
  import { tick } from 'svelte';
  import { join } from '$lib/shell/project.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { takes, type FilePort } from './files';

  let { model, node, names, label, onchoose }: {
    model: AppModel;
    /** The node that reads the file. */
    node: string;
    names: FilePort;
    label: string;
    /** Takes the file, where it is not the property of the node itself that names it. */
    onchoose?: (file: string) => void;
  } = $props();

  const read = (file: string) => (onchoose ? onchoose(file) : void model.readFile(node, names, file));

  /** More are found by writing. */
  const SEEN = 30;

  const project = $derived(model.bench.project);
  const id = $props.id();
  let open = $state(false);
  let wanted = $state('');
  let marked = $state(0);
  let button = $state<HTMLElement>();
  let field = $state<HTMLInputElement>();

  const reads = $derived(new Set(project.filesOf(model.doc?.path ?? null, model.scope, node).map((file) => file.path)));
  const files = $derived.by(() => {
    const words = wanted.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return project.all
      .filter((entry) => takes(names, entry.path) && words.every((w) => `${entry.path} ${entry.name ?? ''}`.toLowerCase().includes(w)))
      .sort((a, b) => Number(reads.has(b.path)) - Number(reads.has(a.path)) || a.path.localeCompare(b.path));
  });
  const seen = $derived(files.slice(0, SEEN));
  const chosen = $derived(Math.min(marked, seen.length - 1));

  async function begin() {
    if (open) return void (open = false);
    // Without a folder there is nothing to choose from here.
    if (project.folder === null) return void other();
    open = true;
    wanted = '';
    marked = 0;
    await tick();
    field?.focus();
  }
  function end(back = false) {
    open = false;
    if (back) button?.focus();
  }
  function choose(path: string) {
    end(true);
    if (project.folder !== null) read(join(project.folder, path));
  }
  async function other() {
    end();
    const path = await model.backend.pickResourcePath(names.suffixes);
    if (path !== null) read(path);
  }
  function key(event: KeyboardEvent) {
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (by !== 0 && seen.length > 0) marked = (chosen + by + seen.length) % seen.length;
    else if (event.key === 'Enter' && seen[chosen]) choose(seen[chosen].path);
    else if (event.key === 'Escape') end(true);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<div class="contents">
  <button class="choose" bind:this={button} aria-haspopup="listbox" aria-expanded={open} aria-label="Select a file for {label}" title="Select a file ({names.suffixes.join(', ')}), or drop a project file here" onclick={begin} data-testid="choose-file-{names.port}"><FolderSearch size={13} /></button>
  {#if open}
    <Popup anchor={button} align="end" role="dialog" label="Select a file for {label}" class="w-80 p-1.5" testid="file-choice" onclose={(why) => end(why === 'escape')}>
      <input
        bind:this={field}
        bind:value={wanted}
        class="ov-field w-full"
        role="combobox"
        aria-expanded="true"
        aria-controls="{id}-files"
        aria-activedescendant={seen[chosen] ? `${id}-${chosen}` : undefined}
        aria-label="Find a file for {label}"
        placeholder="Search project files"
        spellcheck={false}
        oninput={() => (marked = 0)}
        onkeydown={key}
        data-testid="file-wanted"
      />
      <div id="{id}-files" class="mt-1 max-h-56 overflow-y-auto" role="listbox" aria-label="Files for {label}">
        {#each seen as entry, index (entry.path)}
          {@const at = entry.path.lastIndexOf('/')}
          <button
            id="{id}-{index}"
            tabindex="-1"
            role="option"
            aria-selected={index === chosen}
            class="flex w-full items-baseline gap-1.5 rounded-md px-1.5 py-1 text-left hover:bg-accent"
            class:bg-accent={index === chosen}
            title={[entry.name, entry.path, ...(entry.problems ?? []).map((p) => p.message)].filter(Boolean).join('\n')}
            onclick={() => choose(entry.path)}
            data-testid="choice-{entry.path}"
          >
            <span class="max-w-[70%] shrink-0 truncate" class:font-semibold={reads.has(entry.path)}>{entry.path.slice(at + 1)}</span>
            <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">{entry.path.slice(0, Math.max(0, at))}</span>
            {#if entry.problems?.length}<CircleAlert size={12} class="shrink-0 self-center text-destructive" aria-label="has problems" />{/if}
          </button>
        {:else}
          <p class="px-1.5 py-1 text-muted-foreground">{wanted.trim() === '' ? 'The project contains no matching file.' : 'No matching file.'}</p>
        {/each}
        {#if files.length > seen.length}<p class="px-1.5 py-1 text-muted-foreground">{files.length - seen.length} more: write a part of the name.</p>{/if}
      </div>
      <button class="mt-1 w-full rounded-md px-1.5 py-1 text-left text-primary hover:bg-accent" onclick={other} data-testid="other-file">Browse…</button>
    </Popup>
  {/if}
</div>

<style>
  .choose {
    display: grid;
    place-items: center;
    flex: none;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .choose:hover,
  .choose[aria-expanded='true'] {
    background: var(--accent);
    color: var(--foreground);
  }
</style>
