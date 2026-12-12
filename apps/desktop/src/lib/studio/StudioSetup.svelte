<script lang="ts">
  // What is looked for, how, with which camera set-up, and how the
  // calibration is computed and judged.
  import { Button } from '$lib/components/ui/button';
  import type { MethodChoice } from '$lib/bindings/MethodChoice';
  import type { SetupView } from '$lib/bindings/SetupView';
  import ResourceSummaryView from '$lib/panels/ResourceSummaryView.svelte';
  import type { StudioModel } from '$lib/state/studio.svelte';
  import type { TypeMap } from '$lib/types';
  import MethodForm from './MethodForm.svelte';

  let { studio, types }: { studio: StudioModel; types: TypeMap } = $props();
  const view = $derived(studio.view);
  const targets = $derived(studio.methodsOf('target'));
  let draft = $state.raw<MethodChoice | null>(null);
  const making = $derived(draft ?? { node: targets[0]?.node ?? '', inputs: {}, files: {} });
  const missing = $derived(
    targets
      .find((m) => m.node === making.node)
      ?.inputs.filter((i) => i.definition.default === null && !(i.definition.id in making.inputs))
      .filter((i) => typeof i.definition.type === 'string' || !('type' in i.definition.type) || i.definition.type.type !== 'core.optional')
      .map((i) => i.definition.display_name) ?? [],
  );
  let describing = $state(false);
  const pickFile = (suffix: string) => studio.pickFile(suffix);

  const setup: { id: Exclude<keyof SetupView, 'binning' | 'working_distance'>; title: string }[] = [
    { id: 'camera', title: 'Camera' },
    { id: 'lens', title: 'Lens' },
    { id: 'focus', title: 'Focus' },
    { id: 'aperture', title: 'Aperture' },
    { id: 'focal_setting', title: 'Focal length set' },
    { id: 'orientation', title: 'Orientation' },
    { id: 'notes', title: 'Notes' },
  ];
  function setSetup(changes: Partial<SetupView>): void {
    if (view) void studio.edit({ type: 'set_setup', setup: { ...view.setup, ...changes } });
  }
  async function make(): Promise<void> {
    if (await studio.edit({ type: 'make_target', method: making })) describing = false;
  }
</script>

{#if view}
  <div class="ov-section">1 · Target</div>
  <div class="flex flex-col gap-2 p-2" data-testid="studio-target">
    {#if view.target}
      <div class="flex flex-wrap gap-x-3">
        <span class="font-semibold">{view.target.reference}</span>
        <span>{view.target.kind}</span>
        <span data-testid="studio-target-features">{view.target.features} features</span>
      </div>
      <details><summary class="text-muted-foreground">Details</summary><ResourceSummaryView summary={view.target.summary} testid="studio-target-summary" /></details>
    {/if}
    <div class="flex flex-wrap gap-1">
      <Button variant="outline" size="xs" onclick={() => studio.loadTarget()} data-testid="studio-load-target">Load a target…</Button>
      <Button variant="outline" size="xs" aria-expanded={describing} onclick={() => (describing = !describing)} data-testid="studio-describe-target">{view.target ? 'Describe another' : 'Describe it'}</Button>
      <Button variant="outline" size="xs" disabled={!view.target} onclick={() => studio.saveTarget()} data-testid="studio-save-target">Save the target…</Button>
    </div>
    {#if describing}
      <MethodForm methods={targets} choice={making} {types} {pickFile} testid="studio-make-target" onchange={(c) => (draft = c)} />
      <p class="text-muted-foreground">Enter the sizes you measured on the printed or bought target: every physical result rests on them.</p>
      <Button class="self-start" size="xs" disabled={missing.length > 0} title={missing.length > 0 ? `still needed: ${missing.join(', ')}` : ''} onclick={make} data-testid="studio-make-target-apply">Use this target</Button>
    {/if}
  </div>

  <div class="ov-section">2 · Detection</div>
  <div class="p-2">
    <MethodForm methods={studio.methodsOf('detector')} choice={view.detector} {types} {pickFile} testid="studio-detector" onchange={(method) => studio.edit({ type: 'set_detector', method })} />
    <Button class="mt-2" variant="outline" size="xs" disabled={view.views.length === 0 || studio.busy !== null} onclick={() => studio.run('Looking for the target', { type: 'detect', views: [] })} data-testid="studio-detect-all">Look again in every picture</Button>
  </div>

  <div class="ov-section">3 · Calibration method</div>
  <div class="p-2">
    <MethodForm methods={studio.methodsOf('estimator')} choice={view.estimator} {types} {pickFile} testid="studio-estimator" onchange={(method) => studio.edit({ type: 'set_estimator', method })} />
  </div>

  <div class="ov-section">4 · Validation</div>
  <div class="p-2">
    <p class="mb-1 text-muted-foreground">Judges the calibration with the pictures kept apart.</p>
    <MethodForm methods={studio.methodsOf('validator')} choice={view.validator} {types} {pickFile} testid="studio-validator" onchange={(method) => studio.edit({ type: 'set_validator', method })} />
  </div>

  <div class="ov-section">Camera and lens as they were set</div>
  <div class="grid grid-cols-[7rem_1fr] items-center gap-1 p-2" data-testid="studio-setup">
    {#each setup as field (field.id)}
      <label class="contents"><span class="text-muted-foreground">{field.title}</span><input class="ov-select w-full" value={view.setup[field.id]} onchange={(e) => setSetup({ [field.id]: e.currentTarget.value })} /></label>
    {/each}
    <label class="contents"><span class="text-muted-foreground" title="0: unknown">Binning</span><input class="ov-select w-full" type="number" min="0" value={view.setup.binning} onchange={(e) => setSetup({ binning: Number(e.currentTarget.value) })} /></label>
    <label class="contents"
      ><span class="text-muted-foreground">Working distance, mm</span><input
        class="ov-select w-full"
        type="number"
        min="0"
        value={view.setup.working_distance ?? ''}
        onchange={(e) => setSetup({ working_distance: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })}
      /></label
    >
  </div>
{/if}
