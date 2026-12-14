<script lang="ts">
  // The classes annotations can have. A class keeps its identifier when it
  // is renamed; removing one that is used asks what becomes of its
  // annotations.
  import type { Acceptance } from '$lib/bindings/Acceptance';
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import type { ClassMigration } from '$lib/bindings/data/ClassMigration';
  import type { ClassRole } from '$lib/bindings/data/ClassRole';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import type { Skeleton } from '$lib/bindings/data/Skeleton';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { identifier } from './show';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const schema = $derived(data.overview!.header.schema);
  const ROLES: { role: ClassRole; text: string }[] = [
    { role: 'label', text: 'says what a whole sample is' },
    { role: 'object', text: 'a thing with a place' },
    { role: 'region', text: 'an area of pixels' },
    { role: 'ignore', text: 'an area evaluations leave out' },
    { role: 'background', text: 'what is nothing else' },
  ];
  const ACCEPTANCE: Acceptance[] = ['accept', 'reject', 'rework', 'review', 'undecided'];
  const LIMITS = [
    ['minimum_count', 'at least'],
    ['maximum_count', 'at most'],
    ['minimum_area', 'pixels from'],
    ['maximum_area', 'pixels to'],
    ['maximum_overlap', 'overlap to'],
  ] as const;
  const COLORS = ['#e69f00', '#56b4e9', '#009e73', '#f0e442', '#0072b2', '#d55e00', '#cc79a7'];
  // Forms with a drawing gesture, and what is painted.
  const drawable = $derived([...types.values()].filter((t) => t.creation || t.id === 'std.mask'));

  let name = $state('');
  let role = $state<ClassRole>('label');
  const cls = $derived(schema.classes.find((c) => c.id === data.classShown) ?? null);
  let moved = $state('');

  async function store(classes: ClassDefinition[], migrate: Record<string, ClassMigration> = {}, single = schema.single_label ?? false): Promise<boolean> {
    return (await data.edit({ edit: 'set_schema', schema: { ...schema, classes, single_label: single } as Loose<typeof schema>, migrate })) !== null;
  }
  async function add(): Promise<void> {
    const id = identifier(name);
    const made: ClassDefinition = { id, name: name.trim(), role, color: COLORS[schema.classes.length % COLORS.length]! };
    if (id && (await store([...schema.classes, made]))) {
      name = '';
      data.classShown = id;
    }
  }
  function change(part: Partial<Record<keyof ClassDefinition, unknown>>): void {
    const next = Object.fromEntries(Object.entries({ ...cls!, ...part }).filter(([, v]) => v !== undefined && v !== '')) as unknown as ClassDefinition;
    void store(schema.classes.map((c) => (c.id === next.id ? next : c)));
  }
  async function remove(): Promise<void> {
    const id = cls!.id;
    if (!moved && !(await data.app.backend.confirm(`Remove “${cls!.name}” and every annotation that has it? Versions keep them, and undo brings them back.`))) return;
    if (await store(schema.classes.filter((c) => c.id !== id), { [id]: moved ? { do: 'become', class: moved } : { do: 'delete' } })) data.classShown = null;
  }

  const numeric = (text: string) => (text.trim() === '' || !Number.isFinite(Number(text)) ? undefined : Number(text));
  const lines = (text: string) => text.split('\n').map((l) => l.trim()).filter(Boolean);
  /** One attribute per line: `severity: light | heavy`, or only a name for free text. */
  function attributes(text: string): MetadataField[] | undefined {
    const all = lines(text).map((line): MetadataField => {
      const [title = '', values] = line.split(':').map((p) => p.trim());
      const before = cls!.attributes?.find((a) => a.name === title) ?? { id: identifier(title), name: title, kind: 'text' as const };
      const allowed = values?.split('|').map((v) => v.trim()).filter(Boolean) ?? [];
      return allowed.length > 0 ? { ...before, kind: 'choice', allowed } : before;
    });
    return all.length > 0 ? all : undefined;
  }
  /** One landmark per line; `a - b` joins two of them. */
  function skeleton(text: string): Skeleton | undefined {
    const all = lines(text);
    const points = all.filter((l) => !l.includes(' - ')).map((l) => cls!.skeleton?.points.find((p) => p.name === l) ?? { id: identifier(l), name: l });
    const id = (n: string) => points.find((p) => p.name === n.trim())?.id;
    const edges = all.flatMap((l): [string, string][] => {
      const [a, b] = l.includes(' - ') ? l.split(' - ').map(id) : [];
      return a && b ? [[a, b]] : [];
    });
    return points.length > 0 ? { points, edges } : undefined;
  }
  const pointName = (id: string) => cls?.skeleton?.points.find((p) => p.id === id)?.name ?? id;
  const skeletonText = $derived([...(cls?.skeleton?.points ?? []).map((p) => p.name), ...(cls?.skeleton?.edges ?? []).map(([a, b]) => `${pointName(a)} - ${pointName(b)}`)].join('\n'));
  const attributeText = $derived((cls?.attributes ?? []).map((a) => (a.allowed ? `${a.name}: ${a.allowed.join(' | ')}` : a.name)).join('\n'));
