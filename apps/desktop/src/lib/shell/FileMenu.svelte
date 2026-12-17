<script lang="ts">
  // What is done with the open file, and what is known of it. The list is there
  // while it is closed, only not shown: what it says can be read at any time.
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import FileInput from '@lucide/svelte/icons/file-input';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FlaskConical from '@lucide/svelte/icons/flask-conical';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import FolderTree from '@lucide/svelte/icons/folder-tree';
  import GitCompareArrows from '@lucide/svelte/icons/git-compare-arrows';
  import LayoutTemplate from '@lucide/svelte/icons/layout-template';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import Moon from '@lucide/svelte/icons/moon';
  import SaveAll from '@lucide/svelte/icons/save-all';
  import ScanSearch from '@lucide/svelte/icons/scan-search';
  import Sun from '@lucide/svelte/icons/sun';
  import SunMoon from '@lucide/svelte/icons/sun-moon';
  import { fileName } from '$lib/format';
  import { Popup } from '$lib/components/ui/popup';
  import StatusBar from '$lib/panels/StatusBar.svelte';
  import { can, command, shownKeys } from '$lib/shell/commands';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, tab = false, folder = '', onpointerdown }: { model: AppModel; tab?: boolean; folder?: string; onpointerdown?: (event: PointerEvent) => void } = $props();

  const doc = $derived(model.doc);
  let open = $state(false);
  let opener = $state<HTMLButtonElement>();

  // Which of the commands stand here; what they do and with which keys is
  // written once (`commands.ts`).
  const entries = $derived.by((): { id: string; label: string; icon: typeof SaveAll; title?: string; name?: string; testid?: string }[] => [
    { id: 'file.new', label: 'New workflow', icon: FilePlus },
    { id: 'file.open', label: 'Open', icon: FolderOpen },
    { id: 'file.open-folder', label: 'Open folder', icon: FolderTree },
    { id: 'file.new-project', label: 'New project', icon: FolderPlus, title: 'Creates a project from a template in a new folder' },
    { id: 'file.template', label: 'New from template', icon: LayoutTemplate, title: 'Creates a new workflow from a template file' },
    { id: 'file.save-as', label: 'Save as', icon: SaveAll },
    { id: 'file.show', label: 'Show in the project', icon: ScanSearch },
    { id: 'file.compare', label: 'Compare with another workflow', icon: GitCompareArrows, title: 'Semantic comparison' },
    { id: 'file.resource', label: 'Add resource from file', icon: FileInput, title: 'Verifies a saved resource and adds a node that loads it', testid: 'use-resource-file' },
    { id: 'run.validate', label: 'Validate', icon: ListChecks, title: 'Check the workflow against this installation' },
    { id: 'view.theme', label: 'Toggle theme', icon: model.theme === 'dark' ? Sun : Moon, name: model.theme === 'dark' ? 'Light theme' : 'Dark theme' },
    ...(model.shell.appearance === 'system' ? [] : [{ id: 'view.theme-system', label: 'Use system theme', icon: SunMoon, title: 'Follows the light or dark setting of the system', name: 'Use system theme' }]),
  ]);

  function choose(does: () => unknown) {
    open = false;
    void does();
  }
</script>

<!-- The name of the open workflow, in its tab: pressed, what can be done with it. -->
<button
  class="ov-tab-name"
  role={tab ? 'tab' : undefined}
  aria-selected={tab ? true : undefined}
  title={model.experimentOf ? `Experiment, kept in ${model.experimentOf}. The workflow it began from does not change.` : (doc?.path ?? 'Not saved yet')}
  aria-haspopup="menu"
  aria-expanded={open}
  bind:this={opener}
  {onpointerdown}
  onclick={() => (open = !open)}
  data-testid="file-menu"
>
  {#if model.experimentOf}<FlaskConical class="size-3.5 shrink-0 text-primary" aria-label="Experiment" data-testid="experiment-tab" />{/if}
  <span class="truncate">{model.experimentOf ? fileName(model.experimentOf).replace(/\.ovexp\.json$/, '') : fileName(doc?.path ?? null).replace(/\.ovflow\.json$/, '')}</span>{#if folder}<span class="truncate font-normal text-muted-foreground">{folder}</span>{/if}
  {#if model.running}<span class="ov-dot running" title="Running"></span>{:else if doc?.dirty}<span class="ov-dot" title="Not saved"></span>{/if}
  <ChevronDown class="size-3 shrink-0 text-muted-foreground" />
</button>
<Popup anchor={opener} {open} opener="file-menu" role="menu" label="File" class="ov-menu w-72 p-1.5" onclose={() => (open = false)}>
  <div class="contents">
    {#each entries as { id, label, icon: Icon, title, name, testid } (id)}
      {@const it = command(id)}
      <button class="flex h-8 w-full items-center gap-2.5 rounded-md px-2 text-left hover:bg-accent disabled:opacity-45" {title} aria-label={label} disabled={!can(model.bench, it)} data-testid={testid} onclick={() => choose(() => it.run(model.bench))}>
        <Icon class="size-4 shrink-0 text-muted-foreground" /><span class="min-w-0 flex-1 truncate">{name ?? it.name}</span>{#if shownKeys(model.shell, it)}<span class="ov-key">{shownKeys(model.shell, it)}</span>{/if}
      </button>
    {/each}
  </div>
  <StatusBar {model} />
</Popup>
