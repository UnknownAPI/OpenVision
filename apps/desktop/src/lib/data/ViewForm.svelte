<script lang="ts">
  // The order and the groups samples are shown in, and views of them that
  // were saved with the dataset.
  import { Select } from '$lib/components/ui/select';
  import X from '@lucide/svelte/icons/x';
  import type { SavedView } from '$lib/bindings/data/SavedView';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { identifier } from './show';

  let { data, class: more = '' }: { data: DataModel; class?: string } = $props();
  const header = $derived(data.overview!.header);

  let viewName = $state('');
  async function save(): Promise<void> {
    const name = viewName.trim();
    const view: SavedView = { id: identifier(name), name, query: data.query, sort: data.sort, ...(data.groupBy ? { group_by: data.groupBy } : {}) };
    if (view.id && (await data.edit({ edit: 'save_view', view }))) viewName = '';
  }

  /** It keeps its identifier: what refers to it still finds it. */
  function rename(view: SavedView, field: HTMLInputElement): void {
    const name = field.value.trim();
    if (name === '') field.value = view.name;
    else if (name !== view.name) void data.edit({ edit: 'save_view', view: { ...view, name } as Loose<SavedView> });
  }

  const SORTS = ['id', 'name', 'added', 'partition', 'group', 'status', 'annotations', 'width', 'height', 'score'];
  const GROUPS = ['partition', 'class', 'status', 'group', 'tag', 'origin'];
</script>

<div class="flex w-60 flex-col gap-1.5 {more} [&_select]:w-full">
    <Select
      aria-label="Order"
      value={data.sort[0]?.by ?? ''}
      onchange={(e) => data.order(e.currentTarget.value ? [{ by: e.currentTarget.value, descending: data.sort[0]?.descending ?? false }] : [])}
      data-testid="data-sort"
    >
      <option value="">Import order</option>
      {#each SORTS as s (s)}<option value={s}>by {s}</option>{/each}
      {#each header.fields as f (f.id)}<option value="field:{f.id}">by {f.name}</option>{/each}
    </Select>
    {#if data.sort[0]}
      <label class="flex items-center gap-1.5">
        <input type="checkbox" checked={data.sort[0].descending ?? false} onchange={(e) => data.order([{ by: data.sort[0]!.by, descending: e.currentTarget.checked }])} />Descending
      </label>
    {/if}
    <Select aria-label="Group" value={data.groupBy ?? ''} onchange={(e) => data.group(e.currentTarget.value || null)} data-testid="data-group">
      <option value="">No grouping</option>
      {#each GROUPS as g (g)}<option value={g}>group by {g}</option>{/each}
      {#each header.fields as f (f.id)}<option value="field:{f.id}">group by {f.name}</option>{/each}
    </Select>
    <Select
      aria-label="Saved views"
      value=""
      onchange={(e) => {
        const view = header.views.find((v) => v.id === e.currentTarget.value);
        if (view) void data.applyView(view);
        e.currentTarget.value = '';
      }}
      data-testid="data-views"
    >
      <option value="">Saved views</option>
      {#each header.views as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
    </Select>
    {#if data.draft && header.views.length > 0}
      <details>
        <summary class="cursor-pointer text-2xs text-muted-foreground" data-testid="data-views-manage">Manage saved views</summary>
        {#each header.views as v (v.id)}
          <div class="mt-1 flex items-center gap-1">
            <input class="ov-field min-w-0 flex-1" value={v.name} aria-label="Name of view {v.name}" onchange={(e) => rename(v, e.currentTarget)} data-testid="data-view-rename-{v.id}" />
            <button class="rounded-md p-1 text-muted-foreground hover:bg-accent hover:text-foreground" title="Delete this view; samples are not affected" aria-label="Remove the view {v.name}" onclick={() => data.edit({ edit: 'remove_view', view: v.id })} data-testid="data-view-remove-{v.id}"><X class="size-3" /></button>
          </div>
        {/each}
      </details>
    {/if}
      <div class="flex gap-1">
    {#if data.draft && (data.asked.length > 0 || data.sort.length > 0 || data.groupBy)}
      <input class="ov-field min-w-0 flex-1" bind:value={viewName} placeholder="save as…" aria-label="View name" data-testid="data-view-name" />
      <Button variant="ghost" size="xs" disabled={viewName.trim() === ''} onclick={save} data-testid="data-view-save">Save</Button>
    {/if}
      </div>
    </div>
