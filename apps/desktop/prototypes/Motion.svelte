<script lang="ts">
  // Motions side by side: what is proposed, what was held against it. Every
  // one can be turned round while it runs.
  import Picture from './shared/Picture.svelte';
  import Scrub from './shared/Scrub.svelte';
  import { shell } from './shared/shell.svelte';
  interface Way { name: string; ms: number; ease: string }
  const OUT = 'cubic-bezier(0.2, 0.7, 0.2, 1)';
  const BOTH = 'cubic-bezier(0.4, 0, 0.1, 1)';
  const SPRING = 'linear(0, 0.32, 0.72, 1.02, 1.09, 1.07, 1.02, 0.99, 1)';
  const none: Way = { name: 'None', ms: 0, ease: 'linear' };
  const DEMOS: { id: string; name: string; why: string; ways: Way[]; pick: number }[] = [
    { id: 'place', name: 'Node placement', why: 'The node goes from the hand to the place the guide names. Longer than 130 ms and one waits for it; a spring says it is loose.', ways: [none, { name: '130 ms', ms: 130, ease: OUT }, { name: 'Spring 320 ms', ms: 320, ease: SPRING }], pick: 1 },
    { id: 'menu', name: 'Menu appearance', why: 'Fades and rises by 5 px from what opened it. It can be used from the first frame.', ways: [none, { name: '120 ms', ms: 120, ease: OUT }, { name: '240 ms', ms: 240, ease: OUT }], pick: 1 },
    { id: 'panel', name: 'Panel expansion', why: 'The content stands still and is uncovered, so nothing in it is laid out again on the way.', ways: [none, { name: '180 ms', ms: 180, ease: BOTH }, { name: '320 ms', ms: 320, ease: BOTH }], pick: 1 },
    { id: 'zoom', name: 'Going to a node', why: 'Only when the view is moved for the person, so that they see where it went. Wheel and drag never use it.', ways: [none, { name: '220 ms', ms: 220, ease: BOTH }, { name: '600 ms', ms: 600, ease: BOTH }], pick: 1 },
    { id: 'select', name: 'Selection', why: 'At once. A fade makes a click feel as if it had been missed.', ways: [{ name: 'At once', ms: 0, ease: 'linear' }, { name: '80 ms', ms: 80, ease: OUT }, { name: '200 ms', ms: 200, ease: OUT }], pick: 0 },
    { id: 'reorder', name: 'Tabs change places', why: 'The others slide; the one held stays with the hand. To try with the hand: drag a tab in concept A.', ways: [none, { name: '130 ms', ms: 130, ease: OUT }, { name: '260 ms', ms: 260, ease: OUT }], pick: 1 },
    { id: 'dock', name: 'Docking preview', why: 'One outline moves between the places instead of several blinking. To try: drag a tab over an editor in concept A.', ways: [none, { name: '120 ms', ms: 120, ease: OUT }, { name: '300 ms', ms: 300, ease: OUT }], pick: 1 },
  ];
  let chosen = $state<Record<string, number>>(Object.fromEntries(DEMOS.map((d) => [d.id, d.pick])));
  let on = $state<Record<string, boolean>>({ menu: true, panel: true });

  // Snapping is done with the hand, not with a button.
  const SNAPS = [{ name: 'None', tau: -1 }, { name: 'At once', tau: 0 }, { name: 'Within 60 ms', tau: 22 }];
  let snap = $state(2);
  let wire: SVGPathElement;
  let dot: SVGCircleElement;
  let box: SVGSVGElement;
  const port = { x: 250, y: 46 };
  let caught = $state(false);
  let held = false;
  let hand = { x: 120, y: 90 };
  let at = { x: 120, y: 90 };
  let last = 0;
  function draw() {
    wire.setAttribute('d', `M30 46 C 90 46, ${at.x - 60} ${at.y}, ${at.x} ${at.y}`);
    dot.setAttribute('cx', String(at.x));
    dot.setAttribute('cy', String(at.y));
  }
  let pull = { x: 0, y: 0 };
  function tick(now: number) {
    const ms = Math.min(50, now - last);
    last = now;
    const tau = SNAPS[snap]!.tau;
    const near = tau >= 0 && Math.hypot(hand.x - port.x, hand.y - port.y) < (caught ? 34 : 24);
    caught = near;
    const want = near ? { x: port.x - hand.x, y: port.y - hand.y } : { x: 0, y: 0 };
    const share = tau <= 0 || document.documentElement.classList.contains('still') ? 1 : 1 - Math.exp(-ms / tau);
    pull = { x: pull.x + (want.x - pull.x) * share, y: pull.y + (want.y - pull.y) * share };
    at = { x: hand.x + pull.x, y: hand.y + pull.y };
    draw();
    if (held) requestAnimationFrame(tick);
  }
  function move(e: PointerEvent) {
    if (!held) return;
    const r = box.getBoundingClientRect();
    hand = { x: ((e.clientX - r.left) / r.width) * 300, y: ((e.clientY - r.top) / r.height) * 120 };
    if (!caught) { at = { x: hand.x + pull.x, y: hand.y + pull.y }; draw(); }
  }
  let number = $state(4.2);
  let live = $state(4.2);
  let edit = $state(true);