</script>

<div class="flex flex-col gap-3" data-testid="setup-classes-view">
  <form
    class="flex flex-wrap items-center gap-2"
    onsubmit={(e) => {
      e.preventDefault();
      void add();
    }}
  >
    <input class="ov-select w-40" bind:value={name} placeholder="new class" aria-label="Name of the new class" disabled={!data.draft} data-testid="class-new" />
    <select class="ov-select" bind:value={role} aria-label="What it says" data-testid="class-role">
      {#each ROLES as r (r.role)}<option value={r.role}>{r.text}</option>{/each}
    </select>
    <Button size="xs" type="submit" disabled={!data.draft || identifier(name) === ''} data-testid="class-add">Add</Button>
    <label class="ml-auto flex items-center gap-1"><input type="checkbox" disabled={!data.draft} checked={schema.single_label ?? false} onchange={(e) => store(schema.classes, {}, e.currentTarget.checked)} />a sample has at most one label</label>
  </form>
  <div class="grid gap-4 md:grid-cols-[16rem_1fr]">
    <ul class="self-start border rounded-md">
      {#each schema.classes as c (c.id)}
        <li>
          <button class="flex w-full items-center gap-2 px-2 py-1 text-left hover:bg-accent {data.classShown === c.id ? 'bg-accent' : ''}" onclick={() => (data.classShown = c.id)} data-testid="class-row-{c.id}">
            <span class="size-2.5 rounded-full border" style:background={c.color ?? 'transparent'}></span>
            <span class="flex-1 truncate" class:line-through={c.retired}>{c.name}</span>
            <span class="text-muted-foreground">{c.role}</span>
          </button>
        </li>
      {:else}
        <li class="p-2 text-muted-foreground">No classes yet.</li>
      {/each}
    </ul>
    {#if cls}
      {@const id = cls.id}
      <div>
        <Button class="mb-2" size="xs" variant="outline" onclick={() => data.leadTo([{ is: 'annotations', filter: { class: id } }])} data-testid="class-samples">Show its samples</Button>
      {#key `${cls.id}/${data.overview!.revision}`}
        <fieldset class="flex max-w-xl flex-col gap-2" disabled={!data.draft} data-testid="class-form">
          <p class="font-mono text-muted-foreground">{cls.id}</p>
          <div class="flex items-center gap-2">
            <input class="ov-select flex-1" value={cls.name} onchange={(e) => change({ name: e.currentTarget.value.trim() || cls.name })} aria-label="Name" data-testid="class-name" />
            <input type="color" value={cls.color ?? '#888888'} onchange={(e) => change({ color: e.currentTarget.value })} aria-label="Colour" />
          </div>
          <textarea class="ov-select h-12" value={cls.description ?? ''} placeholder="When is it this class, and when not?" onchange={(e) => change({ description: e.currentTarget.value.trim() })} aria-label="Description"></textarea>
          <label class="flex items-center gap-2">
            <span class="w-32">Part of</span>
            <select class="ov-select" value={cls.parent ?? ''} onchange={(e) => change({ parent: e.currentTarget.value })}>
              <option value="">nothing</option>
              {#each schema.classes.filter((c) => c.id !== cls.id) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </select>
          </label>
          {#if cls.role === 'label'}
            <label class="flex items-center gap-2">
              <span class="w-32">What happens to it</span>
              <select class="ov-select" value={cls.acceptance ?? ''} onchange={(e) => change({ acceptance: e.currentTarget.value })} data-testid="class-acceptance">
                <option value="">not said</option>
                {#each ACCEPTANCE as a (a)}<option value={a}>{a}</option>{/each}
              </select>
            </label>
          {:else}
            <div class="flex items-start gap-2">
              <span class="w-32 shrink-0">Drawn as</span>
              <div class="flex flex-wrap gap-x-3">
                {#each drawable as t (t.id)}
                  <label class="flex items-center gap-1">
                    <input
                      type="checkbox"
                      checked={cls.types?.includes(t.id) ?? false}
                      onchange={(e) => change({ types: e.currentTarget.checked ? [...(cls.types ?? []), t.id] : (cls.types ?? []).filter((i) => i !== t.id) })}
                      data-testid="class-type-{t.id}"
                    />{t.display_name}
                  </label>
                {/each}
                {#if !cls.types?.length}<span class="text-muted-foreground">anything</span>{/if}
              </div>
            </div>
            <label class="flex items-start gap-2">
              <span class="w-32 shrink-0">Landmarks</span>
              <textarea class="ov-select h-16 flex-1" placeholder={'one name per line\nname - name joins two'} value={skeletonText} onchange={(e) => change({ skeleton: skeleton(e.currentTarget.value) })} data-testid="class-landmarks"></textarea>
            </label>
            <label class="flex items-center gap-1"><input type="checkbox" checked={cls.text ?? false} onchange={(e) => change({ text: e.currentTarget.checked })} data-testid="class-text" />carries a transcription</label>
          {/if}
          <label class="flex items-center gap-1"><input type="checkbox" checked={cls.measurement ?? false} onchange={(e) => change({ measurement: e.currentTarget.checked })} data-testid="class-measurement" />carries what a measurement should give</label>
          <label class="flex items-start gap-2">
            <span class="w-32 shrink-0">Attributes</span>
            <textarea class="ov-select h-16 flex-1" placeholder={'severity: light | heavy\nremark'} value={attributeText} onchange={(e) => change({ attributes: attributes(e.currentTarget.value) })} data-testid="class-attributes"></textarea>
          </label>
          <div class="flex flex-wrap gap-2">
            {#each LIMITS as [part, title] (part)}
              <label class="flex items-center gap-1">{title}<input class="ov-select w-16" value={cls[part] ?? ''} onchange={(e) => change({ [part]: numeric(e.currentTarget.value) })} /></label>
            {/each}
          </div>
          <label class="flex items-center gap-1"><input type="checkbox" checked={cls.retired ?? false} onchange={(e) => change({ retired: e.currentTarget.checked })} />no longer offered; what has it stays</label>
          <div class="flex items-center gap-2 border-t pt-2">
            Remove it; its annotations
            <select class="ov-select" bind:value={moved} aria-label="What becomes of its annotations">
              <option value="">are deleted</option>
              {#each schema.classes.filter((c) => c.id !== cls.id) as c (c.id)}<option value={c.id}>become {c.name}</option>{/each}
            </select>
            <Button size="xs" variant="destructive" onclick={remove} data-testid="class-remove">Remove</Button>
          </div>
        </fieldset>
      {/key}
      </div>
    {/if}
  </div>
</div>
