<script lang="ts">
  // The Calibration Studio: from pictures of a target to a validated
  // calibration a workflow can name, over the headless service the command
  // line and agents use too (ADR 0064). Left the views, in the middle the
  // picture, right the steps.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import Crosshair from '@lucide/svelte/icons/crosshair';
  import Layers from '@lucide/svelte/icons/layers';
  import MousePointer2 from '@lucide/svelte/icons/mouse-pointer-2';
  import Save from '@lucide/svelte/icons/save';
  import X from '@lucide/svelte/icons/x';
  import type { Correction } from '$lib/bindings/Correction';
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import More from '$lib/data/More.svelte';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { TOOL_POINTS } from '$lib/state/studio.svelte';
  import StudioFiles from './StudioFiles.svelte';
  import StudioMeasure from './StudioMeasure.svelte';
  import StudioResults from './StudioResults.svelte';
  import StudioSetup from './StudioSetup.svelte';
  import StudioViewer, { LAYER_COLOURS, MARK } from './StudioViewer.svelte';
  import StudioViews from './StudioViews.svelte';

  let { model }: { model: AppModel } = $props();
  const studio = $derived(model.studio);
  const view = $derived(studio.view);

  type Tab = 'setup' | 'results' | 'measure' | 'files';
  // Which part is shown belongs to the studio, so that it is there again after work elsewhere.
  const tabs: { id: Tab; title: string }[] = [
    { id: 'setup', title: 'Steps' },
    { id: 'results', title: 'Results' },
    { id: 'measure', title: 'Measure' },
    { id: 'files', title: 'Calibrations' },
  ];
  const corrections = $derived<{ id: Correction | null; title: string; ok: boolean }[]>([
    { id: null, title: 'Original', ok: true },
    { id: 'undistorted', title: 'Undistorted', ok: view?.fit?.has_camera ?? false },
    { id: 'undistorted_mask', title: 'Undistorted: valid pixels', ok: view?.fit?.has_camera ?? false },
    { id: 'plane', title: 'Rectified plane', ok: view?.fit?.has_plane ?? false },
    { id: 'plane_mask', title: 'Rectified plane: valid pixels', ok: view?.fit?.has_plane ?? false },
  ]);

  async function estimate(): Promise<void> {
    if (await studio.run('Computing the calibration', { type: 'estimate' })) studio.tab = 'results';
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
  <header class="flex h-12 shrink-0 items-center gap-1 px-3">
    <span class="font-semibold">Calibration Studio</span>
    <span class="max-w-64 truncate text-muted-foreground" title={view?.file ?? ''} data-testid="studio-file">{view?.file ? fileName(view.file) : 'new project'}{view?.modified ? ' •' : ''}</span>
    <Button variant="ghost" size="icon-sm" disabled={!view?.target} aria-label="Save the project" title="Save images, detections and settings (Ctrl+S)" onclick={() => studio.saveProject()} data-testid="studio-save"><Save /></Button>
    <More testid="studio-more">
      <button onclick={() => studio.newProject()} data-testid="studio-new">New project</button>
      <button onclick={() => studio.openProject()} data-testid="studio-open">Open a project…</button>
    </More>
    <Button variant="ghost" size="icon-sm" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!view?.can_undo} onclick={() => studio.undo()} data-testid="studio-undo"><Undo2 /></Button>
    <Button variant="ghost" size="icon-sm" aria-label="Redo" title="Redo (Ctrl+Y)" disabled={!view?.can_redo} onclick={() => studio.redo()} data-testid="studio-redo"><Redo2 /></Button>
    <span class="w-2"></span>
    {#if studio.busy}
      <span data-testid="studio-busy">{studio.busy.label}{studio.busy.total > 0 ? ` ${studio.busy.done} of ${studio.busy.total}` : '…'}</span>
      <Button variant="destructive" size="xs" disabled={studio.stopping} title={studio.stopping ? 'Stopping after the current computation' : undefined} onclick={() => studio.cancel()} data-testid="studio-cancel">{studio.stopping ? 'Stopping…' : 'Cancel'}</Button>
    {:else}
      <Button size="xs" variant={view?.fit && !view.fit.stale ? 'outline' : 'default'} disabled={!view?.views.some((v) => v.detected && !v.validation)} onclick={estimate} data-testid="studio-estimate">Calibrate</Button>
    {/if}
    <Button class="ml-auto" variant="outline" size="xs" onclick={() => studio.leave()} data-testid="studio-leave">Back to the workflow</Button>
  </header>

  {#if studio.error}
    <div class="ov-text flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1 text-destructive" role="alert" data-testid="studio-error">
      <span class="min-w-0 flex-1">{studio.error.message} <span class="font-mono text-[11px] opacity-70">[{studio.error.kind}]</span></span>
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
        <div class="flex h-11 shrink-0 items-center gap-2 px-2">
          <Select
            class=""
            aria-label="Image"
            data-testid="studio-correction"
            value={studio.correction ?? ''}
            onchange={(e) => studio.correct((e.currentTarget.value || null) as Correction | null)}
          >
            {#each corrections as c (c.id)}<option value={c.id ?? ''} disabled={!c.ok}>{c.title}</option>{/each}
          </Select>
          <div class="ov-pick" role="toolbar" aria-label="Tool" data-testid="studio-tool">
            <button aria-pressed={studio.tool === 'select'} title="Select and correct a feature" aria-label="Select and correct" onclick={() => studio.setTool('select')} data-testid="studio-tool-select"><MousePointer2 class="size-3.5" /></button>
            <button aria-pressed={studio.tool === 'place'} title="Add a feature that was not detected" aria-label="Place a feature" onclick={() => studio.setTool('place')} data-testid="studio-tool-place"><Crosshair class="size-3.5" /></button>
          </div>
          {#if studio.tool === 'place'}
            <label class="flex items-center gap-1">feature <NumberField class="w-16" min={0} bind:value={studio.placing} label="Feature to add" testid="studio-placing" /></label>
          {:else if studio.tool !== 'select'}
            <span class="flex h-5.5 items-center gap-1 rounded-full bg-chosen pr-1 pl-2.5" data-testid="studio-measuring">
              {TOOL_POINTS[studio.tool].name}
              <button class="rounded-full p-0.5 hover:bg-accent" aria-label="Stop measuring" onclick={() => studio.setTool('select')}><X class="size-3" /></button>
            </span>
          {/if}
          <span class="flex-1"></span>
          <More testid="studio-layers" label="Overlays" icon={Layers} stays disabled={(studio.shown?.layers ?? []).length === 0}>
            {#each studio.shown?.layers ?? [] as layer (layer.id)}
              <label class="flex items-center gap-2 rounded-md px-2 py-1 hover:bg-accent" data-testid="studio-layer-{layer.id}">
                <input type="checkbox" checked={!studio.hiddenLayers.has(layer.id)} onchange={() => studio.toggleLayer(layer.id)} /><span class="size-2 rounded-full" style:background={LAYER_COLOURS[layer.id] ?? MARK}></span>{layer.title}
              </label>
            {/each}
          </More>
        </div>
        <div class="min-h-0 flex-1"><StudioViewer {studio} api={model.backend.studio} /></div>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={30} minSize={18}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="ov-pick m-2 shrink-0 flex-wrap self-start" role="tablist" aria-label="Steps">
          {#each tabs as t (t.id)}
            <button
              role="tab"
              aria-selected={studio.tab === t.id}
              onclick={() => (studio.tab = t.id)}
              data-testid="studio-tab-{t.id}">{t.title}</button
            >
          {/each}
        </div>
        <div class="min-h-0 flex-1 overflow-y-auto" role="tabpanel">
          {#if studio.tab === 'setup'}<StudioSetup {studio} types={model.types} {estimate} results={() => (studio.tab = 'results')} />
          {:else if studio.tab === 'results'}<StudioResults {studio} />
          {:else if studio.tab === 'measure'}<StudioMeasure {studio} />
          {:else}<StudioFiles {studio} />{/if}
        </div>
      </div>
    </Resizable.Pane>
  </Resizable.PaneGroup>
</section>
