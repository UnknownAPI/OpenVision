<script lang="ts">
  // The annotation editor: classes and tools, the picture, and what is
  // known of the annotations selected.
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import type { AnnotateTool } from '$lib/state/annotate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import AnnotationCanvas from './AnnotationCanvas.svelte';
  import AnnotationInspector from './AnnotationInspector.svelte';
  import { number } from './show';
  import WorkflowForm from './WorkflowForm.svelte';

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
  const paints = $derived(annotate.paints(annotate.definition));
  const isDraw = (id: string) => typeof annotate.tool === 'object' && annotate.tool.draw === id;

  /** What the assisting workflow is told of what a person points at. */
  const reads = $derived(new Set(Object.values(annotate.assistant.inputs).map((i) => i.from)));

  let canvas = $state<ReturnType<typeof AnnotationCanvas> | null>(null);
  let snap = $state(false);
  let besideId = $state('');

  // The first class with a place is the one drawn unless another is chosen.
  $effect(() => {
    if (annotate.cls === null || !data.classes.has(annotate.cls)) annotate.cls = placed[0]?.id ?? null;
  });
  // A sample selected in the list is the one to annotate.
  $effect(() => {
    if (annotate.id !== null || data.total === 0) return;
    const index = data.anchor ?? 0;
    const row = data.row(index);
    if (row) void annotate.open(row.id, index);
  });

  function choose(id: string): void {
    annotate.cls = id;
    const tool = annotate.tool;
    const definition = data.classes.get(id) ?? null;
    // A tool the class cannot be drawn with gives way to one it can.
    if (typeof tool === 'object' && !annotate.typesOf(definition).some((t) => t.id === tool.draw)) {
      const first = annotate.typesOf(definition)[0];
      annotate.tool = first ? { draw: first.id } : annotate.paints(definition) ? 'brush' : 'select';
    }
  }
  const use = (tool: AnnotateTool) => (annotate.tool = tool);
  const HINT = {
    select: 'Click selects, Shift adds, dragging moves. Arrows move by a pixel, Delete removes.',
    brush: 'Paint. Ctrl and the wheel or [ ] change the size.',
    eraser: 'Erase from the selected area. Ctrl and the wheel or [ ] change the size.',
    fill: 'Click a hole or a gap of the selected area to fill it.',
    assist: 'Click on the object; Alt or the right button marks what is not it. Enter accepts, Escape gives up.',
    'assist-box': 'Drag a box around the object.',
  };
  const hint = $derived.by(() => {
    const tool = annotate.tool;
    if (typeof tool !== 'object') return HINT[tool];
    const gesture = drawable.find((t) => t.id === tool.draw)?.gesture;
    if (gesture?.kind === 'clicks') return 'Click each point; Enter, a double click or the first point ends it. Backspace takes the last one back.';
    return gesture?.kind === 'click' ? 'Click where it is.' : 'Drag it.';
  });
</script>

