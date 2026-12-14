<script lang="ts">
  // What the dataset is about and how it is divided, and how it gets in
  // and out: classes, metadata fields, partitions, files, versions.
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import SetupClasses from './SetupClasses.svelte';
  import SetupExport from './SetupExport.svelte';
  import SetupFields from './SetupFields.svelte';
  import SetupImport from './SetupImport.svelte';
  import SetupPartitions from './SetupPartitions.svelte';
  import SetupVersions from './SetupVersions.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const PARTS = [
    { id: 'import', title: 'Import' },
    { id: 'classes', title: 'Classes' },
    { id: 'fields', title: 'About and metadata' },
    { id: 'partitions', title: 'Partitions' },
    { id: 'versions', title: 'Versions' },
    { id: 'export', title: 'Export and training data' },
  ] as const;
  const part = $derived(data.setup);
</script>

<div class="flex h-full min-h-0" data-testid="data-setup">
  <nav class="ov-side w-48 gap-0.5 px-2" aria-label="Setup">
    {#each PARTS as p (p.id)}
      <button class="rounded-lg px-2.5 py-1.5 text-left {part === p.id ? 'bg-chosen font-medium' : 'hover:bg-accent'}" aria-current={part === p.id} onclick={() => (data.setup = p.id)} data-testid="setup-{p.id}"
        >{p.title}</button
      >
    {/each}
  </nav>
  <div class="min-w-0 flex-1 overflow-y-auto p-4">
    {#if part === 'import'}<SetupImport {data} />
    {:else if part === 'classes'}<SetupClasses {data} {types} />
    {:else if part === 'fields'}<SetupFields {data} />
    {:else if part === 'partitions'}<SetupPartitions {data} />
    {:else if part === 'versions'}<SetupVersions {data} />
    {:else}<SetupExport {data} />{/if}
  </div>
</div>
