<script lang="ts">
  // A change the assistant proposes: what it says it does, what it would
  // change (each change with its two sides, as when two versions are
  // compared), whether the result would run; Accept applies it as one undo
  // step, Reject leaves the workflow as it is. "Try it" runs the workflow
  // with the change on a copy and shows its outputs beside the last run's.
  import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
  import type { PublishedValue } from '$lib/bindings/PublishedValue';
  import type { TypeMap } from '$lib/types';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { Proposal } from '$lib/bindings/assistant/Proposal';
  import { partName, sides } from '$lib/changes';
  import { Button } from '$lib/components/ui/button';

  let {
    proposal,
    types,
    busy,
    trying,
    tryIt,
    accept,
    reject,
  }: { proposal: Proposal; types: TypeMap; busy: boolean; trying: boolean; tryIt: () => void; accept: () => void; reject: () => void } = $props();

  type Trial = {
    status: string | null;
    authoritative: boolean;
    outputs: Record<string, PublishedValue | null> | null;
    before: Record<string, PublishedValue | null> | null;
    failed: { node: string; error: string | null }[] | null;
  };
  const trial = $derived((proposal.trial ?? null) as Trial | null);
  /**
   * What the person compares: the outputs the change alters, beside the last
   * run's; without a last run of this version, the first few plain values.
   */
  const plain = (v: PublishedValue | null) => v?.value == null || typeof v.value !== 'object';
  const changedOutputs = $derived(
    Object.entries(trial?.outputs ?? {}).filter(([id, now]) => (trial?.before ? JSON.stringify(now?.value ?? null) !== JSON.stringify(trial.before[id]?.value ?? null) : plain(now))),
  );
  const shownOutputs = $derived(changedOutputs.slice(0, 8));
  const hiddenOutputs = $derived(Object.keys(trial?.outputs ?? {}).length - shownOutputs.length);
  const said = { completed: 'Tried on a copy: it ran.', failed: 'Tried on a copy: it failed.', cancelled: 'Tried on a copy: it was stopped.' } as Record<string, string>;

  const found = $derived((proposal.changes ?? null) as DocumentChanges | null);
  const errors = $derived(((proposal.check as { outcome?: { diagnostics?: { severity: string }[] } })?.outcome?.diagnostics ?? []).filter((d) => d.severity === 'error').length);
  const runs = $derived((proposal.check as { outcome?: { executable?: boolean } })?.outcome?.executable === true);
  const verb = { added: 'added', removed: 'removed', changed: '' };
  const state = {
    proposed: '',
    accepted: 'Accepted: applied as one change you can undo.',
    rejected: 'Rejected: nothing changed.',
    stale: 'The workflow changed since: not applied. Ask again for a proposal on the current version.',
  };
</script>

<section class="ov-float my-1 flex flex-col gap-1.5 px-3 py-2 text-xs" aria-label="Proposed change" data-testid="assistant-proposal" data-status={proposal.status}>
  <div class="flex items-baseline gap-2">
    <span class="ov-heading">Proposed change</span>
    <span class="text-2xs text-muted-foreground">{found ? `${found.changes.length} ${found.changes.length === 1 ? 'change' : 'changes'}` : ''}</span>
  </div>
  <p class="ov-text">{proposal.summary}</p>
  {#if found}
    <ul class="flex flex-col gap-1" data-testid="assistant-proposal-changes">
      {#each found.changes as change (`${change.function ?? ''}/${change.part}/${change.id}/${change.port ?? ''}`)}
        <li class="min-w-0">
          <span class="block truncate font-mono text-xs">{change.port ? `${change.id}.${change.port}` : change.id}</span>
          <span class="block text-2xs text-muted-foreground">{partName(change.part)} {verb[change.kind]}</span>
          {#each sides(change) as side (side.name)}
            <span class="ov-text block text-2xs break-words">{#if side.name}<span class="text-muted-foreground">{side.name}</span>{' '}{/if}<span class="text-muted-foreground line-through">{side.before}</span> <span aria-label="now">{side.after}</span></span>
          {/each}
        </li>
      {/each}
    </ul>
    <p class="text-2xs text-muted-foreground">
      {#if found.same_meaning}Nothing a run depends on.{:else}May change {found.impact.nodes.length} {found.impact.nodes.length === 1 ? 'node' : 'nodes'}{found.impact.outputs.length ? ` and ${found.impact.outputs.join(', ')}` : ''}. Only a run shows it.{/if}
    </p>
  {/if}
  <p class="text-2xs {runs ? 'text-muted-foreground' : 'text-warning'}" data-testid="assistant-proposal-check">
    {runs ? 'Checked on a copy: the result would run.' : `Checked on a copy: the result would not run (${errors} ${errors === 1 ? 'error' : 'errors'}).`}
  </p>
  {#if trial}
    <div class="flex flex-col gap-0.5" data-testid="assistant-proposal-trial">
      <p class="text-2xs {trial.status === 'completed' ? 'text-muted-foreground' : 'text-warning'}">{said[trial.status ?? ''] ?? 'Tried on a copy.'}{trial.before ? '' : ' The last run is of another version: nothing to compare with.'}</p>
      {#each shownOutputs as [id, now] (id)}
        {@const was = trial.before?.[id] ?? null}
        <span class="flex min-w-0 flex-wrap items-baseline gap-1 text-2xs" data-testid="assistant-trial-output">
          <span class="font-mono">{id}</span>
          {#if was?.value != null}<span class="ov-value text-muted-foreground line-through"><ValueView value={was.value} {types} /></span>{/if}
          {#if now?.value != null}<span class="ov-value" aria-label="with the change"><ValueView value={now.value} {types} /></span>{:else}<span class="text-warning">no valid value</span>{/if}
          {#if now?.unit}<span class="text-muted-foreground">{now.unit}</span>{/if}
        </span>
      {/each}
      {#if hiddenOutputs > 0}<span class="text-2xs text-muted-foreground" data-testid="assistant-trial-rest">{trial.before ? `${hiddenOutputs} other ${hiddenOutputs === 1 ? 'output' : 'outputs'} unchanged` : `and ${hiddenOutputs} more ${hiddenOutputs === 1 ? 'output' : 'outputs'}`}</span>{/if}
      {#each trial.failed ?? [] as f (f.node)}<span class="text-2xs text-warning">{f.node}: {f.error ?? 'failed'}</span>{/each}
    </div>
  {/if}
  {#if proposal.status === 'proposed'}
    <div class="flex gap-1.5">
      <Button size="xs" disabled={busy} onclick={accept} data-testid="assistant-accept">Accept</Button>
      <Button size="xs" variant="outline" disabled={busy} onclick={reject} data-testid="assistant-reject">Reject</Button>
      {#if runs}<Button size="xs" variant="ghost" disabled={busy} onclick={tryIt} title="Run the workflow with this change on a copy; the workflow stays as it is" data-testid="assistant-try">{trying ? 'Trying…' : trial ? 'Try again' : 'Try it'}</Button>{/if}
    </div>
  {:else}
    <p class="text-2xs text-muted-foreground" role="status">{state[proposal.status]}</p>
  {/if}
</section>
