<script lang="ts">
  // Chooses a workflow and says what its inputs get and its outputs become.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { InputSource } from '$lib/bindings/data/InputSource';
  import type { InterfaceOutput } from '$lib/bindings/data/InterfaceOutput';
  import type { PixelMeaning } from '$lib/bindings/data/PixelMeaning';
  import type { Target } from '$lib/bindings/data/Target';
  import { Button } from '$lib/components/ui/button';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { fileName } from '$lib/format';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { WorkflowChoice } from '$lib/state/workflow-choice.svelte';
  import { formatType, initialLiteral, type TypeMap } from '$lib/types';

  let { data, choice, types, prompts = false, outputs = true, part = null }: { data: DataModel; choice: WorkflowChoice; types: TypeMap; prompts?: boolean; outputs?: boolean; /** One part alone; everything when left out. */ part?: 'pick' | 'inputs' | 'variables' | 'outputs' | null } = $props();
  const header = $derived(data.overview!.header);
  const classes = $derived(header.schema.classes.filter((c) => !c.retired));
  const face = $derived(choice.face);

  const SOURCES: { from: InputSource['from']; text: string; prompt?: boolean }[] = [
    { from: 'image', text: 'Image' },
    { from: 'source_image', text: 'Source image' },
    { from: 'field', text: 'Metadata field' },
    { from: 'value', text: 'Constant' },
    { from: 'positive_points', text: 'Points on the object', prompt: true },
    { from: 'negative_points', text: 'Points on the background', prompt: true },
    { from: 'box', text: 'Bounding box', prompt: true },
    { from: 'mask', text: 'Selected area', prompt: true },
  ];
  function source(id: string, from: string): void {
    const input = face!.inputs.find((i) => i.id === id)!;
    if (from === '') choice.input(id, null);
    else if (from === 'field') choice.input(id, { from, field: header.fields[0]?.id ?? '' });
    else if (from === 'value') choice.input(id, { from, value: initialLiteral(input.type, types) ?? null });
    else choice.input(id, { from } as InputSource);
  }

  function become(output: InterfaceOutput, as: string): void {
    const placed = classes.find((c) => (output.placed ? c.role !== 'label' : c.role === 'label')) ?? classes[0];
    if (as === '') choice.become(output.id, null);
    else if (as === 'annotations') choice.become(output.id, { as, ...(placed ? { class: placed.id } : {}) });
    else if (as === 'field') choice.become(output.id, { as, field: header.fields[0]?.id ?? '' });
    else choice.become(output.id, { as: 'measurement', class: classes.find((c) => c.measurement)?.id ?? '', quantity: 'width', unit: 'mm' });
  }
  function change(output: string, change: object): void {
    const now = choice.becomes[output];
    if (!now) return;
    const next = Object.fromEntries(Object.entries({ ...now, ...change }).filter(([, v]) => v !== undefined && v !== ''));
    choice.become(output, next as Target);
  }
</script>

