<script lang="ts">
  // The Calibration Studio: from pictures of a target to a validated
  // calibration a workflow can name, over the headless service the command
  // line and agents use too (ADR 0064). Left the views, in the middle the
  // picture, right the steps.
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import type { Correction } from '$lib/bindings/Correction';
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import type { StudioTool } from '$lib/state/studio.svelte';
  import { TOOL_POINTS } from '$lib/state/studio.svelte';
  import StudioFiles from './StudioFiles.svelte';
  import StudioMeasure from './StudioMeasure.svelte';
  import StudioResults from './StudioResults.svelte';
  import StudioSetup from './StudioSetup.svelte';
  import StudioViewer from './StudioViewer.svelte';
  import StudioViews from './StudioViews.svelte';

  let { model }: { model: AppModel } = $props();
  const studio = $derived(model.studio);
  const view = $derived(studio.view);

  type Tab = 'setup' | 'results' | 'measure' | 'files';
  let tab = $state<Tab>('setup');
  const tabs: { id: Tab; title: string }[] = [
    { id: 'setup', title: 'Target and method' },
    { id: 'results', title: 'Results' },
    { id: 'measure', title: 'Measure' },
    { id: 'files', title: 'Calibrations' },
  ];
  const corrections = $derived<{ id: Correction | null; title: string; ok: boolean }[]>([
    { id: null, title: 'Original', ok: true },
    { id: 'undistorted', title: 'Undistorted', ok: view?.fit?.has_camera ?? false },
    { id: 'undistorted_mask', title: 'Undistorted: seen pixels', ok: view?.fit?.has_camera ?? false },
    { id: 'plane', title: 'Plane, seen straight', ok: view?.fit?.has_plane ?? false },
    { id: 'plane_mask', title: 'Plane: seen pixels', ok: view?.fit?.has_plane ?? false },
  ]);

  async function estimate(): Promise<void> {
    if (await studio.run('Computing the calibration', { type: 'estimate' })) tab = 'results';
  }
  function keydown(event: KeyboardEvent): void {
    const at = event.target;
    if (at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement || at instanceof HTMLSelectElement) return;
    if (!(event.ctrlKey || event.metaKey)) return;
    const key = event.key.toLowerCase();
    if (key === 'z') void (event.shiftKey ? studio.redo() : studio.undo());
    else if (key === 'y') void studio.redo();
    else if (key === 's') void studio.saveProject();
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="flex min-h-0 flex-1 flex-col text-xs" aria-label="Calibration Studio" data-testid="calibration-studio">
  <header class="flex h-9 shrink-0 items-center gap-1 border-b bg-panel px-2">
    <span class="font-semibold">Calibration Studio</span>
    <span class="max-w-64 truncate text-muted-foreground" title={view?.file ?? ''} data-testid="studio-file">{view?.file ? fileName(view.file) : 'new project'}{view?.modified ? ' •' : ''}</span>
    <div class="mx-1 h-4 w-px bg-border"></div>
    <Button variant="ghost" size="xs" onclick={() => studio.newProject()} data-testid="studio-new">New</Button>
    <Button variant="ghost" size="xs" onclick={() => studio.openProject()} data-testid="studio-open">Open project…</Button>
    <Button variant="ghost" size="xs" disabled={!view?.target} title="Save the views, what was found and the settings (Ctrl+S)" onclick={() => studio.saveProject()} data-testid="studio-save">Save project</Button>
    <Button variant="ghost" size="icon-xs" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!view?.can_undo} onclick={() => studio.undo()} data-testid="studio-undo"><Undo2 /></Button>
    <Button variant="ghost" size="icon-xs" aria-label="Redo" title="Redo (Ctrl+Y)" disabled={!view?.can_redo} onclick={() => studio.redo()} data-testid="studio-redo"><Redo2 /></Button>
    <div class="mx-1 h-4 w-px bg-border"></div>
    {#if studio.busy}
      <span data-testid="studio-busy">{studio.busy.label}{studio.busy.total > 0 ? ` ${studio.busy.done} of ${studio.busy.total}` : '…'}</span>
      <Button variant="destructive" size="xs" disabled={studio.stopping} title={studio.stopping ? 'Asked to stop. What computes right now ends first; nothing more is begun' : undefined} onclick={() => studio.cancel()} data-testid="studio-cancel">{studio.stopping ? 'Stopping…' : 'Cancel'}</Button>
    {:else}
      <Button size="xs" disabled={!view?.views.some((v) => v.detected && !v.validation)} onclick={estimate} data-testid="studio-estimate">Calibrate</Button>
    {/if}
    <Button class="ml-auto" variant="outline" size="xs" onclick={() => studio.leave()} data-testid="studio-leave">Back to the workflow</Button>
  </header>

  {#if studio.error}
    <div class="ov-text flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1 text-destructive" role="alert" data-testid="studio-error">
      <span class="min-w-0 flex-1">{studio.error.message} <span class="font-mono text-[10px] opacity-70">[{studio.error.kind}]</span></span>
      <button aria-label="Dismiss" onclick={() => (studio.error = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if studio.problems.length > 0}
    <div class="ov-text flex max-h-24 shrink-0 items-start gap-2 overflow-y-auto border-b border-warning/50 bg-warning/10 px-3 py-1" role="alert" data-testid="studio-problems">
      <ul class="min-w-0 flex-1">
        {#each studio.problems as p (p.image)}<li>{fileName(p.image)}: {p.message}</li>{/each}
      </ul>
      <button aria-label="Dismiss" onclick={() => (studio.problems = [])}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if studio.notice}
    <div class="ov-text flex shrink-0 items-center gap-2 border-b bg-accent/40 px-3 py-1" role="status" data-testid="studio-notice">
      <span class="min-w-0 flex-1 truncate">{studio.notice}</span>
      <button aria-label="Dismiss" onclick={() => (studio.notice = null)}><X class="size-3.5" /></button>
    </div>
  {/if}

  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
    <Resizable.Pane defaultSize={20} minSize={12}><StudioViews {studio} /></Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={50} minSize={25}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b bg-panel px-2 py-1">
          <select
            class="ov-select"
            aria-label="Picture shown"
            data-testid="studio-correction"
            value={studio.correction ?? ''}
            onchange={(e) => studio.correct((e.currentTarget.value || null) as Correction | null)}
          >
            {#each corrections as c (c.id)}<option value={c.id ?? ''} disabled={!c.ok}>{c.title}</option>{/each}
          </select>
          <select
            class="ov-select"
            aria-label="Tool"
            data-testid="studio-tool"
            value={studio.tool}
            onchange={(e) => studio.setTool(e.currentTarget.value as StudioTool)}
          >
            <option value="select">Select and correct</option>
            <option value="place">Place a feature</option>
            {#each Object.entries(TOOL_POINTS) as [id, t] (id)}<option value={id} disabled={!view?.fit?.has_plane}>Measure: {t.name}</option>{/each}
          </select>
          {#if studio.tool === 'place'}
            <label class="flex items-center gap-1">feature <input class="ov-select w-16" type="number" min="0" bind:value={studio.placing} aria-label="Feature to place" data-testid="studio-placing" /></label>
          {/if}
          {#each studio.shown?.layers ?? [] as layer (layer.id)}
            <label class="flex items-center gap-1" data-testid="studio-layer-{layer.id}">
              <input type="checkbox" checked={!studio.hiddenLayers.has(layer.id)} onchange={() => studio.toggleLayer(layer.id)} />{layer.title}
            </label>
          {/each}
        </div>
        <div class="min-h-0 flex-1"><StudioViewer {studio} api={model.backend.studio} /></div>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={30} minSize={18}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="flex shrink-0 border-b bg-panel" role="tablist" aria-label="Steps">
          {#each tabs as t (t.id)}
            <button
              role="tab"
              aria-selected={tab === t.id}
              class="border-b-2 px-2 py-1.5 {tab === t.id ? 'border-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}"
              onclick={() => (tab = t.id)}
              data-testid="studio-tab-{t.id}">{t.title}</button
            >
          {/each}
        </div>
        <div class="min-h-0 flex-1 overflow-y-auto" role="tabpanel">
          {#if tab === 'setup'}<StudioSetup {studio} types={model.types} />
          {:else if tab === 'results'}<StudioResults {studio} />
          {:else if tab === 'measure'}<StudioMeasure {studio} />
          {:else}<StudioFiles {studio} />{/if}
        </div>
      </div>
    </Resizable.Pane>
  </Resizable.PaneGroup>
</section>
