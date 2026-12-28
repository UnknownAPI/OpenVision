<script lang="ts">
  // The annotations of the sample, and everything known of the selected one.
  import { Select } from '$lib/components/ui/select';
  import type { Annotation } from '$lib/bindings/data/Annotation';
  import type { MeasurementKind } from '$lib/bindings/data/MeasurementKind';
  import type { MeasurementReference } from '$lib/bindings/data/MeasurementReference';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { TextContent } from '$lib/bindings/data/TextContent';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import { Button } from '$lib/components/ui/button';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import { aside, Form, formOf, spaceOf } from '$lib/graph/forms.svelte';
  import type { Item } from '$lib/graph/item';
  import { samplePlace } from '$lib/shell/drops';
  import type { DataModel } from '$lib/state/data.svelte';
  import Parameters from './Parameters.svelte';
  import { number, titled, words } from './show';

  let { data }: { data: DataModel } = $props();
  const annotate = $derived(data.annotate);
  const only = $derived(annotate.only);
  const definition = $derived(only ? (data.classes.get(only.class) ?? null) : null);
  const fixed = $derived(annotate.locked || (only?.locked ?? false));
  const overlays = $derived(new Map((annotate.shown?.drawing.annotations ?? []).map((a) => [a.id, a])));

  const REVIEWS: { state: ReviewState; text: string; key?: string }[] = [
    { state: 'accepted', text: 'Accept', key: 'A' },
    { state: 'needs_correction', text: 'Needs correction' },
    { state: 'rejected', text: 'Reject', key: 'X' },
    { state: 'awaiting_review', text: 'Ask for review' },
  ];
  const KINDS: MeasurementKind[] = ['specification', 'nominal_design', 'human_estimate', 'independent_reference', 'workflow_measurement', 'synthetic'];
  /** Its shape as something to use elsewhere. */
  function formed(a: Annotation): Item | null {
    const { geometry } = a;
    const drawing = annotate.shown?.drawing;
    if (!geometry || !drawing) return null;
    const drawn = { dataset: data.path!, sample: annotate.id!, annotation: a.id, ...(a.image ? { image: a.image } : {}) };
    return formOf(`${data.className(a.class)} ${a.id}`, new Form(`sample ${annotate.id}`, spaceOf(annotate.shown!.image), Promise.resolve([geometry]), drawn));
  }
  const place = $derived(samplePlace(data));
  /** What was set aside fits on this sample: the way without dragging. */
  const offered = $derived(aside.item && place.does(aside.item, { copy: false, x: 0.5 }));
  async function proposeAside(): Promise<void> {
    const { item } = aside;
    if (item && (await place.take(item, { copy: false, x: 0.5 })) && aside.item === item) aside.item = null;
  }
  let note = $state('');
  // A remark is about the annotation it was written for.
  $effect(() => {
    void only?.id;
    note = '';
  });
  async function review(state: ReviewState): Promise<void> {
    await annotate.review(state, note);
    note = '';
  }

  function text(a: Annotation, change: Partial<TextContent>): void {
    void annotate.change({ set: 'text', text: { ...(a.text ?? { text: '' }), ...change } });
  }
  const whole = (value: string) => (value.trim() === '' || !Number.isFinite(Number(value)) ? undefined : Number(value));
  function measurement(a: Annotation, change: Partial<MeasurementReference>): void {
    const now = a.measurement ?? { quantity: 'width', unit: 'mm', kind: 'human_estimate' as const };
    const next = Object.fromEntries(Object.entries({ ...now, ...change }).filter(([, v]) => v !== undefined));
    void annotate.change({ set: 'measurement', measurement: next as MeasurementReference });
  }
  async function calibrate(a: Annotation): Promise<void> {
    const calibration = await data.pickCalibration();
    // Another annotation may have been selected meanwhile.
    if (calibration && only?.id === a.id) measurement(only, { calibration });
  }
</script>

