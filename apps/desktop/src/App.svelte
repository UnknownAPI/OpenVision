<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import * as Resizable from '$lib/components/ui/resizable';
  import GraphEditor from '$lib/graph/GraphEditor.svelte';
  import BottomPanel from '$lib/panels/BottomPanel.svelte';
  import ImageViewer from '$lib/panels/ImageViewer.svelte';
  import Inspector from '$lib/panels/Inspector.svelte';
  import DatasetStudio from '$lib/data/DatasetStudio.svelte';
  import CalibrationStudio from '$lib/studio/CalibrationStudio.svelte';
  import Toolbar from '$lib/panels/Toolbar.svelte';
  import Tasks from '$lib/panels/Tasks.svelte';
  import Places from '$lib/shell/Places.svelte';
  import RunBar from '$lib/shell/RunBar.svelte';
  import Sidebar from '$lib/shell/Sidebar.svelte';
  import { sideViews } from '$lib/shell/views';
  import { Button } from '$lib/components/ui/button';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const shell = $derived(model.shell);
  const views = sideViews();

  $effect(() => {
    document.documentElement.classList.toggle('dark', model.theme === 'dark');
  });

  function isTextField(target: EventTarget | null): boolean {
    return (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement
    );
  }

  /** Text the person selected on the page keeps its native copy. */
  function hasTextSelection(): boolean {
    return (window.getSelection()?.toString() ?? '') !== '';
  }

  function keydown(event: KeyboardEvent) {
    // The studio has its own shortcuts; none may change the graph behind it.
    if (model.studio.open || model.data.open) return;
    // Taken already where the focus is: the measurements of the viewer have an
    // undo of their own, which must not undo the workflow as well.
    if (event.defaultPrevented) return;
    // Wherever the focus is; the viewer takes its own Escapes first.
    if (event.key === 'Escape' && model.viewerMaximised) {
      event.preventDefault();
      model.viewerMaximised = false;
      return;
    }
    if (event.key === 'F5') {
      event.preventDefault();
      // Ctrl+F5 debugs; with Shift it pauses before the first node.
      void (event.ctrlKey || event.metaKey ? model.debug.start(event.shiftKey) : model.runWorkflow());
      return;
    }
    if (model.debug.paused && ['F8', 'F10', 'F11'].includes(event.key)) {
      event.preventDefault();
      const command = event.key === 'F8' ? 'continue' : event.key === 'F10' ? 'step_over' : event.shiftKey ? 'step_out' : 'step_into';
      void model.debug.command(command);
      return;
    }
    if (event.key === 'F7') {
      event.preventDefault();
      void model.validate();
      return;
    }
    if (!(event.ctrlKey || event.metaKey)) return;
    const key = event.key.toLowerCase();
    const view = event.shiftKey || event.altKey ? undefined : views[Number(event.key) - 1];
    if (view) {
      event.preventDefault();
      shell.show(view.id);
    } else if (key === 's') {
      event.preventDefault();
      void (event.shiftKey ? model.saveAs() : model.save());
    } else if (key === 'o') {
      event.preventDefault();
      void model.open();
    } else if (key === 'n') {
      event.preventDefault();
      void model.newDocument();
    } else if (!isTextField(event.target)) {
      // Inside a text field these keys keep their native text-editing meaning.
      if (key === 'z') {
        event.preventDefault();
        void (event.shiftKey ? model.redo() : model.undo());
      } else if (key === 'y') {
        event.preventDefault();
        void model.redo();
      } else if (key === 'c' && model.selection.length > 0 && !hasTextSelection()) {
        event.preventDefault();
        void model.copySelection();
      } else if (key === 'v' && model.clipboard !== null) {
        event.preventDefault();
        void model.paste();
      }
    }
  }
</script>

<!-- Another program may have changed the file while the window was in the background. -->
<svelte:window onkeydown={keydown} onfocus={() => void model.checkDisk()} />

