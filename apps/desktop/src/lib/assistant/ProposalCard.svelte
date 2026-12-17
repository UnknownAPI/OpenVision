<script lang="ts">
  // A change the assistant proposes: what it says it does, what it would
  // change (each change with its two sides, as when two versions are
  // compared), whether the result would run; Accept applies it as one undo
  // step, Reject leaves the workflow as it is.
  import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
  import type { Proposal } from '$lib/bindings/assistant/Proposal';
  import { partName, sides } from '$lib/changes';
  import { Button } from '$lib/components/ui/button';

  let { proposal, busy, accept, reject }: { proposal: Proposal; busy: boolean; accept: () => void; reject: () => void } = $props();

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
    <span class="font-semibold">Proposed change</span>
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
  {#if proposal.status === 'proposed'}
    <div class="flex gap-1.5">
      <Button size="xs" disabled={busy} onclick={accept} data-testid="assistant-accept">Accept</Button>
      <Button size="xs" variant="outline" disabled={busy} onclick={reject} data-testid="assistant-reject">Reject</Button>
    </div>
  {:else}
    <p class="text-2xs text-muted-foreground" role="status">{state[proposal.status]}</p>
  {/if}
</section>
