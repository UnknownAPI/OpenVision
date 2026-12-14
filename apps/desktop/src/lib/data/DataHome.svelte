<script lang="ts">
  // No dataset is open: make one, open one, or one used before.
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data }: { data: DataModel } = $props();
  let name = $state('');
  let license = $state('');
</script>

<div class="min-h-0 flex-1 overflow-y-auto p-6">
  <div class="mx-auto grid max-w-3xl gap-6 md:grid-cols-2">
    <form
      class="flex flex-col gap-2 border p-4 rounded-lg"
      onsubmit={(e) => {
        e.preventDefault();
        void data.create(name.trim(), license.trim());
      }}
    >
      <h2 class="font-semibold">New dataset</h2>
      <label class="flex flex-col gap-0.5">Name <input class="ov-select" bind:value={name} data-testid="data-new-name" /></label>
      <label class="flex flex-col gap-0.5">Licence of the images <input class="ov-select" bind:value={license} placeholder="internal, CC BY 4.0, …" /></label>
      <Button class="self-start" size="xs" type="submit" disabled={name.trim() === ''} data-testid="data-create">Choose an empty folder…</Button>
    </form>
    <div class="flex flex-col gap-2 border p-4 rounded-lg">
      <h2 class="font-semibold">Open</h2>
      <Button class="self-start" variant="outline" size="xs" onclick={() => data.openDialog()} data-testid="data-open">Choose a folder…</Button>
      {#each data.found as d (d.path)}
        <button class="border px-2 py-1 text-left hover:bg-accent rounded-md" onclick={() => data.openAt(d.path)} data-testid="data-found">
          <span class="font-medium">{d.name}</span> <span class="text-muted-foreground">{d.path}</span>
        </button>
      {/each}
      {#if data.recent.length > 0}
        <h3 class="mt-2 text-muted-foreground">Used before</h3>
        {#each data.recent as path (path)}
          <button class="truncate text-left hover:underline" title={path} onclick={() => data.openAt(path)}>{fileName(path)} <span class="text-muted-foreground">{path}</span></button>
        {/each}
      {/if}
    </div>
  </div>
</div>
