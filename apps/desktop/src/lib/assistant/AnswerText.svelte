<script lang="ts">
  // An answer with its numbers marked by what backs them (spec section 9):
  // a number a tool result of this conversation contains names that tool and
  // opens its step; one no result contains is unverified, whatever the
  // wording says. The state comes from the backend's check, not from here.
  import type { NumberCheck } from '$lib/bindings/assistant/NumberCheck';

  let {
    text,
    numbers = [],
    open,
    isNode = () => false,
    showNode = () => {},
  }: { text: string; numbers?: NumberCheck[]; open: (call: string) => void; isNode?: (name: string) => boolean; showNode?: (name: string) => void } = $props();

  /** Plain text with `node` references of the document in front of the person made links. */
  function linked(plain: string): ({ text: string } | { node: string })[] {
    return plain.split(/(`[^`\n]+`)/).map((part) => (part.length > 2 && part.startsWith('`') && part.endsWith('`') && isNode(part.slice(1, -1)) ? { node: part.slice(1, -1) } : { text: part }));
  }

  const STATE: Record<string, string> = { read: 'read from', executed: 'from a run of', measured: 'measured by', changed: 'from', suggested: 'proposed by' };
  /** The text in pieces: plain, and each checked number. Places count characters, as the backend's do. */
  const pieces = $derived.by(() => {
    const chars = Array.from(text);
    const out: ({ plain: string } | { number: NumberCheck; shown: string })[] = [];
    let at = 0;
    for (const n of [...numbers].sort((a, b) => a.start - b.start)) {
      if (n.start < at || n.end > chars.length) continue;
      if (n.start > at) out.push({ plain: chars.slice(at, n.start).join('') });
      out.push({ number: n, shown: chars.slice(n.start, n.end).join('') });
      at = n.end;
    }
    if (at < chars.length) out.push({ plain: chars.slice(at).join('') });
    return out;
  });
  const unverified = $derived(numbers.filter((n) => !n.call && !n.derived).length);
  const derivedCount = $derived(numbers.filter((n) => !n.call && n.derived).length);
</script>

{#each pieces as piece, i (i)}{#if 'plain' in piece}{#each linked(piece.plain) as part, j (j)}{#if 'node' in part}<button type="button" class="ov-claim backed font-mono" title="Show {part.node} in the graph" onclick={() => showNode(part.node)} data-testid="assistant-node-link">{part.node}</button>{:else}{part.text}{/if}{/each}{:else if piece.number.call}<button
      type="button"
      class="ov-claim backed"
      title={`${STATE[piece.number.evidence ?? 'read'] ?? 'from'} ${piece.number.tool ?? 'a tool'} (call ${piece.number.call}): show the step`}
      onclick={() => open(piece.number.call!)}
      data-testid="assistant-number-backed">{piece.shown}</button
    >{:else if piece.number.derived}<button
      type="button"
      class="ov-claim backed derived"
      title={`Derived: ${piece.number.derived.formula}, from calls ${piece.number.derived.calls.join(' and ')}: show the first`}
      onclick={() => open(piece.number.derived!.calls[0]!)}
      data-testid="assistant-number-derived">{piece.shown}</button
    >{:else}<span class="ov-claim unverified" title="No tool result of this conversation contains this number: unverified" data-testid="assistant-number-unverified">{piece.shown}</span>{/if}{/each}
{#if numbers.length > 0}
  <span class="mt-1 block text-2xs text-muted-foreground" data-testid="assistant-numbers">
    {numbers.length - unverified - derivedCount} of {numbers.length} {numbers.length === 1 ? 'number' : 'numbers'} from a tool result{derivedCount > 0 ? `; ${derivedCount} derived from them` : ''}{unverified > 0 ? `; ${unverified} unverified` : ''}
  </span>
{/if}

<style>
  .ov-claim {
    font: inherit;
    border-radius: calc(var(--spacing) * 0.5);
    outline: none;
    text-decoration-line: underline;
    text-decoration-style: dotted;
    text-underline-offset: 2px;
  }
  .backed {
    cursor: pointer;
    text-decoration-color: var(--color-muted-foreground);
  }
  .backed:hover {
    color: var(--color-primary);
  }
  .backed:focus-visible {
    box-shadow: 0 0 0 2px var(--ring);
  }
  .derived {
    text-decoration-style: dashed;
  }
  .unverified {
    text-decoration-color: var(--color-warning);
    text-decoration-style: wavy;
  }
</style>
