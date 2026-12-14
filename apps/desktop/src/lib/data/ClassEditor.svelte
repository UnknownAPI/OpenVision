<script lang="ts">
  // One class of the annotation schema. What every class has comes first; what
  // only its annotation type has follows; rules and additional data are folded,
  // and say in their heading what is set. A class without a position is never
  // asked about geometry.
  import Images from '@lucide/svelte/icons/images';
  import Plus from '@lucide/svelte/icons/plus';
  import X from '@lucide/svelte/icons/x';
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import type { ClassRole } from '$lib/bindings/data/ClassRole';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import type { Skeleton } from '$lib/bindings/data/Skeleton';
  import type { TypeDefinition } from '$lib/bindings/TypeDefinition';
  import { Button } from '$lib/components/ui/button';
  import { ColorPicker } from '$lib/components/ui/color';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { below, OUTCOMES, ROLES, roleName, rules } from './classes';
  import FieldList from './FieldList.svelte';
  import More from './More.svelte';
  import { identifier } from './show';

  let {
    cls,
    classes,
    forms,
    used,
    disabled,
    onchange,
    onshow,
    ondelete,
  }: {
    cls: ClassDefinition;
    classes: readonly ClassDefinition[];
    /** Geometry that can be drawn or painted. */
    forms: readonly TypeDefinition[];
    /** How many samples have it; null: not known yet. */
    used: number | null;
    disabled: boolean;
    onchange: (next: ClassDefinition) => unknown;
    onshow: () => void;
    ondelete: () => void;
  } = $props();

  /** What has no value is not written. */
  function change(part: Partial<Record<keyof ClassDefinition, unknown>>): void {
    const empty = (v: unknown) => v === undefined || v === '' || v === false || (Array.isArray(v) && v.length === 0);
    void onchange(Object.fromEntries(Object.entries({ ...cls, ...part }).filter(([, v]) => !empty(v))) as unknown as ClassDefinition);
  }
  /** A classification has no geometry, and only it has an outcome. */
  function turn(role: ClassRole): void {
    if (role === 'label') change({ role, types: undefined, skeleton: undefined, text: undefined, minimum_area: undefined, maximum_area: undefined, maximum_overlap: undefined });
    else change({ role, acceptance: undefined });
  }
  const placed = $derived(cls.role !== 'label');
  const under = $derived(below(classes, cls.id));
  const extras = $derived([cls.measurement ? 'ground truth measurement' : '', cls.text ? 'transcription' : '', cls.attributes?.length ? `${cls.attributes.length} ${cls.attributes.length === 1 ? 'attribute' : 'attributes'}` : ''].filter(Boolean).join(', '));

  const points = $derived(cls.skeleton?.points ?? []);
  const edges = $derived(cls.skeleton?.edges ?? []);
  const pointName = (id: string) => points.find((p) => p.id === id)?.name ?? id;
  const draws = (next: Skeleton) => change({ skeleton: next.points.length > 0 ? next : undefined });
  let landmark = $state('');
  let from = $state('');
  let to = $state('');
  const landmarkId = $derived(identifier(landmark));
  const newLandmark = $derived(landmarkId !== '' && !points.some((p) => p.id === landmarkId));
  const joinable = $derived(from !== '' && to !== '' && from !== to && !edges.some(([a, b]) => (a === from && b === to) || (a === to && b === from)));
</script>

