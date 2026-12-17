<script lang="ts">
  // The views of the project: what was found in each, how well it fits,
  // whether it takes part and whether it only judges.
  import { Button } from '$lib/components/ui/button';
  import type { StudioModel } from '$lib/state/studio.svelte';

  let { studio }: { studio: StudioModel } = $props();
  const view = $derived(studio.view);
  const current = $derived(studio.current);
  const groups = $derived([
    { title: 'Calibration images', validation: false, views: view?.views.filter((v) => !v.validation) ?? [] },
    { title: 'Validation images', validation: true, views: view?.views.filter((v) => v.validation) ?? [] },
  ]);
  const ready = $derived(view?.target != null && studio.busy === null);
  const worst = $derived(Math.max(1e-9, ...(view?.views.map((v) => v.rms ?? 0) ?? [])));
  const selectedExcluded = $derived(current !== null && studio.feature !== null && current.excluded.includes(studio.feature));
  const selectedCorrected = $derived(current !== null && studio.feature !== null && current.corrected.includes(studio.feature));
  let reason = $state('');
</script>

<div class="flex h-full min-h-0 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto">
    {#each groups as group (group.validation)}
      <div class="ov-section flex items-center">
        <span class="flex-1">{group.title}</span>
        <button
          class="shrink-0 hover:text-foreground disabled:opacity-40"
          aria-label="Add {group.validation ? 'validation' : 'calibration'} images"
          disabled={!ready}
          onclick={() => studio.addViews(group.validation)}
          data-testid={group.validation ? 'studio-add-validation' : 'studio-add-views'}>Add…</button
        >
      </div>
      <ul class="flex flex-col gap-0.5">
        {#each group.views as v (v.name)}
          <li class="mx-1.5 rounded-lg {studio.selected === v.name ? 'bg-chosen' : 'hover:bg-accent'}" class:opacity-50={!v.included} data-testid="studio-view-{v.name}">
            <button class="block w-full px-2 py-1 text-left" onclick={() => studio.select(v.name)} title={v.image}>
              <div class="flex items-center gap-1">
                <span class="min-w-0 flex-1 truncate font-medium">{v.name}</span>
                <span class="font-mono {v.detected ? '' : 'text-destructive'}" data-testid="studio-view-{v.name}-status">
                  {v.detected ? `${v.features.length - v.excluded.length} of ${view?.target?.features ?? '?'}` : v.status}
                </span>
              </div>
              {#if v.rms !== null}
                <div class="flex items-center gap-1" title="RMS and maximum error of the last calibration">
                  <div class="h-1 flex-1 rounded-full bg-field"><div class="h-1 rounded-full bg-primary" style:width="{(100 * v.rms) / worst}%"></div></div>
                  <span class="font-mono text-muted-foreground">{v.rms.toFixed(3)} px, max {v.max?.toFixed(3)}</span>
                </div>
              {/if}
              {#if !v.included}<div class="text-warning">excluded{v.reason ? `: ${v.reason}` : ''}</div>{/if}
              {#if v.duplicate_of}<div class="text-warning">duplicate of {v.duplicate_of}</div>{/if}
            </button>
          </li>
        {:else}
          <li class="px-2 py-1 text-muted-foreground">
            {group.validation ? 'None. The calibration will not be validated.' : 'None yet.'}
          </li>
        {/each}
      </ul>
    {/each}
  </div>
  {#if current}
    <div class="shrink-0 border-t p-2" data-testid="studio-view-actions">
      <div class="mb-1 flex flex-wrap gap-x-3 text-muted-foreground">
        <span class="font-medium text-foreground">{current.name}</span>
        <span>{current.width} × {current.height}</span>
        {#if current.sharpness !== null}<span title="Edge width, where the detector provides it">sharpness {current.sharpness.toFixed(2)}</span>{/if}
        {#if current.contrast !== null}<span>contrast {current.contrast.toFixed(2)}</span>{/if}
      </div>
      <input class="ov-field mb-1 w-full" placeholder="Reason (recorded with the change)" aria-label="Reason" bind:value={reason} />
      <div class="flex flex-wrap gap-1">
        <Button variant="outline" size="xs" disabled={!ready} onclick={() => studio.run('Detecting the target', { type: 'detect', views: [current.name] })} data-testid="studio-detect">Detect again</Button>
        <Button variant="outline" size="xs" disabled={!ready} onclick={() => studio.edit({ type: 'use_view', view: current.name, used: !current.included, reason })} data-testid="studio-use-view">{current.included ? 'Exclude' : 'Use'}</Button>
        <Button variant="outline" size="xs" disabled={!ready} onclick={() => studio.edit({ type: 'set_role', views: [current.name], validation: !current.validation })} data-testid="studio-role">{current.validation ? 'Use for fit' : 'Use for validation'}</Button>
        <Button variant="outline" size="xs" disabled={!ready} onclick={() => studio.edit({ type: 'remove_views', views: [current.name] })} data-testid="studio-remove-view">Remove</Button>
      </div>
      {#if studio.feature !== null}
        <div class="mt-1 flex flex-wrap items-center gap-1" data-testid="studio-feature">
          <span class="font-medium">feature {studio.feature}</span>
          {#if selectedExcluded}
            <Button variant="outline" size="xs" onclick={() => studio.edit({ type: 'include_features', view: current.name, features: [studio.feature!] })} data-testid="studio-include-feature">Include</Button>
          {:else}
            <Button variant="outline" size="xs" onclick={() => studio.edit({ type: 'exclude_features', view: current.name, features: [studio.feature!], reason })} data-testid="studio-exclude-feature">Exclude</Button>
          {/if}
          {#if selectedCorrected}
            <Button variant="outline" size="xs" onclick={() => studio.edit({ type: 'restore_feature', view: current.name, feature: studio.feature! })} data-testid="studio-restore-feature">As detected</Button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>
