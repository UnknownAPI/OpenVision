<script lang="ts" generics="T extends number | null">
  // A number of the window: typed, stepped with the arrow keys, or pulled by
  // the grip at its left (Shift ten times as far, Alt a tenth). What is typed
  // is never rounded or moved into the limits: it is refused, with the reason,
  // and what held before holds. `value` follows while it is a number that may
  // be; `onchange` is told once, when a person is done.
  // For a value of a workflow there is `editors/ScalarEditor`, which knows its type.
  import { untrack } from 'svelte';
  import { factor, limit, settle, stepOf } from '$lib/editors/scrub';

  let {
    value = $bindable(),
    min = null,
    max = null,
    step = null,
    whole = false,
    optional = false,
    unit = '',
    digits = null,
    onchange,
    onlive,
    disabled = false,
    placeholder = '',
    label,
    title,
    testid,
    class: more = 'w-20',
  }: {
    value?: T;
    min?: number | null;
    max?: number | null;
    /** One press of an arrow; otherwise the number says how fine it is. */
    step?: number | null;
    whole?: boolean;
    /** It may be empty. */
    optional?: boolean;
    unit?: string;
    /** Shown with so many places until a person goes into the field: then it is said exactly. */
    digits?: number | null;
    onchange?: (value: T) => void;
    /** While it changes. */
    onlive?: (value: T) => void;
    disabled?: boolean;
    placeholder?: string;
    label?: string;
    title?: string;
    testid?: string;
    class?: string;
  } = $props();

  const REST = 350;
  const range = $derived({ min, max });
  let inside = false;
  const text = (n: number | null | undefined) => (n === null || n === undefined || Number.isNaN(n) ? '' : digits === null || inside ? String(n) : String(Number(n.toFixed(digits))));
  let draft = $state(untrack(() => text(value)));
  let invalid = $state(false);
  /** What held before a person began. */
  let before: { value: number | null } | null = null;
  let pulled: { x: number; raw: number; step: number } | null = $state.raw(null);
  let resting: ReturnType<typeof setTimeout> | undefined;
  let input = $state<HTMLInputElement>();

  $effect(() => {
    const now = value;
    untrack(() => {
      if (before !== null && read() === (now ?? null)) return;
      draft = text(now);
      invalid = false;
    });
  });

  /** The number it says; `undefined`: none that may be. */
  function read(): number | null | undefined {
    const said = draft.trim().replace(',', '.');
    if (said === '') return optional ? null : undefined;
    const n = Number(said);
    if (!Number.isFinite(n) || (whole && !Number.isInteger(n)) || (min !== null && n < min) || (max !== null && n > max)) return undefined;
    return n;
  }
  function live(next: number | null): void {
    before ??= { value: value ?? null };
    value = next as T;
    onlive?.(next as T);
  }
  function typed(): void {
    const now = read();
    invalid = now === undefined;
    if (now !== undefined) live(now);
  }
  function commit(): void {
    clearTimeout(resting);
    if (invalid) return back();
    const from = before;
    before = null;
    if (from && from.value !== (value ?? null)) onchange?.(value as T);
  }
  function back(): void {
    clearTimeout(resting);
    pulled = null;
    invalid = false;
    if (before) {
      value = before.value as T;
      onlive?.(before.value as T);
    }
    before = null;
    draft = text(value);
  }
  const current = (): number => (before === null ? value : read()) ?? value ?? limit(0, range);
  function show(next: number): void {
    draft = String(next);
    invalid = false;
    live(next);
  }
  const fine = (from: number) => step ?? stepOf(from, whole, range);

  function take(event: PointerEvent): void {
    if (disabled || event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    commit();
    const now = current();
    pulled = { x: event.clientX, raw: now, step: fine(now) };
  }
  function pull(event: PointerEvent): void {
    if (pulled === null || event.clientX === pulled.x) return;
    const by = pulled.step * factor(event);
    // With a step of its own a pixel is a fraction of it: three pixels, one step.
    const raw = limit(pulled.raw + ((event.clientX - pulled.x) * by) / (step === null ? 1 : 3), range);
    pulled = { ...pulled, x: event.clientX, raw };
    const next = settle(step === null ? raw : Math.round(raw / by) * by, by, whole, range);
    if (String(next) !== draft) show(next);
  }
  function release(): void {
    if (pulled === null) return;
    pulled = null;
    if (before !== null) commit();
    else input?.focus();
  }
  function key(event: KeyboardEvent): void {
    if (event.key === 'Enter') commit();
    else if (event.key === 'Escape' && (before !== null || invalid)) {
      event.preventDefault();
      event.stopPropagation();
      back();
    } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      const now = current();
      const by = Math.max(whole ? 1 : 0, fine(before?.value ?? now) * factor(event));
      show(settle(now + (event.key === 'ArrowUp' ? by : -by), by, whole, range));
      clearTimeout(resting);
      resting = setTimeout(commit, REST);
    }
  }
  const limits = $derived(min !== null && max !== null ? `${min} to ${max}` : min !== null ? `at least ${min}` : max !== null ? `at most ${max}` : '');
  const about = $derived([title, invalid ? `Needs ${whole ? 'a whole number' : 'a number'}${limits ? `, ${limits}` : ''}` : limits].filter(Boolean).join('. '));
</script>

<svelte:window onkeydowncapture={(event) => { if (pulled !== null && event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); back(); } }} />

<span class="ov-number {more}" data-pulled={pulled !== null || undefined}>
  <span class="grip" class:off={disabled} aria-hidden="true" onpointerdown={take} onpointermove={pull} onpointerup={release} onpointercancel={back}></span>
  <input
    bind:this={input}
    bind:value={draft}
    class="ov-field"
    type="text"
    inputmode={whole ? 'numeric' : 'decimal'}
    role="spinbutton"
    aria-valuenow={value ?? undefined}
    aria-valuemin={min ?? undefined}
    aria-valuemax={max ?? undefined}
    aria-invalid={invalid}
    aria-label={label}
    title={about || undefined}
    {disabled}
    {placeholder}
    spellcheck="false"
    autocomplete="off"
    data-testid={testid}
    oninput={typed}
    onchange={(event) => {
      // Filled in by something else than keys.
      if (event.currentTarget.value !== draft) {
        draft = event.currentTarget.value;
        typed();
      }
      commit();
    }}
    onfocus={() => {
      inside = true;
      if (before === null && !invalid) draft = text(value);
    }}
    onblur={() => {
      commit();
      inside = false;
      draft = text(value);
    }}
    onkeydown={key}
  />
  {#if unit}<span class="unit" aria-hidden="true">{unit}</span>{/if}
</span>
