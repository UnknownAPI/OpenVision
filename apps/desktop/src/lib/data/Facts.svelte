<script lang="ts">
  // A table of texts: what there is to say in rows and columns.
  let { title = '', columns, rows, testid = 'data-facts-table' }: { title?: string; columns: string[]; rows: (string | number)[][]; testid?: string } = $props();
</script>

<div class="overflow-x-auto">
  <table class="ov-text border-collapse text-left tabular-nums" data-testid={testid}>
    {#if title}<caption class="pb-1 text-left font-medium">{title}</caption>{/if}
    <thead>
      <tr>
        {#each columns as c, i (i)}<th class="border-b px-2 py-0.5 font-normal text-muted-foreground">{c}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as row, i (i)}
        <tr class="border-b last:border-b-0">
          {#each row as cell, j (j)}<td class="max-w-96 px-2 py-0.5 align-top">{cell}</td>{/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>
