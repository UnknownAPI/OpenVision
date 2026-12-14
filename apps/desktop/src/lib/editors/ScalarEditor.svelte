<script lang="ts">
  // Edits a number or a text. What is typed is applied with Enter or when the
  // field is left, and only if it parses for the port's type.
  //
  // A number can also be pulled, by the grip at its left, and stepped with the
  // arrow keys; Shift goes ten times as far, Alt a tenth. However long the hand
  // pulls, it is one change when it lets go; Escape brings the number back.
  // Meanwhile `onlive` is told the value, so that what depends on it can be
  // seen; null means that nothing became of it.
  import { untrack } from 'svelte';
  import type { Literal } from '$lib/bindings/Literal';
  import type { NumberRange } from '$lib/bindings/NumberRange';
  import type { Type } from '$lib/bindings/Type';
  import type { TypeMap } from '$lib/types';
  import { Input } from '$lib/components/ui/input';
  import { parseLiteral } from '$lib/format';
  import { factor, limit, settle, stepOf } from './scrub';

  let {
    value,
    type,
    onchange,
    onlive,
    disabled = false,
    placeholder = '',
    label = undefined,
    range = null,
  }: {
    value: Literal | null;
    type: Type;
    types?: TypeMap;
    onchange: (value: Literal) => void;
    /** The value while it changes: pulled or stepped (`hand`), or typed. */
    onlive?: (value: Literal | null, by: 'hand' | 'typed') => void;
    disabled?: boolean;
    placeholder?: string;
    label?: string;
    /** The values a number may take; others are refused here (and by the backend). */
    range?: NumberRange | null;
  } = $props();

  /** Presses of an arrow become one change when they rest this long. */
  const REST = 350;

  const numeric = $derived(type === 'core.int' || type === 'core.float');
  const whole = $derived(type === 'core.int');
  const rangeText = $derived(range === null ? undefined : describeRange(range));

  function describeRange(r: NumberRange): string {
    if (r.min !== null && r.max !== null) return `between ${r.min} and ${r.max}`;
    if (r.min !== null) return `at least ${r.min}`;
    if (r.max !== null) return `at most ${r.max}`;
    return 'any number';
  }

  function inRange(n: number): boolean {
    return range === null || ((range.min === null || n >= range.min) && (range.max === null || n <= range.max));
  }

  let draft = $state('');
  let invalid = $state(false);
  /** What the document has, while something else is shown. */
  let begun: { value: Literal | null } | null = null;
  let pulled = $state.raw<{ x: number; raw: number; step: number } | null>(null);
  let input = $state<HTMLInputElement | null>(null);
  let resting: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    const now = value;
    untrack(() => {
      // What is being typed stays as it is typed.
      if (begun !== null && now !== null && parseLiteral(draft, type) === now) return;
      draft = now === null ? '' : String(now);
      invalid = false;
    });
  });

  function parsed(): Literal | undefined {
    const read = parseLiteral(draft, type);
    return read === undefined || (typeof read === 'number' && !inRange(read)) ? undefined : read;
  }

  function live(next: Literal, by: 'hand' | 'typed') {
    begun ??= { value };
    onlive?.(next, by);
  }

  function commit() {
    if (resting !== null) clearTimeout(resting);
    resting = null;
    const stored = begun === null ? value : begun.value;
    if (draft === '' && stored === null) return back();
    const read = parsed();
    if (read === undefined) {
      invalid = true;
      if (begun !== null) onlive?.(null, 'typed');
      begun = null;
      return;
    }
    invalid = false;
    const held = begun !== null;
    begun = null;
    if (read !== stored) onchange(read);
    else if (held) onlive?.(null, 'typed');
  }

  /** As it was before. */
  function back() {
    if (resting !== null) clearTimeout(resting);
    resting = null;
    pulled = null;
    const stored = begun === null ? value : begun.value;
    if (begun !== null) onlive?.(null, 'typed');
    begun = null;
    draft = stored === null ? '' : String(stored);
    invalid = false;
  }

  const current = () => {
    const read = parsed();
    return typeof read === 'number' ? read : limit(0, range);
  };

  function show(next: number) {
    draft = String(next);
    invalid = false;
    live(next, 'hand');
  }

  function take(event: PointerEvent) {
    if (disabled || event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    if (resting !== null) commit();
    const now = current();
    pulled = { x: event.clientX, raw: now, step: stepOf(now, whole, range) };
  }

  function pull(event: PointerEvent) {
    if (pulled === null || event.clientX === pulled.x) return;
    const step = pulled.step * factor(event);
    pulled = { ...pulled, x: event.clientX, raw: limit(pulled.raw + (event.clientX - pulled.x) * step, range) };
    const next = settle(pulled.raw, step, whole, range);
    if (String(next) !== draft) show(next);
  }

  function let_go() {
    if (pulled === null) return;
    pulled = null;
    if (begun !== null) commit();
    // Pressed and not pulled: meant for the field.
    else input?.focus();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Enter') (event.currentTarget as HTMLInputElement).blur();
    else if (event.key === 'Escape' && (begun !== null || draft !== (value === null ? '' : String(value)))) {
      event.preventDefault();
      event.stopPropagation();
      back();
    } else if (numeric && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      const now = current();
      // The step of where it began: ten presses up and ten down are nothing.
      const from = typeof begun?.value === 'number' ? begun.value : now;
      const step = Math.max(whole ? 1 : 0, stepOf(from, whole, range) * factor(event));
      show(settle(now + (event.key === 'ArrowUp' ? step : -step), step, whole, range));
      if (resting !== null) clearTimeout(resting);
      resting = setTimeout(commit, REST);
    }
  }
</script>

<svelte:window onkeydowncapture={(event) => { if (pulled !== null && event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); back(); } }} />

