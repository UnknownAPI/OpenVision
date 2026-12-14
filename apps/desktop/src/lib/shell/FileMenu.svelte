<script lang="ts">
  // What is done with the open file, and what is known of it. The list is there
  // while it is closed, only not shown: what it says can be read at any time.
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import FileInput from '@lucide/svelte/icons/file-input';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import LayoutTemplate from '@lucide/svelte/icons/layout-template';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import Moon from '@lucide/svelte/icons/moon';
  import Save from '@lucide/svelte/icons/save';
  import SaveAll from '@lucide/svelte/icons/save-all';
  import Sun from '@lucide/svelte/icons/sun';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import StatusBar from '$lib/panels/StatusBar.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const doc = $derived(model.doc);
  let open = $state(false);
  let host: HTMLElement;
  let opener: HTMLButtonElement;
  let list: HTMLElement;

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
    title={doc?.dirty || doc?.layout_dirty ? 'Save what changed (Ctrl+S)' : 'Save (Ctrl+S)'}
    aria-label="Save"
    disabled={!doc || (!doc.dirty && !doc.layout_dirty && doc.path !== null)}
    onclick={() => model.save()}
    class="relative"
  >
    <Save />{#if doc?.dirty}<span class="absolute top-1 right-1 size-1.5 rounded-full bg-primary"></span>{/if}
  </Button>
  <div class="ov-float absolute top-11 right-3 left-3 z-40 p-1.5" class:hidden={!open} data-opener="file-menu" bind:this={list}>
    {#snippet entry(name: string, label: string, Icon: typeof Save, keys: string, title: string, does: () => unknown, disabled = false, testid: string | undefined = undefined)}
      <button class="flex h-8 w-full items-center gap-2.5 rounded-md px-2 text-left hover:bg-accent disabled:opacity-45" {title} aria-label={label} {disabled} data-testid={testid} onclick={() => choose(does)}>
        <Icon class="size-4 shrink-0 text-muted-foreground" /><span class="min-w-0 flex-1 truncate">{name}</span>{#if keys}<span class="ov-key">{keys}</span>{/if}
      </button>
    {/snippet}
    {@render entry('New workflow', 'New workflow', FilePlus, 'Ctrl N', '', () => model.bench.newDocument())}
    {@render entry('Open…', 'Open', FolderOpen, 'Ctrl O', '', () => model.bench.open())}
    {@render entry('New from template…', 'New from template', LayoutTemplate, '', 'A copy of a workflow file as a new file (the template is never changed)', () => model.bench.newFromTemplate())}
    {@render entry('Save as…', 'Save as', SaveAll, 'Ctrl Shift S', '', () => model.saveAs(), !doc)}
    {@render entry('Use a saved file…', 'Use a saved file', FileInput, '', 'Adds the node that loads a saved resource (a pattern model, …), after checking the file', () => model.useResourceFile(), !doc || model.resourceSuffixes.length === 0, 'use-resource-file')}
    {@render entry('Validate', 'Validate', ListChecks, 'F7', 'Check the workflow against this installation', () => model.validate(), !doc)}
    {@render entry(model.theme === 'dark' ? 'Light theme' : 'Dark theme', 'Toggle theme', model.theme === 'dark' ? Sun : Moon, '', '', () => model.bench.setTheme(model.theme === 'dark' ? 'light' : 'dark'))}
    {#if model.shell.appearance !== 'system'}
      {@render entry('Theme of the system', 'Theme of the system', SunMoon, '', 'Light or dark as the system is set', () => model.bench.setTheme('system'))}
    {/if}
    <StatusBar {model} />
  </div>
</div>
