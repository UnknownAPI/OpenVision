<script lang="ts">
  // A list whose rows can be looked at before one is chosen. Of nodes: those
  // that take what a wire carries, or go into a wire, each with what it would
  // give on this picture. Of names: what a check may mean, or what a person
  // says a part is, each with what it does over the dataset. The highlighted
  // row is in the graph as it would be; choosing keeps exactly that.
  import { onMount } from 'svelte';
  import { isBlobs } from './engine';
  import { WIDTH, live, say, type Row } from './live.svelte';
  import Thumb from './Thumb.svelte';

  let { bounds, zoom }: { bounds: DOMRect; zoom: number } = $props();
  let el: HTMLDivElement;
  const menu = $derived(live.menu!);
  const W = $derived(menu.plain ? 292 : 312);
  const ROW = $derived(menu.plain ? 40 : 54);
  // Where it opens and how large it is depends on what was asked, not on which row is highlighted: it does not move.
  const place = $derived.by(() => {
    const h = 34 + Math.max(1, menu.rows.length) * ROW + 34;
    const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
    let [x, y] = [menu.x + 10, menu.y - 24];
    if (menu.side === 'beside') {
      x = menu.x + WIDTH * zoom + 18;
      if (x + W > bounds.right - 8) x = menu.x - W - 18;
      y = menu.y - live.handle * zoom;
    } else if (menu.side === 'below') {
      x = menu.x - W / 2;
      y = menu.y + 120 * zoom + 14;
      if (y + h > bounds.bottom - 60) y = menu.y - live.handle * zoom - 14 - h;
    } else if (x + W > innerWidth - 8) x = menu.x - W - 10;
    // A list of names may be asked for outside the graph: it stays in the window, a list of nodes in the graph.
    const box = menu.side === 'here' ? { left: 0, right: innerWidth, top: 0, bottom: innerHeight + 52 } : bounds;
    return { x: clamp(x, box.left + 8, box.right - W - 8), y: clamp(y, box.top + 44, box.bottom - h - 60), h };
  });
  type Said = { text: string; how: '' | 'bad' | 'good' | 'accent' | 'quiet' };
  /** What a node would give, or what it would do to the outputs. */
  function gives(row: Row): Said[] {
    const r = live.rowOf(row);
    const t = r.told;
    if (!t) return [{ text: 'Waiting', how: 'quiet' }];
    if (t.error) return [{ text: `Would fail: ${t.error}`, how: 'bad' }];
    if (t.needs) return [{ text: `Needs ${t.needs} as well`, how: 'quiet' }];
    if (t.unreached) return [{ text: 'Would not be reached', how: 'quiet' }];
    if (menu.side === 'below') {
      if (!r.outs) return [{ text: 'Waiting', how: 'quiet' }];
      return r.outs.length ? [{ text: r.outs.map((d) => `${d.name} ${d.from} → ${d.to}`).join(', '), how: 'accent' }] : [{ text: 'No output changes', how: 'quiet' }];
    }
    const blobs = r.main && t.outputs?.[r.main.id];
    if (isBlobs(blobs ?? undefined)) return [{ text: say(blobs), how: '' }];
    return r.first ? [{ text: `${r.first.name} ${say(t.outputs?.[r.first.id] ?? null)}`, how: '' }] : [{ text: 'A picture', how: 'quiet' }];
  }
  /** What a change would do over the dataset: how many pictures it makes right, and how many wrong. */
  function does(row: Row): Said[] {
    const e = live.effectOf(row);
    if (!e) return [{ text: 'Waiting', how: 'quiet' }];
    const told: Said[] = [...(e.fixed ? [{ text: `fixes ${e.fixed}`, how: 'good' as const }] : []), ...(e.broken ? [{ text: `breaks ${e.broken}`, how: 'bad' as const }] : [])];
    if (told.length) return told;
    return [{ text: e.differ ? `${e.differ} ${e.differ === 1 ? 'picture differs' : 'pictures differ'}, as right as before` : 'No picture changes', how: 'quiet' }];
  }
  function key(e: KeyboardEvent) {
    // The page may have closed it on the same key.
    if (!live.menu) return;
    const n = menu.rows.length;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (n) live.highlight((menu.index + (e.key === 'ArrowDown' ? 1 : n - 1)) % n); }
    else if (e.key === 'Enter') { e.preventDefault(); live.take(); }
    else if (e.key === 'Escape') { e.preventDefault(); live.closeMenu(); }
  }
  onMount(() => {
    el.focus();
    const away = (e: PointerEvent) => { if (!el.contains(e.target as globalThis.Node)) live.closeMenu(); };
    addEventListener('pointerdown', away, true);
    return () => removeEventListener('pointerdown', away, true);
  });
