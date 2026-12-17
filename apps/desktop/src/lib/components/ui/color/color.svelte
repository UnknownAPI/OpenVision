<script lang="ts">
  // A colour: a small patch that opens the one picker of the application.
  // Picking one of the palette is done with one click. The area and the hue
  // show at once what they do (`onlive`) and become one change when the picker
  // closes; Escape brings back the colour that was there.
  import Check from '@lucide/svelte/icons/check';
  import { Popup } from '../popup';
  import { NumberField } from '../number';
  import { hexOf, hexOfHsv, hexOfRgb, hsvOf, rgbOf, type Hsv } from './convert';
  import { PALETTE, recent } from './palette.svelte';

  let {
    value,
    onchange,
    onlive,
    used = [],
    reset = null,
    disabled = false,
    label = 'Colour',
    testid,
    class: more = 'size-6',
  }: {
    /** `#rrggbb`; null: none is set. */
    value: string | null;
    onchange: (color: string) => void;
    /** While it is picked; the colour from before when it is given up. */
    onlive?: (color: string) => void;
    /** Colours others have, with whose they are. */
    used?: readonly { color: string; name: string }[];
    /** What it is when nobody chose. */
    reset?: string | null;
    disabled?: boolean;
    label?: string;
    testid?: string;
    class?: string;
  } = $props();

  let patch = $state<HTMLButtonElement>();
  /** The colour from before, while the picker is open. */
  let was = $state<string | null>(null);
  let hsv = $state.raw<Hsv>({ h: 0, s: 0, v: 0 });
  let exact = $state(false);
  let text = $state('');
  const now = $derived(hexOfHsv(hsv));
  const rgb = $derived(rgbOf(now));
  const wrong = $derived(hexOf(text) === null);

  function open(): void {
    const from = hexOf(value ?? '') ?? '#888888';
    hsv = hsvOf(from);
    [was, text] = [from, from];
  }
  function show(next: Hsv): void {
    hsv = next;
    text = hexOfHsv(next);
    onlive?.(text);
  }
  /** Grey has no hue: the one that is set stays. */
  function pick(hex: string): void {
    const next = hsvOf(hex);
    show(next.s === 0 ? { ...next, h: hsv.h } : next);
  }
  function close(keep: boolean): void {
    if (was === null) return;
    const [before, after] = [was, now];
    was = null;
    if (keep && after !== before) {
      recent.add(after);
      onchange(after);
    } else if (after !== before) onlive?.(before);
  }
  function take(hex: string): void {
    pick(hex);
    close(true);
    patch?.focus();
  }

  const share = (event: PointerEvent, along: 'x' | 'y') => {
    const at = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const part = along === 'x' ? (event.clientX - at.left) / at.width : (event.clientY - at.top) / at.height;
    return Math.max(0, Math.min(1, Number.isFinite(part) ? part : 0));
  };
  function pressed(event: PointerEvent, move: (event: PointerEvent) => void): void {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    move(event);
  }
  const held = (event: PointerEvent) => (event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId);
  const inArea = (event: PointerEvent) => show({ ...hsv, s: share(event, 'x'), v: 1 - share(event, 'y') });
  const inHue = (event: PointerEvent) => show({ ...hsv, h: share(event, 'x') * 359.9 });
  function areaKey(event: KeyboardEvent): void {
    const by = event.shiftKey ? 0.1 : 0.01;
    const x = event.key === 'ArrowRight' ? by : event.key === 'ArrowLeft' ? -by : 0;
    const y = event.key === 'ArrowUp' ? by : event.key === 'ArrowDown' ? -by : 0;
    if (x === 0 && y === 0) return;
    event.preventDefault();
    const inside = (n: number) => Math.max(0, Math.min(1, n));
    show({ ...hsv, s: inside(hsv.s + x), v: inside(hsv.v + y) });
  }
  function hueKey(event: KeyboardEvent): void {
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[event.key];
    if (by === undefined) return;
    event.preventDefault();
    show({ ...hsv, h: (hsv.h + by * (event.shiftKey ? 10 : 1) + 360) % 360 });
  }
  function typed(): void {
    const hex = hexOf(text);
    if (hex === null) return;
    const next = hsvOf(hex);
    hsv = next.s === 0 ? { ...next, h: hsv.h } : next;
    onlive?.(hex);
  }
</script>

