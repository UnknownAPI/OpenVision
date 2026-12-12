<script lang="ts">
  // Chooses a workflow and says what its inputs get and its outputs become.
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

  let { data, choice, types, prompts = false, outputs = true }: { data: DataModel; choice: WorkflowChoice; types: TypeMap; prompts?: boolean; outputs?: boolean } = $props();
  const header = $derived(data.overview!.header);
  const classes = $derived(header.schema.classes.filter((c) => !c.retired));
  const face = $derived(choice.face);

  const SOURCES: { from: InputSource['from']; text: string; prompt?: boolean }[] = [
    { from: 'image', text: 'the image' },
    { from: 'source_image', text: 'the source’s image' },
    { from: 'field', text: 'a metadata field' },
    { from: 'value', text: 'a constant' },
    { from: 'positive_points', text: 'points on it', prompt: true },
    { from: 'negative_points', text: 'points beside it', prompt: true },
    { from: 'box', text: 'the box drawn', prompt: true },
    { from: 'mask', text: 'the selected area', prompt: true },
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
  const numeric = (text: string) => (text.trim() === '' || !Number.isFinite(Number(text)) ? undefined : Number(text));
</script>

<div class="flex flex-col gap-2" data-testid="workflow-form">
  <div class="flex items-center gap-2">
    <Button size="xs" variant="outline" onclick={() => choice.pick()} data-testid="workflow-pick">Choose a workflow…</Button>
    {#if choice.path}<span class="truncate font-medium" title={choice.path} data-testid="workflow-name">{face?.name || fileName(choice.path)}</span>{/if}
    {#if face?.uses_model}<span class="text-muted-foreground">uses a model</span>{/if}
  </div>
  {#if face}
    {#each face.problems as p, i (i)}<p class="text-destructive" role="alert">{p}</p>{/each}
    {#each face.inputs as input (input.id)}
      {@const now = choice.inputs[input.id]}
      <div class="flex items-center gap-2" title={input.description}>
        <span class="w-32 shrink-0 truncate" class:text-destructive={choice.missing.includes(input.id)}>{input.id} <span class="text-muted-foreground">{formatType(input.type, types)}</span></span>
        <select class="ov-select" value={now?.from ?? ''} onchange={(e) => source(input.id, e.currentTarget.value)} aria-label="What {input.id} gets" data-testid="workflow-input-{input.id}">
          <option value="">{input.required ? 'nothing yet' : 'its default'}</option>
          {#each SOURCES.filter((s) => prompts || !s.prompt) as s (s.from)}<option value={s.from}>{s.text}</option>{/each}
        </select>
        {#if now?.from === 'field'}
          <select class="ov-select" value={now.field} onchange={(e) => choice.input(input.id, { from: 'field', field: e.currentTarget.value })} aria-label="Field for {input.id}">
            {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
          </select>
        {:else if now?.from === 'value'}
          <div class="min-w-32 flex-1"><ValueField value={now.value} type={input.type} {types} label={input.id} onchange={(value) => choice.input(input.id, { from: 'value', value })} /></div>
        {/if}
      </div>
    {/each}
    {#if face.variables.length > 0}
      <details>
        <summary class="cursor-pointer text-muted-foreground">{face.variables.length} settings</summary>
        {#each face.variables as v (v.id)}
          <div class="mt-1 flex items-center gap-2" title={v.description}>
            <span class="w-32 shrink-0 truncate">{v.id}</span>
            <div class="min-w-32 flex-1"><ValueField value={choice.variables[v.id] ?? v.value ?? null} type={v.type} {types} label={v.id} onchange={(value) => choice.variable(v.id, value)} /></div>
          </div>
        {/each}
      </details>
    {/if}
    {#if outputs}
      <h4 class="mt-1 text-muted-foreground">What its results become</h4>
      {#each face.outputs as output (output.id)}
        {@const now = choice.becomes[output.id]}
        <div class="flex flex-wrap items-center gap-2" title={output.description} data-testid="workflow-output-{output.id}">
          <span class="w-32 shrink-0 truncate">{output.id} <span class="text-muted-foreground">{formatType(output.type, types)}</span></span>
          <select class="ov-select" value={now?.as ?? ''} onchange={(e) => become(output, e.currentTarget.value)} aria-label="What {output.id} becomes">
            <option value="">nothing</option>
            <option value="annotations">annotations</option>
            {#if header.fields.length > 0}<option value="field">a metadata field</option>{/if}
            {#if classes.some((c) => c.measurement)}<option value="measurement">a measurement</option>{/if}
          </select>
          {#if now?.as === 'annotations'}
            <select class="ov-select" value={now.class ?? ''} onchange={(e) => change(output.id, { class: e.currentTarget.value })} aria-label="Class of {output.id}">
              <option value="">the class it names</option>
              {#each classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </select>
            <input class="ov-select w-20" placeholder="score from" value={now.minimum_score ?? ''} onchange={(e) => change(output.id, { minimum_score: numeric(e.currentTarget.value) })} aria-label="Least score of {output.id}" />
            <label class="flex items-center gap-1"><input type="checkbox" checked={now.best ?? false} onchange={(e) => change(output.id, { best: e.currentTarget.checked || undefined })} />best only</label>
            {#if output.fields.length > 0}
              <select class="ov-select" value={now.text ?? ''} onchange={(e) => change(output.id, { text: e.currentTarget.value })} aria-label="Text of {output.id}">
                <option value="">no text</option>
                {#each output.fields as f (f)}<option value={f}>text: {f}</option>{/each}
              </select>
            {:else}
              <select class="ov-select" value={now.pixels ?? ''} onchange={(e) => change(output.id, { pixels: (e.currentTarget.value || undefined) as PixelMeaning | undefined })} aria-label="Pixels of {output.id}">
                <option value="">pixels: usual</option><option value="mask">one area</option><option value="classes">class numbers</option><option value="instances">instance numbers</option>
              </select>
            {/if}
          {:else if now?.as === 'field'}
            <select class="ov-select" value={now.field} onchange={(e) => change(output.id, { field: e.currentTarget.value })} aria-label="Field of {output.id}">
              {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
            </select>
          {:else if now?.as === 'measurement'}
            <select class="ov-select" value={now.class} onchange={(e) => change(output.id, { class: e.currentTarget.value })} aria-label="Class of {output.id}">
              {#each classes.filter((c) => c.measurement) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </select>
            <input class="ov-select w-24" value={now.quantity} onchange={(e) => change(output.id, { quantity: e.currentTarget.value.trim() || now.quantity })} aria-label="Quantity of {output.id}" />
            <input class="ov-select w-14" value={now.unit} onchange={(e) => change(output.id, { unit: e.currentTarget.value.trim() || now.unit })} aria-label="Unit of {output.id}" />
          {/if}
          {#if now && now.as !== 'annotations' && output.fields.length > 0}
            <select class="ov-select" value={now.value ?? ''} onchange={(e) => change(output.id, { value: e.currentTarget.value })} aria-label="Part of {output.id}">
              <option value="">all of it</option>
              {#each output.fields as f (f)}<option value={f}>{f}</option>{/each}
            </select>
          {/if}
        </div>
      {/each}
    {/if}
  {:else}
    <p class="text-muted-foreground">A workflow file, with named inputs and outputs.</p>
  {/if}
</div>
