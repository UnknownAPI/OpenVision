<script lang="ts">
  // A resource's summary as any format gives it: name, checksum, details
  // and tables (a model's inputs, outputs, labels and files). Nothing here
  // knows a format.
  import type { ResourceSummary } from '$lib/bindings/ResourceSummary';

  let { summary, testid = 'resource-summary' }: { summary: ResourceSummary; testid?: string } = $props();
  /** Long details (a schema as JSON) are folded. */
  const LONG = 120;
  const details = $derived(Object.entries(summary.details));
</script>

<div class="flex flex-col gap-2" data-testid={testid}>
  <div class="flex flex-wrap gap-x-3">
    {#if summary.name}<span class="font-semibold" data-testid="{testid}-name">{summary.name}</span>{/if}
    {#if summary.checksum}<span class="font-mono break-all text-muted-foreground" title="Checksum of the content, verified when read" data-testid="{testid}-checksum">{summary.checksum}</span>{/if}
  </div>
  {#if details.length > 0}
    <table class="w-full border-collapse">
      <tbody>
        {#each details as [key, value] (key)}
          <tr class="border-b align-top">
            <td class="pr-2 whitespace-nowrap text-muted-foreground">{key}</td>
            <td class="break-all" data-testid="{testid}-detail-{key}">
              {#if value.length > LONG}
                <details><summary>{value.slice(0, LONG)}…</summary><span class="font-mono">{value}</span></details>
              {:else}{value}{/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  {#each summary.tables ?? [] as table (table.title)}
    <div data-testid="{testid}-table-{table.title}">
      <div class="font-semibold">
        {table.title}
        <span class="font-normal text-muted-foreground">
          ({table.total_rows}{#if table.total_rows > table.rows.length}, first {table.rows.length} shown{/if})
        </span>
      </div>
      <div class="max-h-48 overflow-auto">
        <table class="w-full border-collapse">
          <thead>
            <tr class="border-b text-left text-muted-foreground">
              {#each table.columns as column (column)}<th class="pr-2 font-normal">{column}</th>{/each}
            </tr>
          </thead>
          <tbody>
            {#each table.rows as row, i (i)}
              <tr class="border-b">
                {#each row as cell, j (j)}<td class="pr-2 break-all">{cell}</td>{/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/each}
</div>
