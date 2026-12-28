<script lang="ts">
  // The picture that is looked at. It stays where it was put: resting on one
  // node and then on another compares the same pixels.
  import { shell } from '../shared/shell.svelte';
  import { paint } from './draw';
  import { isBlobs, isImg, kindOf } from './engine';
  import { labelOf, live, nameOf } from './live.svelte';

  let canvas: HTMLCanvasElement;
  let w = $state(0);
  let h = $state(0);
  let placed = $state<{ k: number; x: number; y: number } | null>(null);
  let drag: { x: number; y: number; from: { k: number; x: number; y: number } } | null = null;
  const shown = $derived(live.shown);
  const node = $derived(shown ? live.node(shown.node) : undefined);
  const v = $derived(shown ? live.view(shown.node) : null);
  const value = $derived(shown ? v?.told?.outputs?.[shown.out] : undefined);
  const size = $derived.by(() => { const p = isImg(value) ? value : live.picture(); return { w: p?.w ?? 640, h: p?.h ?? 480 }; });
  const fit = $derived(w && h ? Math.min(w / size.w, h / size.h) : 1);
  const t = $derived(placed ?? { k: fit, x: (w - size.w * fit) / 2, y: (h - size.h * fit) / 2 });
  $effect(() => { void shell.theme; paint(canvas, value, live.picture()); });
  const port = $derived(node && shown ? kindOf(node).outputs.find((p) => p.id === shown.out) : undefined);
  const says = $derived(live.before ? 'Before' : !v ? '' : v.look === 'preview' ? (live.hand?.word ?? 'Preview') : v.look === 'waiting' ? 'Waiting' : v.look === 'changed' ? 'Changed' : '');
  const why = $derived(v ? live.why(v.told, v.look) : '');

  function wheel(e: WheelEvent & { currentTarget: HTMLElement }) {
    e.preventDefault();
    const r = e.currentTarget.getBoundingClientRect();
    const [px, py] = [e.clientX - r.left, e.clientY - r.top];
    const k = Math.min(24, Math.max(fit * 0.5, t.k * Math.exp(-e.deltaY * 0.0016)));
    placed = { k, x: px - (px - t.x) * (k / t.k), y: py - (py - t.y) * (k / t.k) };
  }
</script>

<section class="viewer" aria-label="Picture">
  <header class="head">
    <span class="cut grow" data-testid="viewer-title">{node?.title ?? 'Nothing'}{#if port}<span class="quiet">{' › '}{port.name}{#if isBlobs(value)}, {value.length} found{/if}</span>{/if}</span>
    {#if says}<span class="tag" data-says={says} data-testid="viewer-says">{says}</span>{/if}
    {#if !live.pin && live.peek}<span class="quiet">Looking</span>{/if}
    <button class="icon" class:on={!!live.pin} aria-pressed={!!live.pin} title="{live.pin ? 'Let the picture follow again' : 'Keep this picture here'} (P)" aria-label="Keep this picture here" onclick={() => live.togglePin()}>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5M9 3h6l-1 6 3 3v2H7v-2l3-3z" /></svg>
    </button>
  </header>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="stage" bind:clientWidth={w} bind:clientHeight={h} onwheel={wheel} ondblclick={() => (placed = null)}
    onpointerdown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); drag = { x: e.clientX, y: e.clientY, from: t }; }}
    onpointermove={(e) => { if (drag && (placed || Math.hypot(e.clientX - drag.x, e.clientY - drag.y) > 3)) placed = { k: drag.from.k, x: drag.from.x + e.clientX - drag.x, y: drag.from.y + e.clientY - drag.y }; }}
    onpointerup={() => (drag = null)} onpointercancel={() => (drag = null)}>
    <canvas bind:this={canvas} width={size.w} height={size.h} class:sharp={t.k > 2} class:faint={v?.look === 'waiting'} style:transform="translate({t.x}px, {t.y}px) scale({t.k})"></canvas>
    {#if why}<p class="why" class:calm={!!v?.told?.needs}>{why}</p>{/if}
  </div>
  <footer class="quiet">
    <span>{Math.round(t.k * 100)} %</span><button class="cut pic" data-testid="viewer-picture" title="What a person says this part is" onclick={(e) => live.openLabel(live.sample, { x: e.clientX, y: e.clientY })}>{nameOf(live.sample)}{labelOf(live.sample) ? `, labelled ${labelOf(live.sample)!.name}` : ', not labelled'}</button><span class="grow"></span>
    <span>{placed ? 'Double-click to fit' : 'Wheel zooms, dragging moves'}</span>
  </footer>
</section>

<style>
  .viewer { display: flex; flex-direction: column; }
  .tag { font-weight: 600; font-size: var(--t-1); color: var(--accent); padding: 1px 7px; border-radius: 9px; background: var(--chosen); margin-right: 4px; }
  .tag[data-says='Waiting'] { color: var(--text-3); background: var(--field); }
  .stage { position: relative; height: 252px; margin: 0 8px; border-radius: var(--r-2); overflow: hidden; background: var(--field); cursor: grab; touch-action: none; --mark: oklch(0.8 0.14 200); }
  canvas { position: absolute; left: 0; top: 0; transform-origin: 0 0; transition: opacity var(--m-place) var(--ease-out); }
  canvas.sharp { image-rendering: pixelated; } canvas.faint { opacity: 0.45; }
  .why.calm { color: var(--text-3); }
  .why { position: absolute; inset: 0; display: grid; place-items: center; padding: 24px; text-align: center; color: var(--bad); background: color-mix(in oklch, var(--surface) 86%, transparent); }
  .pic { min-width: 0; border-radius: var(--r-1); padding: 0 4px; margin: 0 -4px; } .pic:hover { color: var(--text); background: var(--hover); }
  footer { display: flex; gap: 8px; padding: 5px 14px 8px; font-size: var(--t-1); }
</style>
