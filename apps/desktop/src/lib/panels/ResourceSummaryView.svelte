<script lang="ts">
  // A resource's summary as any format gives it: name, checksum, details
  // and tables (a model's inputs, outputs, labels and files). Nothing here
  // knows a format. What is too much for one look has a part of its own:
  // every table, and every detail that is an object (how a picture is
  // prepared, how an answer is read).
  import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
  import { words as wordsOf } from '$lib/data/show';

  let { summary, testid = 'resource-summary', heading = true }: { summary: ResourceSummary; testid?: string; /** The name and the checksum, where nothing above says them. */ heading?: boolean } = $props();

  const LONG = 120;
  type Line = { depth: number; name: string; value: string | null };

  function objectOf(text: string): Record<string, unknown> | null {
    if (!text.startsWith('{')) return null;
    try {
      const value: unknown = JSON.parse(text);
      return value !== null && typeof value === 'object' && !Array.isArray(value) && Object.keys(value).length > 0 ? (value as Record<string, unknown>) : null;
    } catch {
      return null;
    }
  }
  const plain = (v: unknown) => (Array.isArray(v) && v.every((x) => typeof x !== 'object') ? v.join(', ') : typeof v === 'object' && v !== null ? null : String(v));
  function lines(value: Record<string, unknown> | unknown[], depth = 0): Line[] {
    return Object.entries(value).flatMap(([name, v]) => {
      const said = plain(v);
      return said !== null ? [{ depth, name, value: said }] : [{ depth, name, value: null }, ...lines(v as Record<string, unknown>, depth + 1)];
    });
  }
  /** An object in one line: what it says directly. */
  const brief = (value: Record<string, unknown>) =>
    Object.entries(value)
      .flatMap(([k, v]) => (plain(v) === null ? [] : [`${wordsOf(k)} ${plain(v)}`]))
      .join(', ')
      .slice(0, LONG * 2) || 'see its own part';

  const details = $derived(Object.entries(summary.details).filter(([, value]) => value !== '').map(([key, value]) => ({ key, value, object: objectOf(value) })));
  const objects = $derived(details.filter((d) => d.object !== null));
  const tables = $derived(summary.tables ?? []);
  const parts = $derived([{ id: '', title: 'Overview', count: null as number | null }, ...objects.map((d) => ({ id: `detail ${d.key}`, title: wordsOf(d.key), count: null })), ...tables.map((t) => ({ id: `table ${t.title}`, title: t.title, count: t.total_rows }))]);
  let chosen = $state('');
  // Another resource may not have this part.
  const part = $derived(parts.some((p) => p.id === chosen) ? chosen : '');
  const several = $derived(parts.length > 1);
</script>

<div class="flex min-w-0 flex-col gap-2" data-testid={testid}>
  {#if heading}
    <div class="flex flex-wrap gap-x-3">
      {#if summary.name}<span class="font-semibold" data-testid="{testid}-name">{summary.name}</span>{/if}
      {#if summary.checksum}<span class="font-mono break-all text-muted-foreground select-text" title="Checksum of the content, verified when read" data-testid="{testid}-checksum">{summary.checksum}</span>{/if}
    </div>
  {/if}
  {#if several}
    <div class="ov-pick max-w-full self-start overflow-x-auto" role="tablist" aria-label="What it holds">
      {#each parts as p (p.id)}
        <button type="button" role="tab" aria-selected={part === p.id} onclick={() => (chosen = p.id)} data-testid="{testid}-part-{p.title}">{p.title}{#if p.count !== null}<span class="pl-1 font-normal text-muted-foreground">{p.count}</span>{/if}</button>
      {/each}
    </div>
  {/if}
  {#if details.length > 0}
    <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1" class:hidden={part !== ''}>
      {#each details as { key, value, object } (key)}
        <dt class="text-muted-foreground">{wordsOf(key)}</dt>
        <dd class="min-w-0 break-words select-text" data-testid="{testid}-detail-{key}">
          {#if object}{brief(object)}{:else if value.length > LONG}<details><summary>{value.slice(0, LONG)}…</summary><span class="font-mono">{value}</span></details>{:else}{value}{/if}
        </dd>
      {/each}
    </dl>
  {/if}
  {#each objects as { key, object } (key)}
    <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1" class:hidden={part !== `detail ${key}`} data-testid="{testid}-object-{key}">
      {#each lines(object!) as line, i (i)}
        <dt class={line.value === null ? 'col-span-2 pt-1 font-medium' : 'text-muted-foreground'} style:padding-left="{line.depth * 0.75}rem">{wordsOf(line.name)}</dt>
        {#if line.value !== null}<dd class="min-w-0 break-words select-text">{line.value}</dd>{/if}
      {/each}
    </dl>
  {/each}
  {#each tables as table (table.title)}
    <div class:hidden={several && part !== `table ${table.title}`} data-testid="{testid}-table-{table.title}">
      {#if table.total_rows > table.rows.length}<p class="pb-1 text-muted-foreground">The first {table.rows.length} of {table.total_rows}.</p>{/if}
      <div class="max-h-96 overflow-auto">
        <table class="border-collapse text-left select-text">
          <thead class="sticky top-0 bg-panel">
            <tr class="text-muted-foreground">
              {#each table.columns as column (column)}<th class="py-0.5 pr-5 font-normal">{column}</th>{/each}
            </tr>
          </thead>
          <tbody>
            {#each table.rows as row, i (i)}
              <tr class="border-t">
                {#each row as cell, j (j)}<td class="py-0.5 pr-5 align-top break-all">{cell}</td>{/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/each}
</div>
