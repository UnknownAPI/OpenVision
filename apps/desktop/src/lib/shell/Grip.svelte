<script lang="ts">
  // Between two sheets: a place to take hold of, wider than the gap that is
  // seen. The size follows the hand in the event that moved it; nothing eases.
  let {
    label,
    axis,
    value,
    min,
    max,
    usual,
    direction = 1,
    place,
    onchange,
  }: {
    label: string;
    /** `x`: it is moved left and right. */
    axis: 'x' | 'y';
    value: number;
    min: number;
    max: number;
    usual: number;
    /** -1 when the size grows as the hand goes left or up. */
    direction?: 1 | -1;
    place: string;
    onchange: (size: number) => void;
  } = $props();

  let held = $state(false);
  let from = 0;
  let was = 0;
  const bounded = (size: number) => Math.min(Math.max(size, min), Math.max(min, max));
  const at = (event: PointerEvent) => (axis === 'x' ? event.clientX : event.clientY);

  function down(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    const grip = event.currentTarget as HTMLElement;
    grip.focus({ preventScroll: true });
    grip.setPointerCapture(event.pointerId);
    held = true;
    from = at(event);
    was = value;
  }
  function move(event: PointerEvent) {
    if (held) onchange(bounded(was + (at(event) - from) * direction));
  }
  function key(event: KeyboardEvent) {
    const step = event.shiftKey ? 64 : 16;
    const [less, more] = axis === 'x' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
    if (event.key === 'Escape' && held) {
      held = false;
      onchange(was);
    } else if (event.key === less) onchange(bounded(value - step * direction));
    else if (event.key === more) onchange(bounded(value + step * direction));
    else if (event.key === 'Home') onchange(min);
    else if (event.key === 'End') onchange(bounded(max));
    else if (event.key === 'Enter') onchange(bounded(usual));
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<!-- A separator that can be moved is a control (ARIA: "focusable separator"). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="grip"
  class:held
  data-axis={axis}
  data-testid="grip"
  style={place}
  role="separator"
  tabindex="0"
  title="Pull to change the size; double-click for the usual one"
  aria-label={label}
  aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
  aria-valuenow={Math.round(value)}
  aria-valuemin={Math.round(min)}
  aria-valuemax={Math.round(Math.max(min, max))}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={() => (held = false)}
  onpointercancel={() => (held = false)}
  onlostpointercapture={() => (held = false)}
  ondblclick={() => onchange(bounded(usual))}
  onkeydown={key}
></div>

<style>
  /* The gap is 10 pixels; the hand has 16. */
  .grip {
    position: absolute;
    z-index: 11;
    touch-action: none;
    outline: none;
  }
  .grip[data-axis='x'] {
    width: 16px;
    margin-left: -3px;
    cursor: col-resize;
  }
  .grip[data-axis='y'] {
    height: 16px;
    margin-top: -3px;
    cursor: row-resize;
  }
  .grip::after {
    content: '';
    position: absolute;
    left: 50%;
    top: 50%;
    width: 4px;
    height: 36px;
    translate: -50% -50%;
    border-radius: 2px;
    background: var(--muted-foreground);
    opacity: 0;
    transition: opacity var(--motion-press) var(--ease), background var(--motion-press) var(--ease);
  }
  .grip[data-axis='y']::after {
    width: 36px;
    height: 4px;
  }
  .grip:hover::after {
    opacity: 0.55;
  }
  .grip.held::after,
  .grip:focus-visible::after {
    opacity: 1;
    background: var(--primary);
  }
</style>
