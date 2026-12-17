<script lang="ts">
  // A question that has to be answered before anything else is done: a sheet
  // in the middle. Escape and a click beside it are the answer that changes
  // nothing. The focus goes back to where it was.
  import { onMount, type Snippet } from 'svelte';

  let { label, testid, leave, children }: { label: string; testid: string; /** The answer that changes nothing. */ leave: () => void; children: Snippet } = $props();
  let box: HTMLElement;
  let layer: HTMLElement;
  const before = document.activeElement as HTMLElement | null;
  onMount(() => {
    // Over everything, also from inside a panel.
    layer.showPopover?.();
    box.focus();
    return () => before?.focus?.({ preventScroll: true });
  });
  function key(event: KeyboardEvent) {
    event.stopPropagation();
    if (event.key === 'Escape') leave();
    if (event.key !== 'Tab') return;
    const all = [...box.querySelectorAll<HTMLElement>('button, input, select, textarea')].filter((e) => !e.matches(':disabled'));
    const at = all.indexOf(document.activeElement as HTMLElement);
    event.preventDefault();
    all[(at + (event.shiftKey ? -1 : 1) + all.length) % all.length]?.focus();
  }
  // A button that is disabled while it works drops the focus to the page;
  // the question is still the only thing there is to answer.
  function lost(event: KeyboardEvent) {
    const at = document.activeElement;
    if (at && at !== document.body) return;
    if (event.key === 'Escape') {
      event.stopPropagation();
      leave();
    } else if (event.key === 'Tab') {
      // Back into the question, not to the window behind it.
      event.preventDefault();
      box.focus();
    }
  }
</script>

<svelte:window onkeydown={lost} />
<div popover="manual" class="layer" bind:this={layer}>
<div class="absolute inset-0" role="presentation" onpointerdown={leave}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="ov-float box" role="dialog" aria-modal="true" aria-label={label} tabindex="-1" bind:this={box} onkeydown={key} data-testid={testid}>
  {@render children()}
</div>
</div>

<style>
  .layer {
    position: fixed;
    z-index: 50;
    inset: 0;
    display: block;
    width: auto;
    height: auto;
    margin: 0;
    padding: 0;
    border: 0;
    background: oklch(0.15 0.01 255 / 0.28);
    color: var(--foreground);
    transition: opacity var(--motion-menu) var(--ease);
  }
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
    font-size: var(--text-xs);
    outline: none;
    translate: -50% -50%;
    transition: opacity var(--motion-menu) var(--ease);
  }
  /* In by a transition, so that Escape while it comes takes it away from where it is. */
  @starting-style {
    .layer,
    .box {
      opacity: 0;
    }
  }
</style>
