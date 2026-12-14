<script lang="ts">
  // The classes of the annotation schema: the list of them, and the one that is
  // looked at. A class keeps its identifier when it is renamed; deleting one
  // that is used asks what becomes of its annotations.
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import { untrack } from 'svelte';
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import type { ClassMigration } from '$lib/bindings/data/ClassMigration';
  import type { ClassRole } from '$lib/bindings/data/ClassRole';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { PALETTE } from '$lib/components/ui/color';
  import { Select } from '$lib/components/ui/select';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import ClassEditor from './ClassEditor.svelte';
  import { roleName, ROLES } from './classes';
  import DeleteClass from './DeleteClass.svelte';
  import Empty from './Empty.svelte';
  import { identifier } from './show';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const schema = $derived(data.overview!.header.schema);
  // Forms with a drawing gesture, and what is painted.
  const forms = $derived([...types.values()].filter((t) => t.creation || t.id === 'std.mask'));
  /** From this many on there is a field to find one. */
  const MANY = 8;

  let name = $state('');
  let role = $state<ClassRole>('label');
  let wanted = $state('');
  let deleting = $state.raw<ClassDefinition | null>(null);
  const cls = $derived(schema.classes.find((c) => c.id === data.classShown) ?? null);
  const shown = $derived(schema.classes.filter((c) => `${c.name} ${c.id} ${roleName(c.role)}`.toLowerCase().includes(wanted.trim().toLowerCase())));
  const taken = $derived(schema.classes.some((c) => c.id === identifier(name)));

  /** How many samples have each class, for what is looked at now. */
  let used = $state.raw<Record<string, number> | null>(null);
  const looked = $derived(`${data.overview?.revision}/${data.version}`);
  $effect(() => {
    const at = looked;
    void untrack(() => data.classUse()).then((counts) => {
      if (at === looked) used = counts;
    });
  });
  const usedBy = (id: string) => (used === null ? null : (used[id] ?? 0));

  async function store(classes: ClassDefinition[], migrate: Record<string, ClassMigration> = {}, single = schema.single_label ?? false): Promise<boolean> {
    return (await data.edit({ edit: 'set_schema', schema: { ...schema, classes, single_label: single } as Loose<typeof schema>, migrate })) !== null;
  }
  async function add(): Promise<void> {
    const id = identifier(name);
    const free = PALETTE.find((p) => !schema.classes.some((c) => c.color === p.color)) ?? PALETTE[schema.classes.length % PALETTE.length]!;
    if (id && !taken && (await store([...schema.classes, { id, name: name.trim(), role, color: free.color }]))) {
      name = '';
      data.classShown = id;
    }
  }
  async function remove(id: string, to: string | null): Promise<void> {
    deleting = null;
    if (to === null) return;
    // Those below it lose their parent, nothing else.
    const rest = schema.classes.filter((c) => c.id !== id).map((c) => {
      const { parent, ...others } = c;
      return parent === id ? others : c;
    });
    if (await store(rest, { [id]: to ? { do: 'become', class: to } : { do: 'delete' } })) data.classShown = null;
  }
</script>

<div class="grid items-start gap-5 md:grid-cols-[17rem_minmax(0,1fr)]" data-testid="setup-classes-view">
  <div class="flex min-w-0 flex-col gap-2">
    {#if data.draft}
      <form
        class="flex flex-col gap-1.5"
        onsubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        <input class="ov-field" bind:value={name} placeholder="New class" aria-label="Name of the new class" aria-invalid={taken} title={taken ? `A class with the identifier ${identifier(name)} exists` : undefined} data-testid="class-new" />
        <div class="flex gap-1.5">
          <Select class="min-w-0 flex-1" bind:value={role} aria-label="Annotation type of the new class" data-testid="class-role">
            {#each ROLES as r (r.role)}<option value={r.role} title={r.about}>{r.name}</option>{/each}
          </Select>
          <Button size="xs" class="h-6.5" type="submit" disabled={identifier(name) === '' || taken} data-testid="class-add"><Plus />Add class</Button>
        </div>
      </form>
    {/if}
    {#if schema.classes.length >= MANY}
      <label class="relative"><Search class="pointer-events-none absolute top-1.5 left-2 size-3.5 text-muted-foreground" /><input class="ov-field w-full pl-7!" bind:value={wanted} placeholder="Find a class" aria-label="Find a class" spellcheck="false" /></label>
    {/if}
    {#if schema.classes.length > 0}
      <ul class="flex flex-col gap-px">
        {#each shown as c (c.id)}
          {@const count = usedBy(c.id)}
          <li>
            <button class="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left {data.classShown === c.id ? 'bg-chosen' : 'hover:bg-accent'}" aria-current={data.classShown === c.id} onclick={() => (data.classShown = c.id)} data-testid="class-row-{c.id}">
              <span class="size-3 shrink-0 rounded-sm" style:background={c.color ?? 'var(--muted)'}></span>
              <span class="min-w-0 flex-1"><span class="block truncate" class:text-muted-foreground={c.retired}>{c.name}</span><small class="block truncate text-[11px] text-muted-foreground">{roleName(c.role)}{c.retired ? ' · Deprecated' : ''}</small></span>
              {#if count}<span class="text-[11px] text-muted-foreground tabular-nums" title="{count} samples">{count}</span>{/if}
            </button>
          </li>
        {:else}<li class="px-2 py-1 text-muted-foreground">No class matches “{wanted}”.</li>{/each}
      </ul>
      {#if schema.classes.some((c) => c.role === 'label')}
        <div class="flex flex-col gap-1 border-t pt-2">
          <span class="text-muted-foreground">Classifications per sample</span>
          <div class="ov-pick" role="group" aria-label="Classifications per sample">
            <button class="flex-1" disabled={!data.draft} aria-pressed={schema.single_label ?? false} title="Multiclass: one classification excludes the others" onclick={() => store(schema.classes, {}, true)} data-testid="class-single">At most one</button>
            <button class="flex-1" disabled={!data.draft} aria-pressed={!schema.single_label} title="Multi-label: several classifications can apply" onclick={() => store(schema.classes, {}, false)} data-testid="class-several">Several</button>
          </div>
        </div>
      {/if}
    {/if}
  </div>
  {#if cls}
    {#key cls.id}
      <ClassEditor
        {cls}
        classes={schema.classes}
        {forms}
        used={usedBy(cls.id)}
        disabled={!data.draft}
        onchange={(next) => store(schema.classes.map((c) => (c.id === next.id ? next : c)))}
        onshow={() => data.leadTo([{ is: 'annotations', filter: { class: cls.id } }])}
        ondelete={() => (deleting = cls)}
      />
    {/key}
  {:else if schema.classes.length > 0}
    <p class="p-2 text-muted-foreground">Select a class to edit it.</p>
  {:else}
    <Empty title="No classes yet">A class is what an annotation states: that a part is good or defective, or where an object or a defect is. Add one to start annotating.</Empty>
  {/if}
</div>
{#if deleting}<DeleteClass cls={deleting} classes={schema.classes} used={usedBy(deleting.id)} answer={(to) => remove(deleting!.id, to)} />{/if}
