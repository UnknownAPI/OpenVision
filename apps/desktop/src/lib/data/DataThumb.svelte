<script lang="ts">
  import type { Row } from '$lib/bindings/data/Row';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, row }: { data: DataModel; row: Pick<Row, 'id' | 'name' | 'sha256'> } = $props();
  let url = $state<string | null>(null);
  $effect(() => {
    const [id, sha] = [row.id, row.sha256];
    url = data.knownThumbnail(id, sha);
    if (url !== null) return;
    let here = true;
    void data.thumbnail(id, sha, () => here).then((u) => {
      if (here) url = u;
    });
    return () => (here = false);
  });
</script>

<div class="flex size-full items-center justify-center overflow-hidden bg-neutral-900">
  <!-- A new element for a new picture: one that is used again shows the old one until the new is decoded. -->
  {#key url}{#if url}<img src={url} alt={row.name} class="max-h-full max-w-full object-contain" draggable="false" decoding="async" />{/if}{/key}
</div>