<div class="h-full overflow-y-auto" data-testid="annotation-inspector">
  {#if aside.item && offered}
    <div class="flex items-center gap-1.5 p-2 text-2xs">
      <span class="min-w-0 flex-1">{offered}</span>
      <Button size="xs" onclick={proposeAside} data-testid="propose-aside">Propose</Button>
      <Button size="xs" variant="ghost" onclick={() => (aside.item = null)}>No</Button>
    </div>
  {/if}
  {#each annotate.sample?.images ?? [] as i (i.role)}
    {#if i.calibration}<p class="truncate px-2 py-1 text-muted-foreground" title={`${i.calibration.path ?? ''} ${i.calibration.checksum ?? ''}`} data-testid="image-calibration">{i.role}: calibrated with {i.calibration.name}</p>{/if}
  {/each}
  <h3 class="ov-section">Annotations</h3>
  <ul class="max-h-56 overflow-y-auto">
    {#each annotate.sample?.annotations ?? [] as a (a.id)}
      {@const drawn = overlays.get(a.id)}
      <li class="mx-1.5 flex h-7 items-center gap-1 rounded-md px-1.5 {annotate.selected.includes(a.id) ? 'bg-primary/15' : 'hover:bg-accent'}">
        <button
          class="min-w-0 flex-1 touch-none truncate text-left"
          title={a.geometry ? 'Drag its shape to the workflow, to a property that takes one' : undefined}
          onpointerdown={(e) => {
            const item = formed(a);
            if (item && !e.shiftKey && !e.metaKey) carry.press(e, item, data.app);
          }}
          onclick={(e) => carry.moved && a.geometry ? undefined : (e.shiftKey || e.ctrlKey || e.metaKey ? annotate.toggle(a.id) : annotate.select([a.id]))}
          data-testid="annotation-{a.id}"
          data-class={a.class}
          data-state={a.state}
        >
          <span class="mr-1 inline-block size-2 rounded-full" style:background={drawn?.color ?? 'transparent'}></span>{data.className(a.class)}
          <span class="text-muted-foreground">{a.geometry ? '' : 'whole sample, '}{words(a.state)}{a.score === undefined ? '' : `, ${number(a.score, 3)}`}{a.text ? `, “${a.text.text}”` : ''}</span>
        </button>
        {#if drawn?.error}<span class="text-destructive" title={drawn.error}>!</span>{/if}
        {#if a.geometry}
          <button class="grid size-[22px] shrink-0 place-items-center rounded-md hover:bg-accent {annotate.hidden.has(a.id) ? 'text-muted-foreground opacity-70' : ''}" aria-label="Show {a.id}" aria-pressed={!annotate.hidden.has(a.id)} title="Show or hide" onclick={() => annotate.hide(a.id)}>
            {#if annotate.hidden.has(a.id)}<EyeOff class="size-3.5" />{:else}<Eye class="size-3.5" />{/if}
          </button>
        {/if}
      </li>
    {:else}
      <li class="p-2 text-muted-foreground">{annotate.sample ? 'No annotations yet.' : 'Select a sample in the list.'}</li>
    {/each}
  </ul>

  {#if annotate.selected.length > 0}
    <h3 class="ov-section">{annotate.selected.length} selected</h3>
    <div class="flex flex-col gap-2 p-2">
      {#if !annotate.locked}
        <div class="flex flex-wrap gap-1">
          {#each REVIEWS as r (r.state)}
            <Button size="xs" variant={r.state === 'accepted' ? 'default' : 'outline'} title={r.key ? `${r.text}. A suggested shape also with the key ${r.key}` : undefined} onclick={() => review(r.state)} data-testid="review-{r.state}">{r.text}</Button>
          {/each}
        </div>
        <input class="ov-field" bind:value={note} placeholder="Review note" aria-label="Review note" data-testid="review-note" />
        <div class="flex flex-wrap gap-1">
          <Button size="xs" variant="ghost" onclick={() => annotate.copy()} title="Ctrl+C">Copy</Button>
          <Button size="xs" variant="ghost" disabled={!annotate.clipboard} onclick={() => annotate.paste()} title="Ctrl+V">Paste</Button>
          <Button size="xs" variant="ghost" onclick={() => annotate.duplicate()} title="Ctrl+D">Duplicate</Button>
          <Button size="xs" variant="ghost" onclick={() => annotate.change({ set: 'to_mask' })} data-testid="annotate-to-mask">Convert to area</Button>
          <Button size="xs" variant="ghost" onclick={() => annotate.change({ set: 'fill_holes' })}>Fill holes</Button>
          <Button size="xs" variant="ghost" onclick={() => annotate.change({ set: 'locked', locked: !only?.locked })}>{only?.locked ? 'Release' : 'Hold'}</Button>
          <Button size="xs" variant="destructive" onclick={() => annotate.remove()} data-testid="annotate-remove">{annotate.corner ? 'Remove vertex' : 'Delete'}</Button>
        </div>
        {#if annotate.selected.length > 1}
          <div class="flex flex-wrap items-center gap-1">
            <span class="text-muted-foreground">Combine with the previously selected:</span>
            <Button size="xs" variant="outline" onclick={() => annotate.combine('union')} data-testid="combine-union">Join</Button>
            <Button size="xs" variant="outline" onclick={() => annotate.combine('difference')}>Subtract others</Button>
            <Button size="xs" variant="outline" onclick={() => annotate.combine('intersection')}>Intersect</Button>
          </div>
        {/if}
      {:else if only}
        <Button class="self-start" size="xs" variant="ghost" onclick={() => annotate.copy()}>Copy</Button>
      {/if}

      {#if only}
        {#key `${only.id}/${only.revision}`}
          <dl class="grid grid-cols-[auto_1fr] gap-x-2 [&>dt]:text-muted-foreground">
            <dt>id</dt>
            <dd class="font-mono">{only.id}</dd>
            <dt>made by</dt>
            <dd>{[only.source, only.author].filter(Boolean).join(', ')}</dd>
            {#if only.modified ?? only.created}<dt>changed</dt>
              <dd>{(only.modified ?? only.created)!.slice(0, 16).replace('T', ' ')}</dd>{/if}
            {#if only.score !== undefined}<dt>score</dt>
              <dd>{number(only.score)}</dd>{/if}
            {#each only.provenance?.resources ?? [] as r, i (i)}
              <dt>{r.kind}</dt>
              <dd class="truncate" title={`${r.path ?? r.name} ${r.checksum ?? ''}`}>{r.name}{r.version ? ` ${r.version}` : ''}</dd>
            {/each}
            {#if only.provenance?.from_sample}<dt>carried from</dt>
              <dd class="font-mono">{only.provenance.from_sample}/{only.provenance.from_annotation}</dd>{/if}
            {#if only.provenance?.format}<dt>imported as</dt>
              <dd>{only.provenance.format}</dd>{/if}
            {#if only.provenance?.proposed}<dt>corrected</dt>
              <dd>original proposal retained</dd>{/if}
          </dl>
          <label class="flex items-center gap-1" title="Excluded from evaluations instead of counted as a miss">
            <input type="checkbox" disabled={fixed} checked={only.difficult ?? false} onchange={(e) => annotate.change({ set: 'difficult', difficult: e.currentTarget.checked })} />Ambiguous
          </label>

          {#if definition?.attributes?.length}
            <Parameters
              fields={definition.attributes}
              values={only.attributes ?? {}}
              disabled={fixed}
              onchange={(attribute, value) => annotate.change({ set: 'attribute', attribute, value })}
            />
          {/if}

          {#if definition?.text || only.text}
            <fieldset class="flex flex-col gap-1 border p-2 rounded-md">
              <legend class="px-1 text-muted-foreground">Text, exactly as printed</legend>
              <input
                class="ov-field font-mono"
                disabled={fixed || (only.text?.unreadable ?? false)}
                value={only.text?.text ?? ''}
                onchange={(e) => text(only, { text: e.currentTarget.value })}
                aria-label="Transcription"
                data-testid="annotation-text"
              />
              <label class="flex items-center gap-1"><input type="checkbox" disabled={fixed} checked={only.text?.unreadable ?? false} onchange={(e) => text(only, { unreadable: e.currentTarget.checked, ...(e.currentTarget.checked ? { text: '' } : {}) })} />cannot be read</label>
              <div class="flex gap-2">
                <label class="flex items-center gap-1">order <input class="ov-field w-12" disabled={fixed} value={only.text?.order ?? ''} onchange={(e) => text(only, { order: whole(e.currentTarget.value) })} /></label>
                <label class="flex items-center gap-1">direction <input class="ov-field w-14" disabled={fixed} value={only.text?.direction ?? ''} onchange={(e) => text(only, { direction: whole(e.currentTarget.value) })} />°</label>
              </div>
            </fieldset>
          {/if}

          {#if definition?.measurement || only.measurement}
            {@const m = only.measurement}
            <fieldset class="flex flex-col gap-1 border p-2 rounded-md" data-testid="annotation-measurement">
              <legend class="px-1 text-muted-foreground">Ground truth measurement</legend>
              <div class="flex gap-1">
                <input class="ov-field flex-1" disabled={fixed} value={m?.quantity ?? ''} placeholder="quantity" onchange={(e) => measurement(only, { quantity: e.currentTarget.value.trim() })} aria-label="Quantity" />
                <input class="ov-field w-12" disabled={fixed} value={m?.unit ?? ''} placeholder="unit" onchange={(e) => measurement(only, { unit: e.currentTarget.value.trim() })} aria-label="Unit" />
              </div>
              <Select disabled={fixed} value={m?.kind ?? 'human_estimate'} onchange={(e) => measurement(only, { kind: e.currentTarget.value as MeasurementKind })} aria-label="Reference method">
                {#each KINDS as k (k)}<option value={k}>{titled(k)}</option>{/each}
              </Select>
              <div class="grid grid-cols-2 gap-1">
                {#each ['value', 'uncertainty', 'nominal', 'lower', 'upper'] as const as part (part)}
                  <label class="flex items-center gap-1"><span class="w-16">{part}</span><input class="ov-field min-w-0 flex-1" disabled={fixed} value={m?.[part] ?? ''} onchange={(e) => measurement(only, { [part]: whole(e.currentTarget.value) })} data-testid="measurement-{part}" /></label>
                {/each}
              </div>
              <input class="ov-field" disabled={fixed} value={m?.instrument ?? ''} placeholder="instrument" onchange={(e) => measurement(only, { instrument: e.currentTarget.value.trim() || undefined })} aria-label="Instrument" />
              <div class="flex items-center gap-1">
                <span class="min-w-0 flex-1 truncate" title={m?.calibration?.checksum} data-testid="measurement-calibration">{m?.calibration?.name ?? 'no calibration'}</span>
                <Button size="xs" variant="outline" disabled={fixed} onclick={() => calibrate(only)} data-testid="measurement-calibration-pick">Choose…</Button>
                {#if m?.calibration}<Button size="xs" variant="ghost" disabled={fixed} onclick={() => measurement(only, { calibration: undefined })}>Remove calibration</Button>{/if}
              </div>
            </fieldset>
          {/if}

          {#if only.geometry}
            {@const geometry = only.geometry}
            <details class="border p-2 rounded-md">
              <summary class="cursor-pointer text-muted-foreground">{data.app.types.get(geometry.type)?.display_name ?? geometry.type}</summary>
              <Button class="mt-1" size="xs" variant={aside.has(formed(only)!.id) ? 'secondary' : 'outline'} aria-pressed={aside.has(formed(only)!.id)} title="Keep for a workflow: compatible properties offer to use this shape" onclick={() => aside.toggle(formed(only)!)} data-testid="annotation-use">Use in the workflow…</Button>
              <div class="mt-1">
                <ValueField value={geometry.value} type={geometry.type} types={data.app.types} disabled={fixed} label="Form" onchange={(value) => annotate.change({ set: 'geometry', geometry: { type: geometry.type, value } })} />
              </div>
            </details>
          {/if}
          {#if only.notes?.length}
            <ul class="border-t pt-1">
              {#each only.notes as n, i (i)}<li><span class="text-muted-foreground">{n.at.slice(0, 16).replace('T', ' ')} {n.by ?? ''} {words(n.state)}</span> {n.text ?? ''}</li>{/each}
            </ul>
          {/if}
        {/key}
      {/if}
    </div>
  {/if}
</div>
