<script lang="ts">
  // The node tray alone, with what can be counted about a gesture beside it.
  import GraphView from './shared/GraphView.svelte';
  import Tray from './shared/Tray.svelte';
  import { carry } from './shared/carry.svelte';
  import { graph } from './shared/graph.svelte';
  let numbers = $state('—');
  $effect(() => {
    if (carry.phase !== 'idle') return;
    const d = [...carry.delays].sort((a, b) => a - b);
    if (d.length) numbers = `${d.length} movements, half within ${d[Math.floor(d.length / 2)]!.toFixed(1)} ms, 95 % within ${d[Math.floor(d.length * 0.95)]!.toFixed(1)} ms`;
  });
</script>
<div class="p">
  <aside><div class="head">Nodes</div><div class="fill"><Tray /></div></aside>
  <main><GraphView start="end" /></main>
  <aside class="r">
    <div class="head">What happens</div>
    <dl>
      <dt>State</dt><dd data-testid="phase">{carry.phase}</dd>
      <dt>A drop here</dt><dd>{carry.phase !== 'held' ? '—' : !carry.over ? 'does nothing' : carry.target?.kind === 'wire' ? 'inserts into the wire' : carry.target?.kind === 'near' ? 'connects' : carry.guides.length ? 'aligns' : 'adds'}</dd>
      <dt>Commands sent</dt><dd data-testid="steps">{graph.steps}</dd>
      <dt>Last</dt><dd data-testid="said">{graph.said || '—'}</dd>
      <dt>Event to transform</dt><dd data-testid="delays">{numbers}</dd>
    </dl>
    <p class="quiet">Measured from the movement to the moment the picture of the node is told to move. The screen shows it one or two frames later; that part needs a camera or a trace.</p>
    <div class="sub">To try</div>
    <ul>
      <li>Take a row by any point: the hand keeps that point.</li>
      <li>Let go over the tray, press Esc, or leave the window: nothing changes.</li>
      <li>Come near the top or left edge of a node: a guide holds it. Alt sets it free.</li>
      <li>Carry <i>Threshold</i> over a wire that carries an image: the wire opens, its nodes make room.</li>
      <li>Carry <i>Find Blobs</i> to the right of a node that gives an image: it proposes the wire.</li>
      <li>Stay near the border: the canvas comes along.</li>
      <li>Ctrl Z takes back the node and its wires in one step.</li>
      <li>Arrows and Enter in the search field do the same without a pointer.</li>
    </ul>
    <button class="btn" disabled={!graph.past.length} onclick={graph.undo}>Undo</button>
  </aside>
</div>
<style>
  .p { display: grid; grid-template-columns: 248px minmax(0, 1fr) 272px; height: 100%; background: var(--surface); }
  aside { display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); } .r { border: 0; border-left: 1px solid var(--line); padding-bottom: 12px; overflow-y: auto; } .fill { flex: 1; min-height: 0; }
  dl { display: grid; grid-template-columns: 112px 1fr; gap: 6px 8px; margin: 4px 12px 8px; } dt { color: var(--text-3); } dd { margin: 0; } p, ul { margin: 4px 12px; } ul { padding-left: 14px; display: grid; gap: 5px; color: var(--text-2); } .btn { margin: 10px 12px; align-self: start; }
</style>
