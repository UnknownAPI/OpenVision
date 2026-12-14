<!--
  The measurements of the shown image (criterion 24): what each measures,
  physically where the calibration allows it and in pixels always, with
  the limitation stated; an annotation per measurement; remove, undo and
  redo. Measurements are temporary: they are not part of the workflow and
  are not saved.
-->
<script lang="ts">
  import { Select } from '$lib/components/ui/select';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import { carry } from '$lib/graph/carry.svelte';
  import { aside } from '$lib/graph/forms.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatValue, type Measure } from '$lib/viewer/measure';
  import type { MeasureTool } from '$lib/viewer/measure-tool.svelte';

  let { model, tool }: { model: AppModel; tool: MeasureTool } = $props();
  const used = (measure: Measure) => tool.picture !== null && aside.has(`${tool.picture.name}/${measure.label || `${measure.shape.shape} #${measure.id}`}`);

  const calibration = $derived(tool.calibration);
  const mappings = $derived(calibration?.mappings ?? []);
  const chosen = $derived(mappings.find((m) => m.node === tool.through?.node && m.port === tool.through?.port) ?? null);
  const status = $derived(
    calibration === null
      ? '…'
      : chosen
        ? `measured on ${chosen.to} through ${chosen.calibration || chosen.node} (${chosen.model}, ${chosen.unit})`
      : calibration.status === 'calibrated' && calibration.calibration
        ? `calibrated (${calibration.calibration.id || 'unnamed'} v${calibration.calibration.version}, ${calibration.calibration.unit} in frame ${calibration.frame})`
        : `pixels only: ${calibration.problem?.message ?? 'no calibration'}`,
  );
</script>

<div class="bg-panel px-2 py-1.5 text-[11px]" data-testid="measurements">
  <div class="flex flex-wrap items-center gap-1">
    <span class="font-medium">Measure</span>
    <Select class="min-w-24 max-w-40" aria-label="Measurement shape" value={tool.kind} onchange={(e) => (tool.kind = e.currentTarget.value as typeof tool.kind)}>
      <option value="segment">Distance and angle</option>
      <option value="circle">Circle</option>
      <option value="rectangle">Rectangle</option>
      <option value="polygon">Polygon (Enter ends)</option>
      <option value="polyline">Path (Enter ends)</option>
      <option value="angle">Angle (arm, corner, arm)</option>
    </Select>
    {#if mappings.length > 0}
      <Select
        class="min-w-24 max-w-40"
        aria-label="Calibration to measure through"
        data-testid="measure-through"
        value={mappings.findIndex((m) => m === chosen)}
        onchange={(e) => tool.setThrough(mappings[Number(e.currentTarget.value)] ?? null)}
      >
        <option value={-1}>Image scale</option>
        {#each mappings as m, i (`${m.node}.${m.port}`)}
          <option value={i} disabled={m.problem !== null} title={m.problem?.message}>{m.calibration || m.node}{m.problem ? ' (does not fit)' : ''}</option>
        {/each}
      </Select>
    {/if}
    <Select
      class="min-w-16 max-w-32"
      aria-label="Measurement unit"
      value={tool.unit ?? ''}
      onchange={(e) => tool.setUnit(e.currentTarget.value === '' ? null : e.currentTarget.value)}
    >
      <option value="">calibration unit</option>
      {#each calibration?.units ?? [] as unit (unit.id)}
        <option value={unit.id}>{unit.symbol}</option>
      {/each}
    </Select>
    <span class="order-last basis-full truncate text-muted-foreground" data-testid="measure-calibration" title={status}>{status}</span>
    <Button variant="ghost" size="icon-xs" title="Undo the last measurement change (Ctrl+Z in the image)" aria-label="Undo measurement" disabled={!tool.canUndo} onclick={() => tool.undo()}>
      <Undo2 />
    </Button>
    <Button variant="ghost" size="icon-xs" title="Redo (Ctrl+Y in the image)" aria-label="Redo measurement" disabled={!tool.canRedo} onclick={() => tool.redo()}>
      <Redo2 />
    </Button>
    <Button variant="ghost" size="icon-xs" title="Remove every measurement of this image" aria-label="Clear measurements" disabled={tool.items.length === 0} onclick={() => tool.clear()}>
      <Trash2 />
    </Button>
  </div>
  {#if tool.items.length === 0}
    <p class="text-muted-foreground">Drag on the image to measure. Measurements are temporary and not part of the workflow.</p>
  {/if}
  <ul>
    {#each tool.items as measure (measure.id)}
      {@const result = tool.results.get(measure.id)}
      <li
        class="flex flex-wrap items-center gap-x-1 rounded px-0.5 {tool.selected === measure.id ? 'bg-muted' : ''}"
        data-testid="measurement-{measure.id}"
      >
        <button
          class="shrink-0 touch-none font-mono"
          title="Select. Drag to a compatible property or to an annotated image."
          onpointerdown={(event) => {
            const item = tool.itemOf(measure);
            if (item) carry.press(event, item, model);
          }}
          onclick={() => !carry.moved && (tool.selected = measure.id)}>#{measure.id} {measure.shape.shape}</button
        >
        <input
          class="min-w-0 flex-1 rounded bg-field px-1"
          aria-label="Annotation of measurement {measure.id}"
          placeholder="note"
          value={measure.label}
          onchange={(e) => tool.label(measure.id, e.currentTarget.value)}
        />
        <span class="order-last basis-full pl-2" data-testid="measurement-values-{measure.id}">
          {#if result === undefined}
            …
          {:else if 'error' in result}
            <span class="text-destructive">{result.error}</span>
          {:else}
            {result.values.map(formatValue).join(' · ')}
            {#if result.limitation}<span class="block text-warning" data-testid="measurement-limitation-{measure.id}">{result.limitation}</span>{/if}
          {/if}
        </span>
        <button
          class="shrink-0 rounded px-1 hover:bg-accent {used(measure) ? 'bg-chosen' : 'text-muted-foreground'}"
          aria-pressed={used(measure)}
          title="Keep for reuse: compatible properties and annotations offer to use this shape"
          onclick={() => {
            const item = tool.itemOf(measure);
            if (item) aside.toggle(item);
          }}
          data-testid="measurement-use-{measure.id}">Use…</button
        >
        <button class="shrink-0" title="Remove (Delete)" aria-label="Remove measurement {measure.id}" onclick={() => tool.remove(measure.id)}><X class="size-3" /></button>
      </li>
    {/each}
  </ul>
</div>