</script>

<div class="m">
  <section class="card">
    <h3>Picking up a node</h3>
    <p>The row becomes the head of the node and the body unrolls below it, 110 ms, while it already follows the hand. The node itself is never late.</p>
    <a class="btn" href="#/tray" onclick={() => (shell.palette = false)}>Try it in the node tray</a>
  </section>
  <section class="card">
    <h3>Port snapping</h3>
    <div class="ways">{#each SNAPS as s, i (s.name)}<button class="btn" class:on={snap === i} aria-pressed={snap === i} onclick={() => (snap = i)}>{s.name}{i === 2 ? ' ·' : ''}</button>{/each}</div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <svg viewBox="0 0 300 120" bind:this={box} class="stage snap" onpointerdown={(e) => { held = true; (e.currentTarget as Element).setPointerCapture(e.pointerId); last = performance.now(); pull = { x: 0, y: 0 }; move(e); requestAnimationFrame(tick); }} onpointermove={move} onpointerup={() => { held = false; caught = false; }}>
      <circle cx="30" cy="46" r="4" class="p" /><circle cx={port.x} cy={port.y} r={caught ? 7 : 4} class="p" class:caught /><path bind:this={wire} d="M30 46 C 90 46, 60 90, 120 90" class="w" /><circle bind:this={dot} cx="120" cy="90" r="4" class="h" />
    </svg>
    <p>Drag the end of the wire. The magnet catches at 24 and lets go at 34, so that it does not flicker.</p>
  </section>
  {#each DEMOS as d (d.id)}
    {@const way = d.ways[chosen[d.id]!]!}
    <section class="card" style:--d="{way.ms}ms" style:--e={way.ease}>
      <h3>{d.name}</h3>
      <div class="ways">{#each d.ways as w, i (w.name)}<button class="btn" class:on={chosen[d.id] === i} aria-pressed={chosen[d.id] === i} onclick={() => { chosen[d.id] = i; on[d.id] = !on[d.id]; }}>{w.name}{i === d.pick ? ' ·' : ''}</button>{/each}</div>
      <button class="stage k-{d.id}" class:go={on[d.id]} onclick={() => (on[d.id] = !on[d.id])} aria-label="Play {d.name}" data-testid="motion-{d.id}">
        {#if d.id === 'place'}<i class="slot"></i><i class="node"></i>
        {:else if d.id === 'menu'}<i class="opener"></i><i class="menu"><b></b><b></b><b></b></i>
        {:else if d.id === 'panel'}<i class="side"><b></b><b></b><b></b></i><i class="rest"></i>
        {:else if d.id === 'zoom'}<i class="world"><b></b><b></b><b class="to"></b></i>
        {:else if d.id === 'select'}<i class="node"></i>
        {:else if d.id === 'reorder'}<i class="t one"></i><i class="t two"></i><i class="t three"></i>
        {:else}<i class="pane"></i><i class="pane"></i><i class="out"></i>{/if}
      </button>
      <p>{d.why}</p>
    </section>
  {/each}
  <section class="card">
    <h3>Numbers by hand</h3>
    <div class="num1"><Scrub label="Tolerance" value={number} min={0} max={10} step={0.1} unit="px" onchange={(v) => (number = live = v)} oninput={(v) => (live = v)} /></div>
    <div class="stage tol"><i style:width="{live * 10}%"></i></div>
    <p>Every step shows at once, without easing. 4 px a step, Shift ten steps, Alt a tenth, Esc puts it back. Letting go is one change.</p>
  </section>
  <section class="card tall">
    <h3>Zone in the picture</h3>
    <div class="stage big"><Picture bind:edit /></div>
    <p>Handles keep their size, the opposite side stays, Shift keeps the direction, near 0° the turn holds. The number stands by the hand. Nothing is eased.</p>
  </section>
  <p class="foot quiet">A dot marks what is proposed. With <i>Reduced motion</i> nothing moves by itself; outlines, marks and text that say what will happen stay.</p>
</div>

<style>
  .m { height: 100%; overflow-y: auto; padding: 18px; display: grid; grid-template-columns: repeat(auto-fill, minmax(310px, 1fr)); gap: 14px; align-content: start; background: var(--app); }
  .card { background: var(--surface); border: 1px solid var(--line); border-radius: var(--r-3); padding: 14px; display: flex; flex-direction: column; gap: 10px; align-items: start; } h3 { font-size: var(--t-3); font-weight: 600; } p { color: var(--text-2); } .foot { grid-column: 1 / -1; } a.btn { text-decoration: none; }
  .ways { display: flex; gap: 6px; } .btn.on { border-color: var(--accent); background: var(--chosen); }
  .stage { position: relative; display: block; width: 100%; height: 112px; background: var(--canvas); border: 1px solid var(--line); border-radius: var(--r-2); overflow: hidden; } .tall { grid-row: span 2; } .big { height: 300px; } .tol { height: 26px; } .tol i { display: block; height: 100%; background: var(--chosen); } .num1 { width: 150px; }
  .stage i, .stage b { display: block; } :global(.still) .stage { --d: 0ms !important; }
  .snap { cursor: crosshair; touch-action: none; } .p { fill: var(--text-3); } .p.caught { fill: var(--accent); } .w { fill: none; stroke: var(--accent); stroke-width: 1.6; } .h { fill: var(--accent); }
  .node { position: absolute; left: 24px; top: 20px; width: 92px; height: 46px; border-radius: var(--r-2); background: var(--raised); border: 1px solid var(--line-2); transition: transform var(--d) var(--e), border-color var(--d) var(--e), box-shadow var(--d) var(--e); box-shadow: var(--shadow-held); } .slot { position: absolute; left: 180px; top: 42px; width: 92px; height: 46px; border: 1px dashed var(--accent); border-radius: var(--r-2); } .k-place.go .node { transform: translate(156px, 22px); box-shadow: var(--shadow-1); }
  .k-select .node { left: 100px; top: 32px; box-shadow: 0 0 0 0 var(--accent); } .k-select.go .node { border-color: var(--accent); box-shadow: 0 0 0 1.5px var(--accent); }
  .opener { position: absolute; left: 20px; top: 12px; width: 70px; height: 20px; border-radius: var(--r-1); background: var(--active); } .menu { position: absolute; left: 20px; top: 38px; width: 130px; padding: 8px; display: grid; gap: 7px; background: var(--raised); border: 1px solid var(--line); border-radius: var(--r-2); box-shadow: var(--shadow-2); opacity: 0; translate: 0 -5px; transition: opacity var(--d) var(--e), translate var(--d) var(--e); } .menu b, .side b { height: 8px; border-radius: 2px; background: var(--active); } .menu.menu b { width: 80%; } .go .menu { opacity: 1; translate: 0 0; }
  .rest::after { content: ''; position: absolute; left: 24px; top: 34px; width: 84px; height: 40px; border-radius: var(--r-2); border: 1px solid var(--line-2); background: var(--raised); } .side { position: absolute; inset: 0 auto 0 0; width: 120px; padding: 14px 12px; border-right: 1px solid var(--line); background: var(--surface); clip-path: inset(0 100% 0 0); transition: clip-path var(--d) var(--e); z-index: 1; } .side b { margin-bottom: 8px; } .rest { position: absolute; inset: 0; background: var(--canvas); transition: translate var(--d) var(--e); } .go .side { clip-path: inset(0); } .go .rest { translate: 120px 0; }
  .world { position: absolute; inset: 0; transform-origin: 0 0; transition: transform var(--d) var(--e); } .world b { position: absolute; width: 40px; height: 22px; border-radius: 3px; background: var(--raised); border: 1px solid var(--line-2); left: 40px; top: 30px; } .world b:nth-child(2) { left: 120px; top: 62px; } .world b.to { left: 220px; top: 24px; border-color: var(--accent); } .go .world { transform: translate(-450px, -32px) scale(2.5); }
  .t { position: absolute; top: 40px; width: 80px; height: 28px; border-radius: var(--r-2); background: var(--raised); border: 1px solid var(--line-2); transition: translate var(--d) var(--e); } .one { left: 20px; border-color: var(--accent); } .two { left: 106px; } .three { left: 192px; } .go .one { translate: 172px 0; } .go .two, .go .three { translate: -86px 0; }
  .pane { position: absolute; inset: 8px auto 8px 8px; width: calc(50% - 12px); border: 1px solid var(--line); border-radius: var(--r-2); } .pane + .pane { left: calc(50% + 4px); } .out { position: absolute; left: 8px; top: 8px; bottom: 8px; width: calc(50% - 12px); border: 1.5px solid var(--accent); border-radius: var(--r-2); background: var(--chosen); transition: translate var(--d) var(--e), width var(--d) var(--e); } .go .out { translate: calc(100% + 8px) 0; }
</style>
