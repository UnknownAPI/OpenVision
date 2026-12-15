<script lang="ts">
  // From a target to a calibration, step by step: each says what there is now
  // and opens for what can be set. The next one is open by itself; nothing is
  // hidden that speaks against the result.
  import { NumberField } from '$lib/components/ui/number';
  import Check from '@lucide/svelte/icons/check';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import { Button } from '$lib/components/ui/button';
  import type { MethodChoice } from '$lib/bindings/MethodChoice';
  import type { SetupView } from '$lib/bindings/SetupView';
  import ResourceSummaryView from '$lib/panels/ResourceSummaryView.svelte';
  import type { StudioModel } from '$lib/state/studio.svelte';
  import type { TypeMap } from '$lib/types';
  import MethodForm from './MethodForm.svelte';
  import { Input } from '$lib/components/ui/input';
  import SettingRow from '$lib/properties/SettingRow.svelte';
  import { nextOf, stepsOf, type StepId } from './steps';

  let { studio, types, estimate, results }: { studio: StudioModel; types: TypeMap; estimate: () => void; results: () => void } = $props();
  const view = $derived(studio.view);
  const steps = $derived(view ? stepsOf(view) : []);
  const next = $derived(view ? nextOf(view) : null);
  // What was opened or closed by hand stays so.
  let folds = $state<Partial<Record<StepId, boolean>>>({});
  const opened = (id: StepId) => folds[id] ?? (id === 'target' && next === 'target');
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
    { id: 'focal_setting', title: 'Focal length' },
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