<div class="flex h-full min-h-0 flex-col" data-testid="data-annotate-view">
  <div class="flex shrink-0 flex-wrap items-center gap-1 border-b bg-panel px-2 py-1" role="toolbar" aria-label="Annotation tools">
    <Button size="xs" variant="ghost" onclick={() => annotate.step(-1)} disabled={!annotate.index} title="P" data-testid="annotate-previous">Previous</Button>
    <Button size="xs" variant="ghost" onclick={() => annotate.step(1)} disabled={annotate.index === null || annotate.index + 1 >= data.total} title="N" data-testid="annotate-next">Next</Button>
    <span class="max-w-48 truncate px-1" data-testid="annotate-sample" data-sample={annotate.id}>
      {annotate.sample ? `${annotate.sample.name}${annotate.index === null ? '' : `, ${annotate.index + 1} of ${data.total}`}` : 'no sample'}
    </span>
    {#if (annotate.sample?.images?.length ?? 0) > 1}
      <select
        class="ov-select"
        aria-label="Image of the sample"
        value={annotate.role ?? ''}
        onchange={(e) => {
          annotate.role = e.currentTarget.value || null;
          void annotate.refresh();
        }}
      >
        {#each annotate.sample!.images! as image, i (image.role)}<option value={i === 0 ? '' : image.role}>{image.role}</option>{/each}
      </select>
    {/if}
    <span class="mx-1 h-4 border-l"></span>
    <Button size="xs" variant={annotate.tool === 'select' ? 'default' : 'ghost'} onclick={() => use('select')} title="V" data-testid="tool-select">Select</Button>
    {#each drawable as t (t.id)}
      <Button size="xs" variant={isDraw(t.id) ? 'default' : 'ghost'} disabled={annotate.locked} onclick={() => use({ draw: t.id })} data-testid="tool-{t.id}">{t.name}</Button>
    {/each}
    {#if paints || annotate.only}
      <Button size="xs" variant={annotate.tool === 'brush' ? 'default' : 'ghost'} disabled={annotate.locked} onclick={() => use('brush')} title="B" data-testid="tool-brush">Brush</Button>
      <Button size="xs" variant={annotate.tool === 'eraser' ? 'default' : 'ghost'} disabled={annotate.locked} onclick={() => use('eraser')} title="E" data-testid="tool-eraser">Eraser</Button>
      <Button size="xs" variant={annotate.tool === 'fill' ? 'default' : 'ghost'} disabled={annotate.locked || !annotate.only} onclick={() => use('fill')} data-testid="tool-fill">Fill</Button>
      <label class="flex items-center gap-1" title="Radius of the brush in pixels">
        <input type="number" class="ov-select w-14" min="0.5" max="500" step="0.5" bind:value={annotate.radius} aria-label="Radius of the brush" data-testid="brush-radius" />px
      </label>
      <label class="flex items-center gap-1" title="Pixels painted are taken from the other areas"><input type="checkbox" bind:checked={annotate.exclusive} />no overlap</label>
    {/if}
    {#if annotate.assistant.ready && reads.has('positive_points')}
      <Button size="xs" variant={annotate.tool === 'assist' ? 'default' : 'ghost'} disabled={annotate.locked} onclick={() => use('assist')} data-testid="tool-assist">Point and find</Button>
    {/if}
    {#if annotate.assistant.ready && reads.has('box')}
      <Button size="xs" variant={annotate.tool === 'assist-box' ? 'default' : 'ghost'} disabled={annotate.locked} onclick={() => use('assist-box')} data-testid="tool-assist-box">Box and find</Button>
    {/if}
    {#if annotate.suggestion}
      <Button size="xs" disabled={annotate.suggestion.found.annotations.length === 0} onclick={() => annotate.accept()} data-testid="assist-accept">
        Keep {annotate.suggestion.found.annotations.length} found ({number(annotate.suggestion.found.duration_ms, 3)} ms)
      </Button>
      {#if annotate.refines}
        <Button size="xs" variant="outline" title="Asks again with the same points, starting from the area found" onclick={() => annotate.assist(true)} data-testid="assist-refine">Refine</Button>
      {/if}
      <Button size="xs" variant="ghost" onclick={() => annotate.forgetPrompts()}>Give up</Button>
    {/if}
    {#if annotate.assisting}<span data-testid="assist-busy">finding…</span>{/if}
    <span class="ml-auto flex items-center gap-2">
      <label class="flex items-center gap-1" title="To pixel corners and points of other annotations"><input type="checkbox" bind:checked={snap} />snap</label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={annotate.labels} />names</label>
      <label class="flex items-center gap-1">areas <input type="range" min="0" max="1" step="0.05" class="w-16" bind:value={annotate.opacity} aria-label="Opacity of the areas" /></label>
      <Button size="xs" variant="ghost" onclick={() => canvas?.reset()} title="0">Fit</Button>
      <Button size="xs" variant="ghost" onclick={() => canvas?.actual()} title="1">1:1</Button>
    </span>
  </div>
  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
    <Resizable.Pane defaultSize={16} minSize={10}>
      <div class="h-full overflow-y-auto" data-testid="annotate-classes">
        {#if labels.length > 0}
          <h3 class="ov-section">What the sample is</h3>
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
        <h3 class="ov-section">What is drawn</h3>
        {#each placed as c (c.id)}
          <div class="flex items-center gap-1 px-2 py-0.5 {annotate.cls === c.id ? 'bg-primary/20' : ''}">
            <span class="size-2.5 shrink-0 rounded-full border" style:background={c.color ?? 'transparent'}></span>
            <button class="min-w-0 flex-1 truncate text-left" aria-pressed={annotate.cls === c.id} title={c.description} onclick={() => choose(c.id)} data-testid="class-{c.id}">{c.name}</button>
            <span class="text-muted-foreground">{counts.get(c.id) ?? ''}</span>
            <input type="checkbox" checked={!annotate.hidden.has(c.id)} onchange={() => annotate.hide(c.id)} aria-label="Show {c.name}" />
          </div>
        {:else}
          <p class="p-2 text-muted-foreground">Define classes under “Classes, partitions, files”.</p>
        {/each}
        {#if annotate.cls && annotate.selected.length > 0 && !annotate.locked}
          <Button class="m-2" size="xs" variant="outline" onclick={() => annotate.change({ set: 'class', class: annotate.cls! })} data-testid="annotate-reclass">Make the selected {data.className(annotate.cls)}</Button>
        {/if}
        <h3 class="ov-section">Beside it</h3>
        <form
          class="flex items-center gap-1 p-2"
          onsubmit={(e) => {
            e.preventDefault();
            void annotate.compare(besideId.trim() || null);
          }}
        >
          <input class="ov-select flex-1" bind:value={besideId} placeholder="sample id" aria-label="Sample to show beside" data-testid="beside-id" />
          <Button size="xs" variant="outline" type="submit" data-testid="beside-show">Show</Button>
          {#if annotate.beside}<Button size="xs" variant="ghost" onclick={() => annotate.compare(null)}>Hide</Button>{/if}
        </form>
        <details class="border-t p-2">
          <summary class="cursor-pointer">A workflow that helps</summary>
          <div class="mt-2"><WorkflowForm {data} choice={annotate.assistant} {types} prompts /></div>
        </details>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={60} minSize={30}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="flex min-h-0 flex-1">
          <div class="min-w-0 flex-1"><AnnotationCanvas bind:this={canvas} {data} shown={annotate.shown} {annotate} extra={annotate.suggestion?.shown ?? null} look={annotate} {snap} label="Sample {annotate.id ?? ''}" /></div>
          {#if annotate.beside}
            <div class="min-w-0 flex-1 border-l">
              <AnnotationCanvas {data} shown={annotate.beside.shown} look={annotate.linked ? annotate : annotate.other} testid="data-canvas-beside" label="Sample {annotate.beside.id}" />
            </div>
          {/if}
        </div>
        <p class="flex shrink-0 items-center gap-2 border-t bg-panel px-2 py-0.5 text-[11px] text-muted-foreground">
          {#if annotate.locked}This cannot be changed here: {data.draft ? 'its partition is locked.' : 'a version never changes.'}{:else}{hint}{/if}
          {#if annotate.beside}
            <label class="ml-auto flex items-center gap-1" title={annotate.linkable ? 'Both images have the same size' : 'The images have different sizes: their positions do not correspond'}>
              <input type="checkbox" disabled={!annotate.linkable} checked={annotate.linked} onchange={(e) => (annotate.link = e.currentTarget.checked)} />move together
            </label>
          {/if}
        </p>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={24} minSize={14}><AnnotationInspector {data} /></Resizable.Pane>
  </Resizable.PaneGroup>
</div>
