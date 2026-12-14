<script lang="ts">
  // A question that has to be answered before anything else is done: a sheet
  // in the middle. Escape and a click beside it are the answer that changes
  // nothing. The focus goes back to where it was.
  import { onMount, type Snippet } from 'svelte';

  let { label, testid, leave, children }: { label: string; testid: string; /** The answer that changes nothing. */ leave: () => void; children: Snippet } = $props();
  let box: HTMLElement;
  const before = document.activeElement as HTMLElement | null;
  onMount(() => {
    box.focus();
    return () => before?.focus?.({ preventScroll: true });
  });
  function key(event: KeyboardEvent) {
    event.stopPropagation();
    if (event.key === 'Escape') leave();
    if (event.key !== 'Tab') return;
    const all = [...box.querySelectorAll('button')];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    event.preventDefault();
    all[(at + (event.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
  }
</script>

<div class="fixed inset-0 z-50" role="presentation" onpointerdown={leave}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="ov-float box" role="dialog" aria-modal="true" aria-label={label} tabindex="-1" bind:this={box} onkeydown={key} data-testid={testid}>
  {@render children()}
</div>

<style>
  .box {
    position: fixed;
    z-index: 51;
    top: 50%;
    left: 50%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(400px, calc(100vw - 32px));
    padding: 14px;
    font-size: 12px;
    outline: none;
    translate: -50% -50%;
    animation: in var(--motion-menu) var(--ease);
  }
  @keyframes in {
    from {
      opacity: 0;
    }
  }
</style>