{#snippet row(title: string, colors: readonly { color: string; name: string }[])}
  <p class="mt-3 mb-1.5 text-2xs text-muted-foreground">{title}</p>
  <div class="flex flex-wrap gap-1.5">
    {#each colors as c (c.color + c.name)}<button type="button" class="one" style:--color={c.color} aria-label={c.name} title={c.name} onclick={() => take(c.color)} data-testid="color-{c.color}">{#if c.color === was}<Check class="size-3" />{/if}</button>{/each}
  </div>
{/snippet}
<button type="button" class="patch {more}" class:none={value === null} style:--color={was === null ? (value ?? 'transparent') : now} bind:this={patch} {disabled} aria-label={label} aria-haspopup="dialog" aria-expanded={was !== null} title={label} data-testid={testid} data-color={value ?? ''} onclick={() => (was === null ? open() : close(true))}></button>
{#if was !== null && patch}
  <Popup anchor={patch} {label} role="dialog" testid="color-picker" class="w-60 p-3" onclose={(why) => close(why === 'outside')} onkeydown={(event) => { if (event.key === 'Enter' && !(event.target instanceof HTMLButtonElement)) { event.preventDefault(); close(true); patch?.focus(); } }}>
    <div
      class="area"
      style:--hue={hsv.h}
      role="slider"
      tabindex="0"
      aria-label="Saturation and brightness"
      aria-valuenow={Math.round(hsv.s * 100)}
      aria-valuetext="{Math.round(hsv.s * 100)} % saturation, {Math.round(hsv.v * 100)} % brightness"
      data-testid="color-area"
      onpointerdown={(e) => pressed(e, inArea)}
      onpointermove={(e) => held(e) && inArea(e)}
      onkeydown={areaKey}
    >
      <span class="knob" style:left="{hsv.s * 100}%" style:top="{(1 - hsv.v) * 100}%" style:background={now}></span>
    </div>
    <div class="hue" role="slider" tabindex="0" aria-label="Hue" aria-valuemin="0" aria-valuemax="360" aria-valuenow={Math.round(hsv.h)} data-testid="color-hue" onpointerdown={(e) => pressed(e, inHue)} onpointermove={(e) => held(e) && inHue(e)} onkeydown={hueKey}>
      <span class="knob" style:left="{(hsv.h / 360) * 100}%" style:top="50%" style:background="hsl({hsv.h} 100% 50%)"></span>
    </div>
    <div class="mt-2.5 flex items-center gap-2">
      <span class="flex h-6.5 w-12 shrink-0 overflow-hidden rounded-md" title="Before, and now">
        <button type="button" class="flex-1 rounded-none!" style:background={was} aria-label="Previous colour: {was}" onclick={() => pick(was!)}></button><span class="flex-1" style:background={now}></span>
      </span>
      <input class="ov-field min-w-0 flex-1 font-mono" bind:value={text} oninput={typed} onblur={() => (text = now)} aria-label="Hexadecimal value" aria-invalid={wrong} spellcheck="false" autocomplete="off" data-testid="color-hex" />
      <button type="button" class="ov-quiet" aria-expanded={exact} title="Red, green and blue as numbers" onclick={() => (exact = !exact)}>RGB</button>
    </div>
    {#if exact}
      <div class="mt-2 grid grid-cols-3 gap-1.5">
        {#each ['Red', 'Green', 'Blue'] as name, i (name)}<NumberField class="w-full" label={name} title={name} value={rgb[i]!} whole min={0} max={255} step={1} onlive={(n) => n !== null && pick(hexOfRgb(rgb.map((c, j) => (i === j ? n : c))))} />{/each}
      </div>
    {/if}
    {@render row('Palette', PALETTE)}
    {#if used.length > 0}{@render row('In use', used.slice(0, 16))}{/if}
    {#if recent.colors.length > 0}{@render row('Recent', recent.colors.map((color) => ({ color, name: color })))}{/if}
    {#if reset !== null && reset !== now}<button type="button" class="ov-quiet mt-2 -ml-1" onclick={() => take(reset)}>Reset to default</button>{/if}
  </Popup>
{/if}

<style>
  .patch {
    flex-shrink: 0;
    border-radius: var(--radius-sm);
    background: var(--color);
    box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--foreground) 18%, transparent);
    transition: transform var(--motion-press) var(--ease);
  }
  .patch.none {
    background: linear-gradient(to top right, transparent 46%, var(--destructive) 46% 54%, transparent 54%), var(--field);
  }
  .patch:active:not(:disabled) {
    transform: scale(0.92);
  }
  .patch:disabled {
    opacity: 0.6;
  }
  .area {
    position: relative;
    height: calc(var(--spacing) * 34);
    border-radius: var(--radius-md);
    background: linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, hsl(var(--hue) 100% 50%));
    cursor: crosshair;
    touch-action: none;
  }
  .hue {
    position: relative;
    height: calc(var(--spacing) * 2.5);
    margin-top: calc(var(--spacing) * 3);
    border-radius: 999px;
    background: linear-gradient(to right, #f00, #ff0 16.7%, #0f0 33.3%, #0ff 50%, #00f 66.7%, #f0f 83.3%, #f00);
    cursor: ew-resize;
    touch-action: none;
  }
  .knob {
    position: absolute;
    width: calc(var(--spacing) * 3.5);
    height: calc(var(--spacing) * 3.5);
    border: 2px solid #fff;
    border-radius: 999px;
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.35), 0 1px 3px rgb(0 0 0 / 0.4);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }
  .one {
    display: grid;
    place-items: center;
    width: calc(var(--spacing) * 5);
    height: calc(var(--spacing) * 5);
    border-radius: 999px;
    background: var(--color);
    color: #fff;
    box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--foreground) 18%, transparent);
    transition: transform var(--motion-press) var(--ease);
  }
  .one :global(svg) {
    filter: drop-shadow(0 0 1px #000);
  }
  .one:hover {
    transform: scale(1.15);
  }
  .one:active {
    transform: scale(1.02);
  }
</style>