{#snippet head(id: StepId)}
  {@const step = steps.find((x) => x.id === id)!}
  <summary class="flex items-center gap-2" onclick={(e) => { e.preventDefault(); folds[id] = !opened(id); }} data-testid="studio-step-{id}" data-state={step.state}>
    <span class="flex size-4.5 shrink-0 items-center justify-center rounded-full text-[11px] {step.state === 'done' ? 'bg-success/15 text-success' : step.state === 'doubt' ? 'bg-warning/15 text-warning' : 'bg-field text-muted-foreground'}">
      {#if step.state === 'done'}<Check class="size-3" aria-label="done" />{:else if step.state === 'doubt'}<TriangleAlert class="size-3" aria-label="Review" />{:else}{steps.indexOf(step) + 1}{/if}
    </span>
    <span class="shrink-0 font-semibold">{step.title}</span>
    <span class="ml-auto min-w-0 truncate {step.state === 'doubt' ? 'text-warning' : 'text-muted-foreground'}" title={step.now}>{step.now}</span>
  </summary>
{/snippet}

{#if view}
  <div class="flex flex-col gap-2 px-2 pb-3">
    <div class="flex min-h-12 flex-col items-start gap-1.5 px-1 py-1" data-testid="studio-next" data-next={next ?? 'results'}>
      {#if next === 'target'}<p>Define the calibration target: load a target file or enter its type and measured dimensions.</p>
      {:else if next === 'pictures'}
        <p>{view.views.length > 0 ? 'The target was not detected in any image. ' : ''}Add images of the target, placed where the parts will be and distributed over the field of view.</p>
        <Button size="xs" disabled={studio.busy !== null} onclick={() => studio.addViews(false)}>Add images…</Button>
      {:else if next === 'apart'}
        <p>Reserve images for validation. They are not used for the fit.</p>
        <span class="flex gap-1"><Button size="xs" disabled={studio.busy !== null} onclick={() => studio.addViews(true)}>Add validation images…</Button><Button size="xs" variant="ghost" disabled={studio.busy !== null} onclick={estimate}>Calibrate without validation</Button></span>
      {:else if next === 'compute'}
        <p>{view.fit ? 'Inputs have changed since the calibration.' : 'Ready to calibrate.'}</p>
        <Button size="xs" disabled={studio.busy !== null} onclick={estimate}>{view.fit ? 'Calibrate again' : 'Calibrate'}</Button>
      {:else}
        <p>Calibration complete. Review its quality before saving and using it.</p>
        <Button size="xs" variant="outline" onclick={results}>Show results</Button>
      {/if}
    </div>
    <details class="ov-part" open={opened('target')}>
      {@render head('target')}
      <div class="mt-2 flex flex-col gap-2" data-testid="studio-target">
        {#if view.target}
          <div class="flex flex-wrap gap-x-3">
            <span class="font-semibold">{view.target.reference}</span>
            <span>{view.target.kind}</span>
            <span>{view.target.features} features</span>
          </div>
          <details><summary class="text-muted-foreground">Details</summary><ResourceSummaryView summary={view.target.summary} testid="studio-target-summary" /></details>
        {/if}
        <div class="flex flex-wrap gap-1">
          <Button variant="outline" size="xs" onclick={() => studio.loadTarget()} data-testid="studio-load-target">Load target…</Button>
          <Button variant="outline" size="xs" aria-expanded={describing} onclick={() => (describing = !describing)} data-testid="studio-describe-target">{view.target ? 'Define another' : 'Define target'}</Button>
          <Button variant="outline" size="xs" disabled={!view.target} onclick={() => studio.saveTarget()} data-testid="studio-save-target">Save target…</Button>
        </div>
        {#if describing}
          <MethodForm methods={targets} choice={making} {types} {pickFile} testid="studio-make-target" onchange={(c) => (draft = c)} />
          <p class="text-muted-foreground">Enter the dimensions measured on the physical target. All physical results depend on them.</p>
          <Button class="self-start" size="xs" disabled={missing.length > 0} title={missing.length > 0 ? `Missing: ${missing.join(', ')}` : ''} onclick={make} data-testid="studio-make-target-apply">Use this target</Button>
        {/if}
      </div>
    </details>
    <details class="ov-part" open={opened('pictures')}>
      {@render head('pictures')}
      <p class="mt-2 text-muted-foreground">Detection settings</p>
      <div class="mt-1">
        <MethodForm methods={studio.methodsOf('detector')} choice={view.detector} {types} {pickFile} testid="studio-detector" onchange={(method) => studio.edit({ type: 'set_detector', method })} />
        <Button class="mt-2" variant="outline" size="xs" disabled={view.views.length === 0 || studio.busy !== null} onclick={() => studio.run('Detecting the target', { type: 'detect', views: [] })} data-testid="studio-detect-all">Detect in all images</Button>
      </div>
    </details>
    <details class="ov-part" open={opened('compute')}>
      {@render head('compute')}
      <div class="mt-2">
        <MethodForm methods={studio.methodsOf('estimator')} choice={view.estimator} {types} {pickFile} testid="studio-estimator" onchange={(method) => studio.edit({ type: 'set_estimator', method })} />
      </div>
    </details>
    <details class="ov-part" open={opened('judge')}>
      {@render head('judge')}
      <div class="mt-2">
        <p class="mb-1 text-muted-foreground">Evaluates the calibration on the validation images.</p>
        <MethodForm methods={studio.methodsOf('validator')} choice={view.validator} {types} {pickFile} testid="studio-validator" onchange={(method) => studio.edit({ type: 'set_validator', method })} />
      </div>
    </details>
    <details class="ov-part">
      <summary class="flex items-center gap-2"><span class="font-semibold">Camera and lens settings</span><span class="ml-auto truncate text-muted-foreground">{[view.setup.camera, view.setup.lens].filter(Boolean).join(', ') || 'Not recorded'}</span></summary>
      <div class="flex flex-col gap-0.5 pt-2" data-testid="studio-setup">
        {#each setup as field (field.id)}
          <SettingRow name={field.title} source={view.setup[field.id] ? 'set' : 'unset'} testid="studio-setup-{field.id}">
            <Input class="h-6 w-full" aria-label={field.title} placeholder="Not recorded" value={view.setup[field.id]} onchange={(e) => setSetup({ [field.id]: e.currentTarget.value })} />
          </SettingRow>
        {/each}
        <SettingRow name="Binning" description="Pixels combined by the sensor; 0: not recorded" source={view.setup.binning ? 'set' : 'unset'} testid="studio-setup-binning">
          <NumberField class="w-full" min={0} whole value={view.setup.binning} label="Binning" onchange={(n) => setSetup({ binning: n })} />
        </SettingRow>
        <SettingRow name="Working distance" source={view.setup.working_distance != null ? 'set' : 'unset'} testid="studio-setup-working-distance">
          <NumberField class="w-full" min={0} value={view.setup.working_distance} unit="mm" optional placeholder="Not recorded" label="Working distance" onchange={(n) => setSetup({ working_distance: n })} />
        </SettingRow>
      </div>
    </details>
  </div>
{/if}
