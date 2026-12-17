<script lang="ts">
  // What the workflow said of every picture, with the way to each.
  import { all, nameOf, OUTCOMES, runs, samples } from './runs.svelte';
  let { onopen }: { onopen: (s: string) => void } = $props();
  const CHECKS = [['Hole', 'hole_ok'], ['Height', 'height_ok'], ['Slot', 'slot_ok'], ['Bead', 'bead_ok'], ['Screws', 'screws_ok'], ['Scratches', 'scratch_free'], ['Surface', 'clean'], ['Code', 'check_digit_ok']] as const;
</script>
<div class="study">
  <header><h2>Outcomes on Parts</h2><p class="quiet">Industrial inspection on {samples.length} pictures. Choose a line to see its picture; open it to follow the decision in the graph.</p></header>
  <table><thead><tr><th>Picture</th><th>Outcome</th>{#each CHECKS as [n] (n)}<th>{n}</th>{/each}<th class="num">Hole, px</th></tr></thead>
    <tbody>{#each samples as s (s)}{@const o = all[s]!.outputs}{@const [name, c] = OUTCOMES[o.outcome]}
      <tr class:on={runs.sample === s} onclick={() => void runs.show(s)} ondblclick={() => onopen(s)}><td><button onclick={() => onopen(s)}>{nameOf(s)}</button></td><td class={c}>{name}</td>
        {#each CHECKS as [n, k] (n)}<td>{#if !o.found}<span class="quiet">not judged</span>{:else if o[k]}<span class="quiet">{k === 'check_digit_ok' ? 'right' : 'within'}</span>{:else if k === 'check_digit_ok' && !(o.codes ?? []).length}<b class="quiet">not read</b>{:else if k === 'check_digit_ok'}<b class="bad">wrong</b>{:else}<b class="bad">not within</b>{/if}</td>{/each}
        <td class="num">{typeof o.hole_diameter === 'number' && o.hole_diameter >= 0 ? o.hole_diameter.toFixed(2) : '—'}</td></tr>{/each}</tbody></table>
</div>
<style>
  .study { height: 100%; overflow: auto; } header { padding: 8px 18px 8px; } h2 { font-size: var(--t-4); font-weight: 600; }
  table { border-collapse: collapse; margin: 4px 8px 20px; white-space: nowrap; } th { text-align: left; font-weight: 400; color: var(--text-3); position: sticky; top: 0; background: var(--surface); } th, td { padding: 6px 14px 6px 0; } th.num { text-align: right; }
  tbody tr:hover { background: var(--hover); } tr.on { background: var(--chosen); } td button:hover { color: var(--accent); text-decoration: underline; } td:first-child, th:first-child { padding-left: 10px; border-radius: 8px 0 0 8px; } td:last-child { border-radius: 0 8px 8px 0; }
</style>
