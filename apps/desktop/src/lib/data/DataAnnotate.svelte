<script lang="ts">
  // The annotation editor: classes and tools, the picture, and what is
  // known of the annotations selected.
  import { Select } from '$lib/components/ui/select';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import type { AnnotateTool } from '$lib/state/annotate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { carry } from '$lib/graph/carry.svelte';
  import { samplePlace } from '$lib/shell/drops';
  import AnnotationCanvas from './AnnotationCanvas.svelte';
  import SampleChoice from './SampleChoice.svelte';
  import AnnotationInspector from './AnnotationInspector.svelte';
  import AnnotationTools from './AnnotationTools.svelte';
  import WorkflowForm from './WorkflowForm.svelte';
  import Empty from './Empty.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const annotate = $derived(data.annotate);
  const header = $derived(data.overview!.header);
  const classes = $derived(header.schema.classes.filter((c) => !c.retired));
  const labels = $derived(classes.filter((c) => c.role === 'label'));
  const placed = $derived(classes.filter((c) => c.role !== 'label'));
  // A proposal is not yet what the sample is: shown as chosen, it could not
  // be chosen, and that is how a person confirms it.
  const said = $derived((annotate.sample?.annotations ?? []).filter((a) => !a.geometry && a.state !== 'rejected'));
  const open = (a: { state: string }) => a.state === 'proposed' || a.state === 'needs_correction';
  const held = $derived(new Set(said.filter((a) => !open(a)).map((a) => a.class)));
  const proposed = $derived(new Set(said.filter(open).map((a) => a.class)));
  const counts = $derived.by(() => {
    const by = new Map<string, number>();
    for (const a of annotate.sample?.annotations ?? []) by.set(a.class, (by.get(a.class) ?? 0) + 1);
    return by;
  });
  const drawable = $derived(annotate.typesOf(annotate.definition));

  const place = $derived(samplePlace(data));

  let canvas = $state<ReturnType<typeof AnnotationCanvas> | null>(null);
  let snap = $state(false);
  let sizing = $state(false);
  let besideId = $state('');

  // The first class with a place is the one drawn unless another is chosen.
  $effect(() => {
    if (annotate.cls === null || !data.classes.has(annotate.cls)) annotate.cls = placed[0]?.id ?? null;
  });
  // A sample selected in the list is the one to annotate.
  $effect(() => {
    if (annotate.id !== null || annotate.opening !== null || data.total === 0) return;
    // Where one went on last, unless another was chosen since.
    const index = data.anchor ?? (annotate.last === null ? 0 : (data.placeOf(annotate.last) ?? 0));
    const row = data.row(index);
    if (row) void annotate.open(row.id, index);
  });

  // What a class was last drawn with is what it is drawn with again.
  $effect(() => {
    const { cls, tool } = annotate;
    if (cls !== null && (typeof tool === 'object' || tool === 'brush')) annotate.used.set(cls, tool);
  });

  function choose(id: string): void {
    const definition = data.classes.get(id) ?? null;
    annotate.cls = id;
    // Who selects, goes on selecting.
    if (annotate.tool === 'select') return;
    const types = annotate.typesOf(definition);
    const paints = annotate.paints(definition);
    const fits = (tool: AnnotateTool) => (typeof tool === 'object' ? types.some((t) => t.id === tool.draw) : tool === 'assist' || tool === 'assist-box' || paints);
    const tool = annotate.used.get(id) ?? annotate.tool;
    // A tool the class cannot be drawn with gives way to one it can.
    annotate.tool = fits(tool) ? tool : types[0] ? { draw: types[0].id } : paints ? 'brush' : 'select';
  }
  const HINT = {
    select: 'Click to select, Shift-click to add, drag to move. Arrow keys move by one pixel. Delete removes the selected vertex or annotation.',
    brush: 'Paint. Ctrl and the wheel or [ ] change the size.',
    eraser: 'Erase from Selected area. Ctrl and the wheel or [ ] change the size.',
    fill: 'Click a hole or a gap of Selected area to fill it.',
    assist: 'Click the object to include it; Alt-click or right-click to exclude background. Enter accepts, Escape cancels.',
    'assist-box': 'Drag a box around the object.',
  };
  const hint = $derived.by(() => {
    const tool = annotate.tool;
    if (typeof tool !== 'object') return HINT[tool];
    const gesture = drawable.find((t) => t.id === tool.draw)?.gesture;
    if (gesture?.kind === 'clicks') return 'Click each point; Enter, a double click or the first point ends it. Backspace takes the last one back, Shift keeps it straight.';
    return gesture?.kind === 'click' ? 'Click to place the point.' : 'Drag it; with Shift as high as wide.';
  });

  // The letters of the picture (next sample, tools, classes) hold in the whole
  // view: whoever pressed a button beside it goes on without a click into it.
  // What acts on the thing with the focus (Enter, arrows, Delete) stays there.
  const OWN = 'input, textarea, select, [contenteditable], [role="combobox"], [role="listbox"], [role="menu"], [role="dialog"], [role="slider"]';
  function beside(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || !/^([a-z0-9[\]+=-]|page(up|down))$/i.test(e.key)) return;
    if (e.target instanceof Element && e.target.closest(OWN)) return;
    canvas?.key(e);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="flex h-full min-h-0 flex-col" onkeydown={beside} data-testid="data-annotate-view">
  <div class="flex h-9 shrink-0 items-center gap-1 px-2">
    <button class="step" onclick={() => annotate.step(-1)} disabled={!annotate.index} aria-label="Previous sample" title="Previous sample (P)" data-testid="annotate-previous"><ChevronLeft class="size-4" /></button>
    <button class="step" onclick={() => annotate.step(1)} disabled={annotate.index === null || annotate.index + 1 >= data.total} aria-label="Next sample" title="Next sample (N)" data-testid="annotate-next"><ChevronRight class="size-4" /></button>
    <span class="min-w-0 truncate px-1 font-medium" data-testid="annotate-sample" data-sample={annotate.id}>{annotate.sample?.name ?? 'no sample'}</span>
    {#if annotate.sample && annotate.index !== null}<span class="shrink-0 text-muted-foreground tabular-nums">{annotate.index + 1} of {data.total}</span>{/if}
    {#if annotate.late}<span class="shrink-0 text-muted-foreground" role="status" data-testid="annotate-late">opening {(annotate.opening?.index ?? 0) + 1}…</span>{/if}
    {#if (annotate.sample?.images?.length ?? 0) > 1}
      <Select
        class="ml-2"
        aria-label="Image of the sample"
        value={annotate.role ?? ''}
        onchange={(e) => {
          annotate.role = e.currentTarget.value || null;
          void annotate.refresh();
        }}
      >
        {#each annotate.sample!.images! as image, i (image.role)}<option value={i === 0 ? '' : image.role}>{image.role}</option>{/each}
      </Select>
    {/if}
    <span class="ml-auto min-w-0 truncate pl-4 text-[11px] text-muted-foreground" data-testid="annotate-hint">
      {#if annotate.locked}This cannot be changed here: {data.draft ? 'Its partition is locked.' : 'Frozen versions are read-only.'}{:else}{hint}{/if}
    </span>
  </div>
  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
    <Resizable.Pane defaultSize={16} minSize={10}>
      <div class="h-full overflow-y-auto" data-testid="annotate-classes">
        {#if labels.length > 0}
          <h3 class="ov-section">Classification</h3>
          {#each labels as c (c.id)}
            <label class="flex items-center gap-2 px-2 py-0.5">
              <input
                type={header.schema.single_label ? 'radio' : 'checkbox'}
                name="label"
                checked={held.has(c.id)}
                disabled={annotate.locked || annotate.id === null}
                onchange={(e) => annotate.label(c.id, e.currentTarget.checked)}
                data-testid="label-{c.id}"
              />
              <span class="truncate" title={c.description}>{c.name}</span>
              {#if proposed.has(c.id)}<span class="text-muted-foreground" data-testid="label-proposed-{c.id}">proposed</span>{/if}
            </label>
          {/each}
        {/if}
        <h3 class="ov-section">Annotations</h3>
        {#each placed as c, nth (c.id)}
          <div class="mx-1.5 flex h-7 items-center gap-1.5 rounded-md px-1.5 {annotate.cls === c.id ? 'bg-primary/15' : 'hover:bg-accent'}">
            <kbd class="w-3 shrink-0 text-center text-[10px] text-muted-foreground" title="Shortcut for this class">{nth < 9 ? nth + 1 : ''}</kbd>
            <span class="size-2.5 shrink-0 rounded-full" style:background={c.color ?? 'transparent'}></span>
            <button class="min-w-0 flex-1 truncate text-left" aria-pressed={annotate.cls === c.id} title={c.description} onclick={() => choose(c.id)} data-testid="class-{c.id}">{c.name}</button>
            <span class="text-muted-foreground tabular-nums">{counts.get(c.id) ?? ''}</span>
            <button class="eye" class:off={annotate.hidden.has(c.id)} aria-label="Show {c.name}" aria-pressed={!annotate.hidden.has(c.id)} title="Show or hide" onclick={() => annotate.hide(c.id)}>
              {#if annotate.hidden.has(c.id)}<EyeOff class="size-3.5" />{:else}<Eye class="size-3.5" />{/if}
            </button>
          </div>
        {:else}
          <div class="flex flex-col items-start gap-1.5 p-2 text-muted-foreground">
            <p>Classes name what is annotated, for example a scratch or a hole.</p>
            <Button size="xs" variant="outline" onclick={() => data.follow('setup', () => (data.setup = 'classes'))} data-testid="classes-none-next">Create class…</Button>
          </div>
        {/each}
        {#if annotate.cls && annotate.selected.length > 0 && !annotate.locked}
          <Button class="m-2" size="xs" variant="outline" onclick={() => annotate.change({ set: 'class', class: annotate.cls! })} data-testid="annotate-reclass">Change selected to {data.className(annotate.cls)}</Button>
        {/if}
        <h3 class="ov-section">Compare with</h3>
        <div class="flex items-center gap-1 p-2">
          <SampleChoice {data} class="min-w-0 flex-1" bind:value={besideId} label="Sample to compare with" testid="beside-id" onchange={(id) => void annotate.compare(id.trim() || null)} />
          {#if annotate.beside}<Button size="xs" variant="ghost" onclick={() => ((besideId = ''), annotate.compare(null))} data-testid="beside-close">Close</Button>{/if}
        </div>
        <details class="p-2">
          <summary class="cursor-pointer">Assisting workflow</summary>
          <div class="mt-2"><WorkflowForm {data} choice={annotate.assistant} {types} prompts /></div>
        </details>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={60} minSize={30}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="flex min-h-0 flex-1">
          <div class="ov-place relative min-w-0 flex-1" use:carry.takes={place} data-testid="annotate-place">
            <AnnotationCanvas
              bind:this={canvas}
              {data}
              shown={annotate.shown}
              {annotate}
              extra={annotate.suggestion?.shown ?? null}
              look={annotate}
              {snap}
              {sizing}
              foot={44}
              onclass={(nth) => placed[nth] && choose(placed[nth].id)}
              label="Sample {annotate.id ?? ''}"
            />
            {#if data.overview!.samples === 0}
              <div class="absolute inset-0 grid place-items-center bg-background"><Empty title="No images yet" action="Import images…" onact={() => data.follow('setup', () => (data.setup = 'import'))} testid="annotate-none">Import images to annotate them here.</Empty></div>
            {/if}
            <div class="pointer-events-none absolute inset-x-2 bottom-2 flex flex-wrap items-end justify-between gap-1.5">
              <AnnotationTools
                {annotate}
                percent={Math.round(annotate.view.scale * (devicePixelRatio.current || 1) * 100)}
                bind:snap
                bind:sizing
                onzoom={(steps) => canvas?.zoom(steps)}
                onactual={() => canvas?.actual()}
                onfit={() => canvas?.reset()}
              />
            </div>
          </div>
          {#if annotate.beside}
            <div class="relative min-w-0 flex-1 border-l">
              <AnnotationCanvas {data} shown={annotate.beside.shown} look={annotate.linked ? annotate : annotate.other} testid="data-canvas-beside" label="Sample {annotate.beside.id}" />
              <label class="ov-float absolute bottom-2 left-2 flex items-center gap-1.5 px-2 py-1 text-[11px]" title={annotate.linkable ? 'Both images have the same size' : 'The images differ in size, so positions do not correspond'}>
                <input type="checkbox" disabled={!annotate.linkable} checked={annotate.linked} onchange={(e) => (annotate.link = e.currentTarget.checked)} />Link views
              </label>
            </div>
          {/if}
        </div>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={24} minSize={14}><AnnotationInspector {data} /></Resizable.Pane>
  </Resizable.PaneGroup>
</div>

<style>
  .step,
  .eye {
    display: flex;
    width: 26px;
    height: 26px;
    align-items: center;
    justify-content: center;
    border-radius: 7px;
  }
  .eye {
    width: 22px;
    height: 22px;
  }
  .eye.off {
    color: var(--muted-foreground);
    opacity: 0.7;
  }
  .step:hover,
  .eye:hover {
    background: var(--accent);
  }
  .step:focus-visible,
  .eye:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -1px;
  }
  .step:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
</style>