{#snippet pair(title: string, least: 'minimum_count' | 'minimum_area', most: 'maximum_count' | 'maximum_area', whole: boolean, unit: string)}
  <div class="ov-row">
    <span>{title}</span>
    <span class="flex items-center gap-1.5">
      <NumberField class="w-28" {disabled} optional {whole} {unit} min={0} max={cls[most] ?? null} placeholder="No minimum" value={cls[least] ?? null} onchange={(n) => change({ [least]: n ?? undefined })} label="{title}, minimum" />
      to
      <NumberField class="w-28" {disabled} optional {whole} {unit} min={cls[least] ?? 0} placeholder="No maximum" value={cls[most] ?? null} onchange={(n) => change({ [most]: n ?? undefined })} label="{title}, maximum" />
    </span>
  </div>
{/snippet}

<div class="flex max-w-2xl min-w-0 flex-col gap-4" data-testid="class-form">
  <header class="flex items-center gap-2">
    <ColorPicker class="size-7" {disabled} value={cls.color ?? null} onchange={(color) => change({ color })} used={classes.flatMap((c) => (c.color && c.id !== cls.id ? [{ color: c.color, name: c.name }] : []))} label="Colour of {cls.name}" testid="class-color" />
    <input class="ov-field h-7! min-w-0 flex-1 text-sm! font-semibold" {disabled} value={cls.name} onchange={(e) => change({ name: e.currentTarget.value.trim() || cls.name })} aria-label="Name" data-testid="class-name" />
    <Button size="xs" variant="outline" title={used === 0 ? 'No annotation uses this class' : 'Show the samples with annotations of this class'} onclick={onshow} data-testid="class-samples"><Images />{used === null ? 'Samples' : used === 1 ? '1 sample' : `${used} samples`}</Button>
    {#if !disabled}
      <More testid="class-more" label="Deprecate or delete this class">
        <button onclick={() => change({ retired: !cls.retired })} data-testid="class-deprecate">{cls.retired ? 'Reinstate class' : 'Deprecate class'}<small class="block text-muted-foreground">{cls.retired ? 'Offer it again for new annotations' : 'Keep its annotations; do not offer it for new ones'}</small></button>
        <button class="text-destructive" onclick={ondelete} data-testid="class-remove">Delete class…</button>
      </More>
    {/if}
  </header>
  {#if cls.retired}<p class="rounded-lg bg-field px-3 py-2"><strong class="font-semibold">Deprecated.</strong> Existing annotations stay valid. The class is not offered for new ones.</p>{/if}

  <section class="flex flex-col gap-1">
    <div class="ov-row">
      <span>Annotation type</span>
      {#if used === 0 && !disabled}
        <Select value={cls.role} onchange={(e) => turn(e.currentTarget.value as ClassRole)} aria-label="Annotation type" data-testid="class-kind">
          {#each ROLES as r (r.role)}<option value={r.role} title={r.about}>{r.name}</option>{/each}
        </Select>
      {:else}<span title="The type can be changed while no annotation uses the class">{roleName(cls.role)}</span>{/if}
    </div>
    <label class="ov-row items-start!"><span class="pt-1">Description</span><textarea class="ov-field h-14" {disabled} value={cls.description ?? ''} placeholder="When does this class apply, and when does it not?" onchange={(e) => change({ description: e.currentTarget.value.trim() })}></textarea></label>
    {#if classes.length > 1}
      <label class="ov-row">
        <span>Parent class</span>
        <Select {disabled} value={cls.parent ?? ''} onchange={(e) => change({ parent: e.currentTarget.value })} data-testid="class-parent">
          <option value="">None</option>
          {#each classes.filter((c) => c.id !== cls.id) as c (c.id)}<option value={c.id} data-color={c.color} disabled={under.has(c.id)} title={under.has(c.id) ? `Already a subclass of ${cls.name}` : ''}>{c.name}</option>{/each}
        </Select>
      </label>
    {/if}
    {#if !placed}
      <label class="ov-row" title="What the class means for the inspected part. Evaluations read it; no part is routed by it.">
        <span>Inspection outcome</span>
        <Select {disabled} value={cls.acceptance ?? ''} onchange={(e) => change({ acceptance: e.currentTarget.value })} data-testid="class-acceptance">
          <option value="">Unspecified</option>
          {#each OUTCOMES as o (o.outcome)}<option value={o.outcome} title={o.about}>{o.name}</option>{/each}
        </Select>
      </label>
    {:else}
      <div class="ov-row items-start!">
        <span class="pt-1">Geometry</span>
        <div>
          <div class="flex flex-wrap gap-1" role="group" aria-label="Geometry">
            {#each forms as t (t.id)}
              {@const on = cls.types?.includes(t.id) ?? false}
              <button type="button" class="ov-chip" {disabled} aria-pressed={on} title={t.description} onclick={() => change({ types: on ? cls.types!.filter((i) => i !== t.id) : [...(cls.types ?? []), t.id] })} data-testid="class-type-{t.id}">{t.display_name}</button>
            {/each}
          </div>
          {#if !cls.types?.length}<p class="pt-1 text-muted-foreground">Any geometry is allowed. Select one or more to restrict it.</p>{/if}
        </div>
      </div>
    {/if}
  </section>

  {#if cls.role === 'object' || points.length > 0}
    <details class="ov-part" open={points.length > 0}>
      <summary class="flex items-center gap-2"><span class="font-semibold">Landmarks</span><span class="ml-auto truncate text-muted-foreground">{points.length > 0 ? points.map((p) => p.name).join(', ') : 'None'}</span></summary>
      <div class="flex flex-col gap-3 pt-3" data-testid="class-landmarks">
        <p class="text-muted-foreground">Named points set on every instance, for example the corners of a connector.</p>
        {#if points.length > 0}
          <ul class="flex flex-wrap gap-1.5">
            {#each points as p (p.id)}
              <li class="flex items-center rounded-md bg-field">
                <input class="ov-field w-28 bg-transparent!" {disabled} value={p.name} aria-label="Name of landmark {p.name}" onchange={(e) => draws({ points: points.map((o) => (o.id === p.id ? { ...o, name: e.currentTarget.value.trim() || o.name } : o)), edges })} />
                {#if !disabled}<button type="button" class="ov-quiet" aria-label="Delete landmark {p.name}" onclick={() => draws({ points: points.filter((o) => o.id !== p.id), edges: edges.filter((e) => !e.includes(p.id)) })}><X class="size-3" /></button>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if !disabled}
          <form
            class="flex gap-1.5"
            onsubmit={(e) => {
              e.preventDefault();
              if (!newLandmark) return;
              draws({ points: [...points, { id: landmarkId, name: landmark.trim() }], edges });
              landmark = '';
            }}
          >
            <input class="ov-field w-40" bind:value={landmark} placeholder="New landmark" aria-label="Name of the new landmark" data-testid="class-landmark-new" />
            <Button size="xs" variant="outline" type="submit" disabled={!newLandmark} data-testid="class-landmark-add"><Plus />Add landmark</Button>
          </form>
        {/if}
        {#if points.length > 1}
          <div class="flex flex-wrap items-center gap-1.5">
            <span class="text-muted-foreground">Connections</span>
            {#each edges as [a, b], i (`${a}-${b}`)}
              <span class="ov-chip" aria-pressed="true">{pointName(a)} – {pointName(b)}{#if !disabled}<button type="button" aria-label="Delete the connection {pointName(a)} to {pointName(b)}" onclick={() => draws({ points, edges: edges.filter((_, j) => j !== i) })}><X class="size-3" /></button>{/if}</span>
            {/each}
            {#if !disabled}
              <Select bind:value={from} aria-label="Connection from"><option value="">From…</option>{#each points as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</Select>
              <Select bind:value={to} aria-label="Connection to"><option value="">To…</option>{#each points as p (p.id)}<option value={p.id} disabled={p.id === from}>{p.name}</option>{/each}</Select>
              <Button
                size="xs"
                variant="outline"
                disabled={!joinable}
                onclick={() => {
                  draws({ points, edges: [...edges, [from, to]] });
                  [from, to] = ['', ''];
                }}>Connect</Button
              >
            {/if}
          </div>
        {/if}
      </div>
    </details>
  {/if}

  <details class="ov-part" open={extras !== ''}>
    <summary class="flex items-center gap-2"><span class="font-semibold">Additional data</span><span class="ml-auto truncate text-muted-foreground">{extras || 'None'}</span></summary>
    <div class="flex flex-col gap-3 pt-3">
      <label class="flex items-center gap-2.5"
        ><input type="checkbox" class="ov-toggle" {disabled} checked={cls.measurement ?? false} onchange={(e) => change({ measurement: e.currentTarget.checked })} data-testid="class-measurement" /><span
          >Ground truth measurement<span class="block text-muted-foreground">Annotations hold the true value of a dimension, to evaluate measurements against.</span></span
        ></label
      >
      {#if placed}
        <label class="flex items-center gap-2.5"
          ><input type="checkbox" class="ov-toggle" {disabled} checked={cls.text ?? false} onchange={(e) => change({ text: e.currentTarget.checked })} data-testid="class-text" /><span
            >Transcription<span class="block text-muted-foreground">Annotations hold the text that is read there.</span></span
          ></label
        >
      {/if}
      <div class="flex flex-col gap-1.5" data-testid="class-attributes">
        <span>Attributes<span class="block text-muted-foreground">Further properties of an annotation, for example severity or orientation.</span></span>
        <FieldList what="attribute" testid="attribute" {disabled} fields={cls.attributes ?? []} onchange={(attributes: MetadataField[]) => change({ attributes })} />
      </div>
    </div>
  </details>

  <details class="ov-part" open={rules(cls) !== ''}>
    <summary class="flex items-center gap-2"><span class="font-semibold">Validation rules</span><span class="ml-auto truncate text-muted-foreground" data-testid="class-rules-set">{rules(cls) || 'None'}</span></summary>
    <div class="flex flex-col gap-1 pt-3" data-testid="class-rules">
      <p class="pb-1 text-muted-foreground">The quality check reports samples that break a rule. It changes and rejects nothing.</p>
      {@render pair('Count per sample', 'minimum_count', 'maximum_count', true, '')}
      {#if placed}
        {@render pair('Area', 'minimum_area', 'maximum_area', false, 'px')}
        <div class="ov-row" title="Intersection over union of two annotations of this class">
          <span>Maximum overlap (IoU)</span>
          <span><NumberField class="w-28" {disabled} optional min={0} max={1} step={0.05} placeholder="No limit" value={cls.maximum_overlap ?? null} onchange={(n) => change({ maximum_overlap: n ?? undefined })} label="Maximum overlap" /></span>
        </div>
      {/if}
    </div>
  </details>

  <p class="ov-text text-[11px] text-muted-foreground">Identifier <code>{cls.id}</code>. Annotations and models refer to it; it does not change with the name.</p>
</div>
