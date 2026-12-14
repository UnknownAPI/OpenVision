<script lang="ts">
  // What is done with the open file, and what is known of it. The list is there
  // while it is closed, only not shown: what it says can be read at any time.
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import FileInput from '@lucide/svelte/icons/file-input';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import FolderTree from '@lucide/svelte/icons/folder-tree';
  import GitCompareArrows from '@lucide/svelte/icons/git-compare-arrows';
  import LayoutTemplate from '@lucide/svelte/icons/layout-template';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import Moon from '@lucide/svelte/icons/moon';
  import Save from '@lucide/svelte/icons/save';
  import SaveAll from '@lucide/svelte/icons/save-all';
  import ScanSearch from '@lucide/svelte/icons/scan-search';
  import Sun from '@lucide/svelte/icons/sun';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import StatusBar from '$lib/panels/StatusBar.svelte';
  import { can, command, shownKeys, withKeys } from '$lib/shell/commands';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const doc = $derived(model.doc);
  let open = $state(false);
  let host: HTMLElement;
  let opener: HTMLButtonElement;
  let list: HTMLElement;

  // Which of the commands stand here; what they do and with which keys is
  // written once (`commands.ts`).
  const entries = $derived.by((): { id: string; label: string; icon: typeof Save; title?: string; name?: string; testid?: string }[] => [
    { id: 'file.new', label: 'New workflow', icon: FilePlus },
    { id: 'file.open', label: 'Open', icon: FolderOpen },
    { id: 'file.open-folder', label: 'Open folder', icon: FolderTree },
    { id: 'file.template', label: 'New from template', icon: LayoutTemplate, title: 'A copy of a workflow file as a new file (the template is never changed)' },
    { id: 'file.save-as', label: 'Save as', icon: SaveAll },
    { id: 'file.show', label: 'Show in the project', icon: ScanSearch },
    { id: 'file.compare', label: 'Compare with another workflow', icon: GitCompareArrows, title: 'What is different, by what it means' },
    { id: 'file.resource', label: 'Use a saved file', icon: FileInput, title: 'Adds the node that loads a saved resource (a pattern model, …), after checking the file', testid: 'use-resource-file' },
    { id: 'run.validate', label: 'Validate', icon: ListChecks, title: 'Check the workflow against this installation' },
    { id: 'view.theme', label: 'Toggle theme', icon: model.theme === 'dark' ? Sun : Moon, name: model.theme === 'dark' ? 'Light theme' : 'Dark theme' },
    ...(model.shell.appearance === 'system' ? [] : [{ id: 'view.theme-system', label: 'Theme of the system', icon: SunMoon, title: 'Light or dark as the system is set', name: 'Theme of the system' }]),
  ]);

  function choose(does: () => unknown) {
    open = false;
    void does();
  }
  function key(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      open = false;
      opener.focus();
      return;
    }
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (by === 0) return;
    event.preventDefault();
    const all = [...list.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    all[at < 0 ? (by > 0 ? 0 : all.length - 1) : (at + by + all.length) % all.length]?.focus();
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !host.contains(event.target as Node)) open = false;
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="flex min-w-0 flex-1 items-center gap-1" bind:this={host} onkeydown={key}>
  <button class="flex h-8 min-w-0 items-center gap-1 rounded-md px-2 hover:bg-accent" title={doc?.path ?? 'Not saved yet'} aria-expanded={open} bind:this={opener} onclick={() => (open = !open)} data-testid="file-menu">
    <span class="truncate text-sm font-semibold">{fileName(doc?.path ?? null).replace(/\.ovflow\.json$/, '')}</span>
    <ChevronDown class="size-3.5 shrink-0 text-muted-foreground" />
  </button>
  <Button
    variant="ghost"
    size="icon-sm"
    title={withKeys(model.shell, 'file.save', doc?.dirty || doc?.layout_dirty ? 'Save what changed' : 'Save')}
    aria-label="Save"
    disabled={!doc || (!doc.dirty && !doc.layout_dirty && doc.path !== null)}
    onclick={() => model.save()}
    class="relative"
  >
    <Save />{#if doc?.dirty}<span class="absolute top-1 right-1 size-1.5 rounded-full bg-primary"></span>{/if}
  </Button>
  <div class="ov-float absolute top-11 right-3 left-3 z-40 p-1.5" class:hidden={!open} data-opener="file-menu" bind:this={list}>
    {#each entries as { id, label, icon: Icon, title, name, testid } (id)}
      {@const it = command(id)}
      <button class="flex h-8 w-full items-center gap-2.5 rounded-md px-2 text-left hover:bg-accent disabled:opacity-45" {title} aria-label={label} disabled={!can(model.bench, it)} data-testid={testid} onclick={() => choose(() => it.run(model.bench))}>
        <Icon class="size-4 shrink-0 text-muted-foreground" /><span class="min-w-0 flex-1 truncate">{name ?? it.name}</span>{#if shownKeys(model.shell, it)}<span class="ov-key">{shownKeys(model.shell, it)}</span>{/if}
      </button>
    {/each}
    <StatusBar {model} />
  </div>
</div>
