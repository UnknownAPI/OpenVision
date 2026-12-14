<script lang="ts">
  // What a training says. It follows the last line until somebody scrolls
  // up to read; then it stays where it is read.
  import { tick, untrack } from 'svelte';

  let { lines }: { lines: string[] } = $props();
  let box = $state<HTMLElement>();
  let follows = $state(true);

  $effect(() => {
    void lines;
    if (untrack(() => follows)) void tick().then(() => box && (box.scrollTop = box.scrollHeight));
  });
</script>

<div class="relative">
  <pre
    bind:this={box}
    class="ov-text max-h-72 overflow-auto rounded-md bg-muted p-2 font-mono text-[11px] whitespace-pre-wrap select-text"
    onscroll={() => box && (follows = box.scrollHeight - box.scrollTop - box.clientHeight < 24)}>{lines.join('\n') || 'Nothing yet.'}</pre>
  {#if !follows}
    <button class="ov-float absolute right-3 bottom-3 px-2 py-1 hover:text-primary" onclick={() => box && (box.scrollTop = box.scrollHeight)}>To the last line</button>
  {/if}
</div>
