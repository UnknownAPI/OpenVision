<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import * as Resizable from '$lib/components/ui/resizable';
  import GraphEditor from '$lib/graph/GraphEditor.svelte';
  import BottomPanel from '$lib/panels/BottomPanel.svelte';
  import ImageViewer from '$lib/panels/ImageViewer.svelte';
  import Inspector from '$lib/panels/Inspector.svelte';
  import NodeLibrary from '$lib/panels/NodeLibrary.svelte';
  import StatusBar from '$lib/panels/StatusBar.svelte';
  import DatasetStudio from '$lib/data/DatasetStudio.svelte';
  import CalibrationStudio from '$lib/studio/CalibrationStudio.svelte';
  import Toolbar from '$lib/panels/Toolbar.svelte';
  import WorkflowPanel from '$lib/panels/WorkflowPanel.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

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
    if (key === 's') {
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

<div class="flex h-full flex-col">
  <Toolbar {model} />
  {#if model.error}
    <div
      class="ov-text flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1.5 text-xs text-destructive"
      role="alert"
      data-testid="error-banner"
    >
      <div class="min-w-0 flex-1">
        <span class="font-semibold">{model.error.message}</span>
        {#each model.error.diagnostics as diagnostic, index (index)}
          <div>{diagnostic.message} <span class="font-mono text-[10px] opacity-70">[{diagnostic.code}]</span></div>
        {/each}
      </div>
      <button title="Dismiss" aria-label="Dismiss" onclick={() => model.dismissError()}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if model.diskConflict}
    <div
      class="ov-text flex shrink-0 flex-wrap items-center gap-2 border-b border-warning/50 bg-warning/10 px-3 py-1.5 text-xs"
      role="alert"
      data-testid="disk-conflict"
    >
      <span class="min-w-0 flex-1">
        <span class="font-semibold">The file was changed by another program.</span>
        This window has unsaved changes. Reload shows the file's version (undo brings yours back); Overwrite replaces the file with yours.
      </span>
      <button class="border px-2 py-0.5 hover:bg-accent" data-testid="disk-reload" onclick={() => model.reloadFromDisk()}>Reload</button>
      <button class="border px-2 py-0.5 hover:bg-accent" data-testid="disk-overwrite" onclick={() => model.overwriteDisk()}>Overwrite</button>
      <button class="border px-2 py-0.5 hover:bg-accent" data-testid="disk-keep" onclick={() => model.dismissDiskConflict()}>Keep editing</button>
    </div>
  {:else if model.notice}
    <div class="ov-text flex shrink-0 items-center gap-2 border-b bg-accent/40 px-3 py-1 text-xs" role="status" data-testid="notice">
      <span class="min-w-0 flex-1">{model.notice}</span>
      <button title="Dismiss" aria-label="Dismiss notice" onclick={() => (model.notice = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if model.studio.open}
    <CalibrationStudio {model} />
  {:else if model.data.open}
    <DatasetStudio {model} />
  {:else}
  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
    <Resizable.Pane defaultSize={17} minSize={10}>
      <Resizable.PaneGroup direction="vertical">
        <Resizable.Pane defaultSize={55} minSize={15}><NodeLibrary {model} /></Resizable.Pane>
        <Resizable.Handle />
        <Resizable.Pane defaultSize={45} minSize={15}><WorkflowPanel {model} /></Resizable.Pane>
      </Resizable.PaneGroup>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={58} minSize={25}>
      <Resizable.PaneGroup direction="vertical">
        <Resizable.Pane defaultSize={72} minSize={20}><GraphEditor {model} /></Resizable.Pane>
        <Resizable.Handle />
        <Resizable.Pane defaultSize={28} minSize={8}><BottomPanel {model} /></Resizable.Pane>
      </Resizable.PaneGroup>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={25} minSize={12}>
      <Resizable.PaneGroup direction="vertical">
        <Resizable.Pane defaultSize={58} minSize={15}><Inspector {model} /></Resizable.Pane>
        <Resizable.Handle />
        <Resizable.Pane defaultSize={42} minSize={15}>
          <!-- Maximised it lies over the rest, which stays as it is. -->
          <div class={model.viewerMaximised ? 'fixed inset-0 z-40 flex bg-background' : 'flex h-full min-h-0'} data-testid="viewer-panes">
            <div class="min-w-0 flex-1"><ImageViewer {model} /></div>
            {#if model.comparing}
              <div class="min-w-0 flex-1 border-l" data-testid="compare-pane"><ImageViewer {model} pane="compare" /></div>
            {/if}
          </div>
        </Resizable.Pane>
      </Resizable.PaneGroup>
    </Resizable.Pane>
  </Resizable.PaneGroup>
  {/if}
  <StatusBar {model} />
</div>