</script>

<div class="float fits" bind:this={el} role="listbox" tabindex="0" aria-label={menu.title} aria-activedescendant={menu.rows.length ? `fit-${menu.index}` : undefined} data-testid="fits"
  style:left="{place.x}px" style:top="{place.y}px" style:width="{W}px" onkeydown={key}>
  <div class="head"><span class="cut">{menu.title}</span></div>
  {#each menu.rows as row, i (row.id)}
    {@const said = row.says ? [{ text: row.says, how: 'quiet' as const }] : row.act ? [] : row.kind ? gives(row) : does(row)}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="row" class:on={i === menu.index} role="option" tabindex="-1" id="fit-{i}" aria-selected={i === menu.index} data-testid="fit-{row.id}" style:height="{ROW}px"
      onpointermove={() => live.highlight(i)} onclick={() => { live.highlight(i); live.take(); }}>
      {#if row.kind && row.hand}
        {@const r = live.rowOf(row)}
        <span class="thumb" class:faint={!r.told}>
          {#if r.main}<Thumb value={r.told?.outputs?.[r.main.id]} backdrop={live.picture()} w={60} h={45} />
          {:else}<b class="cut">{r.told?.outputs && r.first ? say(r.told.outputs[r.first.id] ?? null) : ''}</b>{/if}
        </span>
      {:else}<span class="mark">{#if row.dot}<i style:background={row.dot}></i>{/if}</span>{/if}
      <span class="text"><span class="cut name">{row.name}</span>{#if said.length}<span class="cut">{#each said as s, j (j)}{j ? ', ' : ''}<span class={s.how}>{s.text}</span>{/each}</span>{/if}</span>
    </div>
  {:else}<p class="quiet none" style:height="{ROW}px">{menu.none}</p>{/each}
  <div class="foot quiet">{#if menu.rows.some((r) => r.hand)}<span class="key">↑</span><span class="key">↓</span> shows it in the graph<span class="grow"></span><span class="key">Enter</span> keeps{:else if menu.rows.length}<span class="key">↑</span><span class="key">↓</span><span class="grow"></span><span class="key">Enter</span> says so{:else}<span class="key">Esc</span> closes{/if}</div>
</div>

<style>
  .fits { position: fixed; z-index: 35; padding: 0 4px 4px; outline: none; animation: open var(--m-menu) var(--ease-out); }
  @keyframes open { from { opacity: 0; scale: 0.98; } }
  .head { padding: 0 8px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 0 6px; border-radius: var(--r-2); cursor: default; }
  .row.on { background: var(--chosen); }
  .thumb { flex: none; width: 60px; height: 45px; display: grid; place-items: center; border-radius: 6px; overflow: hidden; background: var(--field); transition: opacity var(--m-place) var(--ease-out); }
  .thumb.faint { opacity: 0.4; } .thumb b { max-width: 56px; font-size: var(--t-2); }
  .mark { flex: none; width: 14px; display: grid; place-items: center; } .mark i { width: 9px; height: 9px; border-radius: 50%; }
  .text { display: grid; min-width: 0; font-size: var(--t-1); color: var(--text-2); } .name { font-size: var(--t-2); font-weight: 600; color: var(--text); }
  .none { display: grid; align-items: center; padding: 0 8px; }
  .foot { display: flex; align-items: center; gap: 5px; height: 30px; padding: 0 8px; font-size: var(--t-1); }
</style>