<!-- What the window has to say lies over the graph, at the top of it. -->
{#snippet notices()}
  {#if model.error}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 items-start gap-2 px-3 py-2 text-xs text-destructive" role="alert" data-testid="error-banner">
      <div class="min-w-0 flex-1">
        <span class="font-semibold">{model.error.message}</span>
        {#each model.error.diagnostics as diagnostic, index (index)}
          <div>{diagnostic.message} <span class="font-mono text-[11px] opacity-70">[{diagnostic.code}]</span></div>
        {/each}
      </div>
      <button title="Dismiss" aria-label="Dismiss" onclick={() => model.dismissError()}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if model.diskConflict}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 flex-wrap items-center gap-2 px-3 py-2 text-xs" role="alert" data-testid="disk-conflict">
      <span class="min-w-60 flex-1">
        <span class="font-semibold text-warning">The file was changed by another program.</span>
        This window has unsaved changes. Reload shows the file's version (undo brings yours back); Overwrite replaces the file with yours.
      </span>
      <Button variant="outline" size="xs" data-testid="disk-reload" onclick={() => model.reloadFromDisk()}>Reload</Button>
      <Button variant="outline" size="xs" data-testid="disk-overwrite" onclick={() => model.overwriteDisk()}>Overwrite</Button>
      <Button variant="outline" size="xs" data-testid="disk-keep" onclick={() => model.dismissDiskConflict()}>Keep editing</Button>
    </div>
  {:else if model.notice}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 items-center gap-2 px-3 py-2 text-xs" role="status" data-testid="notice">
      <span class="min-w-0 flex-1">{model.notice}</span>
      <button title="Dismiss" aria-label="Dismiss notice" onclick={() => (model.notice = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if model.doc && model.doc.migrated_from !== null}
    <div
      class="ov-float pointer-events-auto shrink-0 px-3 py-2 text-xs text-warning"
      data-testid="migration-notice"
      title="The file on disk is unchanged. Saving writes the current format and keeps the original next to it as a .v{model.doc.migrated_from}.bak file."
    >
      Upgraded from format v{model.doc.migrated_from} (not yet saved)
    </div>
  {/if}
  {#if model.doc?.layout_warning}
    <div class="ov-float ov-text pointer-events-auto shrink-0 px-3 py-2 text-xs text-warning">Layout: {model.doc.layout_warning}</div>
  {/if}
{/snippet}

<div class="relative isolate flex h-full overflow-clip bg-background p-2.5">
  {#if model.studio.open || model.data.open}
    <div class="flex min-w-0 flex-1 flex-col gap-2">
      <div class="flex shrink-0 items-center gap-2">
        <nav class="ov-sheet flex items-center gap-0.5 !rounded-xl p-[3px]" aria-label="Places"><Places {model} /></nav>
        <div class="ml-auto text-xs text-muted-foreground"><Tasks {model} below /></div>
      </div>
      {@render notices()}
      <div class="ov-sheet flex min-h-0 flex-1 flex-col overflow-hidden">
        {#if model.studio.open}<CalibrationStudio {model} />{:else}<DatasetStudio {model} />{/if}
      </div>
    </div>
  {:else}
    <Resizable.PaneGroup direction="horizontal" class="ov-free flex-1">
      {#if shell.side !== null}
        <Resizable.Pane defaultSize={18.5} minSize={14} maxSize={40} order={1} class="ov-free"><Sidebar {model} /></Resizable.Pane>
        <Resizable.Handle class="ov-gap" aria-label="Width of the panel" />
      {/if}
      <Resizable.Pane defaultSize={62} minSize={30} order={2} class="ov-free">
        <div class="flex h-full min-h-0 flex-col gap-2.5">
          <Resizable.PaneGroup direction="vertical" class="ov-free min-h-0 flex-1">
            <Resizable.Pane defaultSize={shell.lower ? 70 : 100} minSize={20} order={1} class="ov-free">
              <Resizable.PaneGroup direction="horizontal" class="ov-free">
                <Resizable.Pane defaultSize={shell.viewer ? 60 : 100} minSize={20} order={1} class="ov-free">
                  <div class="ov-ground relative z-0 h-full"><GraphEditor {model} {notices} /></div>
                </Resizable.Pane>
                {#if shell.viewer}
                  <Resizable.Handle class="ov-gap" aria-label="Width of the picture" />
                  <Resizable.Pane defaultSize={40} minSize={15} order={2} class="ov-free">
                    <!-- Maximised it lies over the rest, which stays as it is. -->
                    <div
                      class={model.viewerMaximised ? 'fixed inset-0 z-40 flex bg-panel' : 'ov-sheet relative z-10 flex h-full min-h-0 overflow-hidden'}
                      data-testid="viewer-panes"
                    >
                      <div class="min-w-0 flex-1"><ImageViewer {model} /></div>
                      {#if model.comparing}
                        <div class="min-w-0 flex-1 border-l" data-testid="compare-pane"><ImageViewer {model} pane="compare" /></div>
                      {/if}
                    </div>
                  </Resizable.Pane>
                {/if}
              </Resizable.PaneGroup>
            </Resizable.Pane>
            {#if shell.lower}
              <Resizable.Handle class="ov-gap" aria-label="Height of the panel below" />
              <Resizable.Pane defaultSize={30} minSize={12} order={2} class="ov-free">
                <div class="ov-sheet relative z-10 h-full overflow-hidden"><BottomPanel {model} /></div>
              </Resizable.Pane>
            {/if}
          </Resizable.PaneGroup>
          <div class="pointer-events-none flex shrink-0 justify-center"><Toolbar {model} /></div>
        </div>
      </Resizable.Pane>
      {#if shell.inspector}
        <Resizable.Handle class="ov-gap" aria-label="Width of the properties" />
        <Resizable.Pane defaultSize={19.5} minSize={14} maxSize={45} order={3} class="ov-free">
          <aside class="ov-sheet relative z-10 flex h-full min-h-0 flex-col overflow-hidden" aria-label="Properties">
            <header class="flex shrink-0 items-center gap-1 p-2.5 pb-1">
              <RunBar {model} />
              <Button class="ml-auto shrink-0" variant="ghost" size="icon-sm" title="Put the properties away" aria-label="Put the properties away" onclick={() => (shell.inspector = false)}><PanelRight /></Button>
            </header>
            <div class="min-h-0 flex-1"><Inspector {model} /></div>
          </aside>
        </Resizable.Pane>
      {/if}
    </Resizable.PaneGroup>
  {/if}
</div>
