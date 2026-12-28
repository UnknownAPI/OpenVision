<script lang="ts">
  // One part of one class: which class it is about stands above, so that every
  // part of it is about the same one until another is chosen.
  import Images from '@lucide/svelte/icons/images';
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import { Button } from '$lib/components/ui/button';
  import { Select } from '$lib/components/ui/select';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import ClassEditor, { type ClassPart } from './ClassEditor.svelte';
  import { deleteClass, storeClasses } from './classes';
  import DeleteClass from './DeleteClass.svelte';
  import { classOf } from './options';

  let { data, types, part }: { data: DataModel; types: TypeMap; part: ClassPart } = $props();
  const schema = $derived(data.overview!.header.schema);
  // Forms with a drawing gesture, and what is painted.
  const forms = $derived([...types.values()].filter((t) => t.creation || t.id === 'std.mask'));
  const cls = $derived(classOf(data));
  let deleting = $state.raw<ClassDefinition | null>(null);
  const usedBy = (id: string) => (data.used === null ? null : (data.used[id] ?? 0));

  async function remove(id: string, to: string | null): Promise<void> {
    deleting = null;
    if (to !== null && (await deleteClass(data, id, to))) data.classShown = null;
  }
</script>

{#if cls}
  {@const used = usedBy(cls.id)}
  <div class="mb-1 flex items-center gap-2">
    <Select class="w-52" value={cls.id} onchange={(e) => (data.classShown = e.currentTarget.value)} aria-label="Class" data-testid="class-chosen">
      {#each schema.classes as c (c.id)}<option value={c.id} data-color={c.color}>{c.name}</option>{/each}
    </Select>
    <Button size="xs" variant="ghost" title={used === 0 ? 'No annotation uses this class' : 'Show the samples with annotations of this class'} onclick={() => data.leadTo([{ is: 'annotations', filter: { class: cls.id } }])} data-testid="class-samples"><Images />{used === null ? 'Samples' : used === 1 ? '1 sample' : `${used} samples`}</Button>
  </div>
  {#key cls.id}
    <ClassEditor {part} {cls} classes={schema.classes} {forms} {used} disabled={!data.draft} onchange={(next) => storeClasses(data, schema.classes.map((c) => (c.id === next.id ? next : c)))} ondelete={() => (deleting = cls)} />
  {/key}
  {#if part === 'kind' && cls.role === 'label'}
    <div class="ov-row">
      <span>Classifications per sample</span>
      <div class="ov-pick w-fit" role="group" aria-label="Classifications per sample">
        <button disabled={!data.draft} aria-pressed={schema.single_label ?? false} title="Multiclass: one classification excludes the others" onclick={() => storeClasses(data, schema.classes, {}, true)} data-testid="class-single">At most one</button>
        <button disabled={!data.draft} aria-pressed={!schema.single_label} title="Multi-label: several classifications can apply" onclick={() => storeClasses(data, schema.classes, {}, false)} data-testid="class-several">Several</button>
      </div>
    </div>
  {/if}
{:else}
  <p class="text-muted-foreground">There is no class yet. Name one in the step above.</p>
{/if}
{#if deleting}<DeleteClass cls={deleting} classes={schema.classes} used={usedBy(deleting.id)} answer={(to) => remove(deleting!.id, to)} />{/if}