<div class="flex flex-col gap-1" data-testid="workflow-form">
  {#if part === null || part === 'pick'}
  <div class="flex items-center gap-2">
    <Button size="xs" variant="outline" onclick={() => choice.pick()} data-testid="workflow-pick">Choose workflow…</Button>
    {#if choice.path}<span class="truncate font-medium" title={choice.path} data-testid="workflow-name">{face?.name || fileName(choice.path)}</span>{/if}
    {#if face?.uses_model}<span class="rounded-md bg-muted px-1.5 text-2xs text-muted-foreground">Uses a model</span>{/if}
  </div>
  {/if}
  {#if face}
    {#each face.problems as p, i (i)}<p class="text-destructive" role="alert">{p}</p>{/each}
    {#if part === null || part === 'inputs'}
    {#each face.inputs as input (input.id)}
      {@const now = choice.inputs[input.id]}
      <div class="ov-row" title="{input.description || input.id}\n{formatType(input.type, types)}">
        <span class="truncate" class:!text-destructive={choice.missing.includes(input.id)}>{input.id}</span>
        <div class="flex min-w-0 items-center gap-2">
        <Select value={now?.from ?? ''} onchange={(e) => source(input.id, e.currentTarget.value)} aria-label="Value for {input.id}" data-testid="workflow-input-{input.id}">
          <option value="">{input.required ? 'Not assigned' : 'Default value'}</option>
          {#each SOURCES.filter((s) => prompts || !s.prompt) as s (s.from)}<option value={s.from}>{s.text}</option>{/each}
        </Select>
        {#if now?.from === 'field'}
          <Select value={now.field} onchange={(e) => choice.input(input.id, { from: 'field', field: e.currentTarget.value })} aria-label="Field for {input.id}">
            {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
          </Select>
        {:else if now?.from === 'value'}
          <div class="min-w-32 flex-1"><ValueField value={now.value} type={input.type} {types} label={input.id} onchange={(value) => choice.input(input.id, { from: 'value', value })} /></div>
        {/if}
        </div>
      </div>
    {/each}
    {/if}
    {#if part === 'variables' && face.variables.length === 0}<p class="text-muted-foreground">This workflow has no configuration variables.</p>{/if}
    {#if (part === null || part === 'variables') && face.variables.length > 0}
      <details open={part === 'variables'}>
        <summary class="py-1 text-muted-foreground">Configuration variables ({face.variables.length}{Object.keys(choice.variables).length > 0 ? `, ${Object.keys(choice.variables).length} modified` : ''})</summary>
        {#each face.variables as v (v.id)}
          <div class="ov-row" title={v.description}>
            <span class="truncate">{v.id}</span>
            <div class="min-w-0"><ValueField value={choice.variables[v.id] ?? v.value ?? null} type={v.type} {types} label={v.id} onchange={(value) => choice.variable(v.id, value)} /></div>
          </div>
        {/each}
      </details>
    {/if}
    {#if outputs && (part === null || part === 'outputs')}
      <h4 class="ov-heading mt-2" title="What each workflow output is stored as">Output mapping</h4>
      {#each face.outputs as output (output.id)}
        {@const now = choice.becomes[output.id]}
        <div class="ov-row" title="{output.description || output.id}\n{formatType(output.type, types)}" data-testid="workflow-output-{output.id}">
          <span class="truncate">{output.id}</span>
          <div class="flex min-w-0 flex-wrap items-center gap-2">
          <Select value={now?.as ?? ''} onchange={(e) => become(output, e.currentTarget.value)} aria-label="Target of {output.id}">
            <option value="">Not stored</option>
            <option value="annotations">Annotations</option>
            {#if header.fields.length > 0}<option value="field">Metadata field</option>{/if}
            {#if classes.some((c) => c.measurement)}<option value="measurement">Measurement</option>{/if}
          </Select>
          {#if now?.as === 'annotations'}
            <Select value={now.class ?? ''} onchange={(e) => change(output.id, { class: e.currentTarget.value })} aria-label="Class of {output.id}">
              <option value="">Class named by the output</option>
              {#each classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </Select>
            <NumberField class="w-32" optional placeholder="Minimum score" value={now.minimum_score ?? null} onchange={(v) => change(output.id, { minimum_score: v ?? undefined })} label="Minimum score of {output.id}" />
            <label class="flex items-center gap-1"><input type="checkbox" checked={now.best ?? false} onchange={(e) => change(output.id, { best: e.currentTarget.checked || undefined })} />Highest score only</label>
            {#if output.fields.length > 0}
              <Select value={now.text ?? ''} onchange={(e) => change(output.id, { text: e.currentTarget.value })} aria-label="Text of {output.id}">
                <option value="">No text</option>
                {#each output.fields as f (f)}<option value={f}>text: {f}</option>{/each}
              </Select>
            {:else}
              <Select value={now.pixels ?? ''} onchange={(e) => change(output.id, { pixels: (e.currentTarget.value || undefined) as PixelMeaning | undefined })} aria-label="Pixels of {output.id}">
                <option value="">Default mask encoding</option><option value="mask">Single area</option><option value="classes">Class indices</option><option value="instances">Instance indices</option>
              </Select>
            {/if}
          {:else if now?.as === 'field'}
            <Select value={now.field} onchange={(e) => change(output.id, { field: e.currentTarget.value })} aria-label="Field of {output.id}">
              {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
            </Select>
          {:else if now?.as === 'measurement'}
            <Select value={now.class} onchange={(e) => change(output.id, { class: e.currentTarget.value })} aria-label="Class of {output.id}">
              {#each classes.filter((c) => c.measurement) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </Select>
            <input class="ov-field w-24" value={now.quantity} onchange={(e) => change(output.id, { quantity: e.currentTarget.value.trim() || now.quantity })} aria-label="Quantity of {output.id}" />
            <input class="ov-field w-14" value={now.unit} onchange={(e) => change(output.id, { unit: e.currentTarget.value.trim() || now.unit })} aria-label="Unit of {output.id}" />
          {/if}
          {#if now && now.as !== 'annotations' && output.fields.length > 0}
            <Select value={now.value ?? ''} onchange={(e) => change(output.id, { value: e.currentTarget.value })} aria-label="Part of {output.id}">
              <option value="">Entire value</option>
              {#each output.fields as f (f)}<option value={f}>{f}</option>{/each}
            </Select>
          {/if}
          </div>
        </div>
      {/each}
    {/if}
  {:else}
    <p class="text-muted-foreground">{part === null || part === 'pick' ? 'Select a workflow with declared inputs and outputs.' : 'No workflow is chosen as the source yet.'}</p>
  {/if}
</div>
