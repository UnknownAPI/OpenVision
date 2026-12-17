<script lang="ts">
  // The group an input or output stands in: one there is, none, or a new one.
  import { Select } from '$lib/components/ui/select';
  import type { Arranging } from './Arranged.svelte';

  let { id, arranging }: { id: string; arranging: Arranging } = $props();
  let creating = $state(false);
  const now = $derived(arranging.of(id));
  function created(text: string) {
    creating = false;
    if (text.trim()) void arranging.into(id, text);
  }
</script>

<div class="ov-row">
  <span>Group</span>
  {#if creating}
    <!-- svelte-ignore a11y_autofocus -->
    <input class="ov-field min-w-0" autofocus placeholder="Name, e.g. Limits" aria-label="New group for {id}" onblur={(event) => created(event.currentTarget.value)} onkeydown={(event) => {
      if (event.key === 'Enter') event.currentTarget.blur();
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      creating = false;
    }} />
  {:else}
    <Select class="w-full" aria-label="Group of {id}" value={now} onchange={(event) => {
      const to = event.currentTarget.value;
      if (to === '\n') {
        event.currentTarget.value = now;
        creating = true;
      } else void arranging.into(id, to);
    }}>
      <option value="">None</option>
      {#each arranging.titles as title (title)}<option value={title}>{title}</option>{/each}
      <option value={'\n'}>New group…</option>
    </Select>
  {/if}
</div>
