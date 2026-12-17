<script lang="ts">
  // Calibration files: those the workflow reads and those opened here,
  // with their state, comparison, check against a picture, approval and
  // withdrawal, and use in the workflow at exactly this version. Reading
  // and checking are the resource manager's (ADR 0042, ADR 0057).
  import { Select } from '$lib/components/ui/select';
  import { untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import More from '$lib/data/More.svelte';
  import { titled } from '$lib/data/show';
  import { fileName } from '$lib/format';
  import ResourceSummaryView from '$lib/panels/ResourceSummaryView.svelte';
  import type { StudioModel } from '$lib/state/studio.svelte';

  let { studio }: { studio: StudioModel } = $props();
  let first = $state('');
  let second = $state('');
  let open = $state<string | null>(null);
  let note = $state('');
  const TONE: Record<string, string> = { validated: 'text-success', approved: 'text-success', invalidated: 'text-destructive', recalibration_recommended: 'text-warning' };
  const readable = $derived(studio.files.filter((f) => f.info && !f.error));
  $effect(() => void untrack(() => studio.refreshFiles()));
</script>

<div class="flex items-center gap-1 p-2">
  <Button variant="outline" size="xs" onclick={() => studio.addFile()} data-testid="studio-files-open">Open calibration…</Button>
  <Button variant="ghost" size="xs" onclick={() => studio.refreshFiles()} data-testid="studio-files-refresh">Refresh</Button>
</div>
<ul data-testid="studio-files">
  {#each studio.files as f (f.path)}
    {@const name = fileName(f.path)}
    <li class="mx-2 mb-2 ov-part" data-testid="studio-file-{name}">
      <div class="flex items-baseline gap-2">
        <span class="min-w-0 flex-1 truncate font-medium" title={f.path}>{f.info?.summary.name ?? name}</span>
        {#if f.error}<span class="text-destructive" title={f.error}>Not usable</span>
        {:else}<span class={TONE[f.info?.summary.details.status ?? ''] ?? 'text-muted-foreground'} data-testid="studio-file-{name}-status">{titled(f.info?.summary.details.status ?? '')}</span>{/if}
        <More testid="studio-file-{name}-more" label="More actions for {name}">
          <button disabled={!f.info} onclick={() => studio.checkImage(f.path)} data-testid="studio-file-{name}-check-image">Check against an image…</button>
          <button onclick={() => studio.forget(f.path)}>Remove from this list</button>
        </More>
      </div>
      <div class="truncate text-muted-foreground" title={f.path}>{f.path}</div>
      {#if f.error}<div class="text-destructive">{f.error}</div>{/if}
      {#if f.check}
        <div class={f.check.reasons.length > 0 ? 'text-destructive' : 'text-success'} data-testid="studio-file-{name}-check">
          {fileName(f.check.image)}: {f.check.reasons.length > 0 ? f.check.reasons.join('; ') : 'Compatible with this image'}
        </div>
      {/if}
      <div class="flex flex-wrap gap-1 pt-1">
        <Button variant="outline" size="xs" disabled={!f.info} onclick={() => studio.useInWorkflow(f.path)} data-testid="studio-file-{name}-use">Use in workflow</Button>
        <Button variant="ghost" size="xs" disabled={!f.info} aria-expanded={open === f.path} onclick={() => {
            open = open === f.path ? null : f.path;
            note = '';
          }} data-testid="studio-file-{name}-details">{open === f.path ? 'Hide details' : 'Approval and details'}</Button>
      </div>
      {#if open === f.path && f.info}
        <div class="mt-2 border-t pt-2">
          <div class="mb-2 flex flex-wrap items-center gap-1">
            <input class="ov-field min-w-32 flex-1" placeholder="Reason and reviewer" aria-label="Reason for the status change" bind:value={note} data-testid="studio-mark-note" />
            <Button variant="outline" size="xs" onclick={() => studio.mark(f.path, 'approved', note)} data-testid="studio-mark-approved">Approve</Button>
            <Button variant="outline" size="xs" onclick={() => studio.mark(f.path, 'recalibration_recommended', note)}>Mark for recalibration</Button>
            <Button variant="destructive" size="xs" disabled={note.trim() === ''} title={note.trim() === '' ? 'Enter a reason first. Workflows can no longer load a withdrawn calibration.' : 'Workflows can no longer load this calibration'} onclick={() => studio.mark(f.path, 'invalidated', note)} data-testid="studio-mark-invalidated">Withdraw</Button>
          </div>
          <ResourceSummaryView summary={f.info.summary} testid="studio-file-summary" />
        </div>
      {/if}
    </li>
  {:else}
    <li class="px-2 text-muted-foreground">The workflow does not load a calibration file.</li>
  {/each}
</ul>
{#if readable.length >= 2}
  <div class="ov-section mt-2">Compare calibrations</div>
  <div class="flex flex-wrap items-center gap-1 p-2">
    <Select class="min-w-0 flex-1" aria-label="First calibration" bind:value={first} data-testid="studio-compare-first"><option value="">Select…</option>{#each readable as f (f.path)}<option value={f.path}>{fileName(f.path)}</option>{/each}</Select>
    <Select class="min-w-0 flex-1" aria-label="Second calibration" bind:value={second} data-testid="studio-compare-second"><option value="">Select…</option>{#each readable as f (f.path)}<option value={f.path}>{fileName(f.path)}</option>{/each}</Select>
    <Button variant="outline" size="xs" disabled={!first || !second} onclick={() => studio.compare(first, second)} data-testid="studio-compare">Compare</Button>
  </div>
  {#if studio.comparison}
    {@const c = studio.comparison}
    <div class="flex flex-col gap-1 p-2 pt-0" data-testid="studio-comparison">
      {#if c.plane_rms !== null}
        <div>The two calibrations place the same {c.positions} image positions {c.plane_rms.toPrecision(3)} {c.unit} apart (RMS), {c.plane_max?.toPrecision(3)} {c.unit} at most.</div>
      {:else}<div class="text-warning">No common plane or region to compare.</div>{/if}
      {#if c.differences.length > 0}<ul class="list-disc pl-4 text-warning">{#each c.differences as d (d)}<li>{d}</li>{/each}</ul>{/if}
      {#if c.parameters.length > 0}
        <table class="border-collapse">
          <thead><tr class="border-b text-left text-muted-foreground"><th class="pr-2 font-normal">Parameter</th><th class="pr-2 font-normal">First</th><th class="pr-2 font-normal">Second</th><th class="font-normal" title="The difference in combined standard deviations">Deviation</th></tr></thead>
          <tbody class="font-mono">
            {#each c.parameters as p (p.name)}<tr class="border-b"><td class="pr-2 font-sans">{p.name}</td><td class="pr-2">{p.first.toPrecision(7)}</td><td class="pr-2">{p.second.toPrecision(7)}</td><td>{p.deviations === null ? '—' : `${p.deviations.toFixed(1)} σ`}</td></tr>{/each}
          </tbody>
        </table>
      {/if}
    </div>
  {/if}
{/if}