<div class="number" class:numeric class:pulled={pulled !== null}>
  {#if numeric}
    <span
      class="grip"
      class:off={disabled}
      aria-hidden="true"
      title="Pull to change it. Shift: ten times as far. Alt: a tenth. Escape brings it back. In the field, the arrow keys do the same."
      data-testid="scrub"
      onpointerdown={take}
      onpointermove={pull}
      onpointerup={let_go}
      onpointercancel={back}
    ></span>
  {/if}
  <Input
    class="h-6 font-mono text-xs {numeric ? 'pr-1.5 pl-5' : 'px-1.5'}"
    bind:ref={input}
    bind:value={draft}
    oninput={() => {
      const read = parsed();
      if (numeric && read !== undefined) live(read, 'typed');
    }}
    onblur={commit}
    onkeydown={keydown}
    inputmode={whole ? 'numeric' : numeric ? 'decimal' : undefined}
    aria-invalid={invalid}
    title={rangeText === undefined ? undefined : `A number ${rangeText}`}
    data-range={rangeText}
    spellcheck={false}
    aria-label={label}
    {disabled}
    {placeholder}
  />
  {#if invalid}<p class="text-[11px] text-destructive" role="alert" data-testid="scalar-problem">{numeric ? `Needs ${whole ? 'a whole number' : 'a number'}${rangeText && rangeText !== 'any number' ? ` ${rangeText}` : ''}. Nothing was changed.` : 'Cannot be read. Nothing was changed.'}</p>{/if}
</div>

<style>
  .number {
    position: relative;
  }
  .grip {
    position: absolute;
    z-index: 1;
    top: 0;
    left: 0;
    width: 1.25rem;
    height: 1.5rem;
    cursor: ew-resize;
    touch-action: none;
  }
  .grip.off {
    pointer-events: none;
  }
  .grip::before {
    content: '';
    position: absolute;
    top: 0.5rem;
    left: 0.4rem;
    width: 0.3rem;
    height: 0.5rem;
    border-inline: 1px solid var(--muted-foreground);
    opacity: 0.45;
  }
  .number:hover .grip::before,
  .pulled .grip::before {
    border-color: var(--primary);
    opacity: 1;
  }
</style>
