<script lang="ts">
  // Writes an experiment down: which data, which architecture, with what
  // values. What can be set comes from the architecture's description, and
  // the service checks it before anything runs.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Condition } from '$lib/bindings/data/Condition';
  import type { DataChoice } from '$lib/bindings/data/DataChoice';
  import type { Query } from '$lib/bindings/data/Query';
  import type { Definition } from '$lib/bindings/training/Definition';
  import type { Fit } from '$lib/bindings/training/Fit';
  import type { TrainingBudget } from '$lib/bindings/training/TrainingBudget';
  import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import Empty from '$lib/data/Empty.svelte';
  import Facts from '$lib/data/Facts.svelte';
  import Parameters from '$lib/data/Parameters.svelte';
  import { titled, withValue, words } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';
  import TrainVariations from './TrainVariations.svelte';

  let { data }: { data: DataModel } = $props();
  const train = $derived(data.train);
  const overview = $derived(data.overview!);
  const d = $derived(train.definition);
  const a = $derived(train.architecture);
  const fit = $derived(train.fits.find((f) => f.task === d?.data.task));
  const environment = $derived(d ? (train.environments[d.backend] ?? null) : null);
  const partitions = $derived(overview.versions.find((v) => v.id === train.version) ? overview.header.partitions : []);
  const learned = $derived(Object.keys(fit?.classes ?? {}).sort());
  const defaults = $derived(Object.fromEntries((a?.parameters ?? []).map((p) => [p.id, p.default])));

  $effect(() => {
    const newest = overview.versions.at(-1)?.id;
    if (train.version === null && newest !== undefined) void train.begin(newest);
  });

  const about = (part: Partial<DataChoice>) => d && train.change({ data: { ...d.data, ...part } });
  /** The partition a query is, `''` for every sample, or `null` for something else. */
  function partition(q: Query | undefined): string | null {
    if (!q?.condition) return '';
    return q.condition.is === 'partition' ? (q.condition.partition ?? null) : null;
  }
  /** Something else, in words: several partitions by their names. */
  function several(q: Query | undefined): string {
    const c = q?.condition;
    const names = c?.is === 'any' ? c.of.map((x) => partition({ condition: x })) : [];
    return names.length > 0 && names.every((n) => n) ? names.join(' and ') : 'a filter of its own';
  }
  const within = (p: string): Query => (p ? { condition: { is: 'partition', partition: p } satisfies Condition } : {});
  const whole = (text: string): number | undefined => (text.trim() !== '' && Number(text) > 0 ? Math.round(Number(text)) : undefined);
  function picture(part: Partial<NonNullable<Definition['picture']>>): void {
    const next = { ...d?.picture, ...part };
    train.change({ picture: JSON.parse(JSON.stringify(next)) as typeof next });
  }
  function budget(part: Partial<TrainingBudget>): void {
    const next = { ...d?.budget, ...part };
    train.change({ budget: JSON.parse(JSON.stringify(next)) as typeof next });
  }
  function preset(id: string): void {
    const p = a?.presets.find((x) => x.id === id);
    if (!p) return;
    train.change({ parameters: { ...d?.parameters, ...p.parameters } as Definition['parameters'], ...(p.initialization ? { initialization: { id: p.initialization } } : {}) });
  }
  async function weights(): Promise<void> {
    const file = await data.api.pickFile('Initial weights', []);
    if (file !== null && d) train.change({ initialization: { id: d.initialization?.id ?? a?.initializations[0]?.id ?? '', file } });
  }
  function rename(from: string, to: string): void {
    const { [from]: _, ...rest } = d?.data.classes ?? {};
    about({ classes: (to === from ? rest : { ...rest, [from]: to || null }) as DataChoice['classes'] });
  }
  const start = $derived(a?.initializations.find((i) => i.id === (d?.initialization?.id ?? a?.initializations[0]?.id)));
  const FITS: [Fit, string][] = [
    ['letterbox', 'Letterbox (keep aspect ratio)'],
    ['stretch', 'Stretch'],
    ['height', 'Fit height'],
  ];
  const row = 'flex items-center gap-2';
  const remapped = $derived(Object.keys(d?.data.classes ?? {}).length);
  const filters = $derived(
    [d?.data.trust?.reviewed_only && 'reviewed only', d?.data.trust?.without_difficult && 'no ambiguous', d?.data.trust?.weak && 'with unreviewed proposals'].filter(Boolean).join(', '),
  );
  const tuned = $derived(Object.entries(d?.parameters ?? {}).filter(([id, v]) => JSON.stringify(v) !== JSON.stringify(defaults[id])).length);
</script>

<form
  class="flex max-w-3xl flex-col gap-3"
  onsubmit={(e) => {
    e.preventDefault();
    void train.create(true);
  }}
  data-testid="train-form"
>
  {#if overview.versions.length === 0}
    <Empty title="No frozen version yet" action="Freeze a version…" onact={() => (data.freezing = true)} testid="train-no-version">
      Training requires a frozen version, so the training data remains traceable. Samples are taken from a training partition.
    </Empty>
  {:else}
    {#if train.original}<p data-testid="train-original">Copy of {train.original.id}. Differences are recorded.</p>{/if}
    <div class="flex flex-col gap-1">
      <div class="ov-row">
        <span>Dataset version</span>
        <Select value={train.version ?? ''} aria-label="Dataset version" onchange={(e) => train.begin(e.currentTarget.value)} data-testid="train-version">
          {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id}>{v.id} · {v.message || v.created.slice(0, 10)}</option>{/each}
        </Select>
      </div>
      {#if d}
      <div class="ov-row">
        <span>Task</span>
        <Select value={d?.data.task ?? ''} aria-label="Task" onchange={(e) => e.currentTarget.value && train.outline(e.currentTarget.value as TrainingTask, null)} data-testid="train-task">
          {#each train.fits as f (f.task)}<option value={f.task} disabled={f.problem !== null} title={f.problem ?? ''}>{titled(f.task)}</option>{/each}
        </Select>
      </div>
      {/if}
      {#if d && fit}
        <div class="ov-row">
          <span>Model architecture</span>
          <Select value={d.architecture} aria-label="Model architecture" onchange={(e) => train.outline(d.data.task, e.currentTarget.value)} data-testid="train-architecture">
            {#each train.backends.flatMap((b) => b.architectures.filter((x) => x.tasks.includes(d.data.task)).map((x) => ({ ...x, by: b }))) as x (x.id)}<option value={x.id}>{x.title} ({x.by.name}{x.by.remote ? ', remote' : ''})</option>{/each}
          </Select>
        </div>
      {/if}
    </div>
    {#if !d}
      <Section title="Select a task" note="What the model learns. The annotations of the version decide which tasks are possible." testid="train-fits">
        {#each [...train.fits].sort((x, y) => Number(x.problem !== null) - Number(y.problem !== null)) as f (f.task)}
          <button type="button" class="flex items-baseline gap-3 rounded-md px-2 py-1.5 text-left enabled:hover:bg-accent disabled:text-muted-foreground" disabled={f.problem !== null} onclick={() => train.outline(f.task, null)} data-testid="train-task-{f.task}">
            <span class="w-44 shrink-0 {f.problem === null ? 'font-medium' : ''}">{titled(f.task)}</span>
            <span class="min-w-0 flex-1 text-muted-foreground">{f.problem ?? `${f.training} training samples, ${f.validation} validation samples`}</span>
          </button>
        {/each}
      </Section>
    {/if}
  {/if}

  {#if d && a}
    <details class="text-muted-foreground">
      <summary data-testid="train-about">About {a.title}</summary>
      <p class="ov-text pt-1">{a.description} Requires {a.needs.join('; ')}. License: {a.licence}.</p>
      {#each a.limitations as l (l)}<p class="ov-text pt-1">{l}</p>{/each}
    </details>
    {#if environment && !environment.environment}
      <p class="ov-text text-destructive" data-testid="train-cannot">Training is not available: {environment.problem} <button type="button" class="underline" onclick={() => train.computer(d.backend)}>Installation</button></p>
    {/if}
    {#if d.resume}
      <p class={row} data-testid="train-resume">Continues from {d.resume.experiment} ({d.resume.checkpoint ?? 'its last checkpoint'}).<Button size="xs" variant="ghost" onclick={() => train.change({ resume: undefined } as unknown as Partial<Definition>)}>Start from scratch</Button></p>
    {/if}
    <div class="flex flex-col gap-1">
      <label class="ov-row"><span>Name</span><input class="ov-field" value={d.name} oninput={(e) => train.change({ name: e.currentTarget.value })} data-testid="train-name" /></label>
      <label class="ov-row"><span>Description</span><input class="ov-field" value={d.description ?? ''} placeholder="Optional: what this experiment tests" oninput={(e) => train.change({ description: e.currentTarget.value })} /></label>
    </div>

    <Section title="Data">
      {#each [['training', 'Training'], ['validation', 'Validation']] as const as [part, title] (part)}
        {@const now = partition(d.data[part])}
        <div class="ov-row" title={part === 'training' ? 'Samples the model is fitted to' : 'Samples the best checkpoint is selected with'}>
          <span>{title}</span>
          <Select value={now ?? '?'} aria-label="{title} partition" onchange={(e) => about({ [part]: part === 'validation' && e.currentTarget.value === '' ? undefined : within(e.currentTarget.value) })} data-testid="train-{part}">
            {#if now === null}<option value="?">{several(d.data[part])}</option>{/if}
            <option value="">{part === 'training' ? 'All samples' : 'None'}</option>
            {#each partitions as p (p.id)}<option value={p.id} disabled={p.locked || p.role === 'test'} title={p.locked ? 'Locked partitions are never used for training' : p.role === 'test' ? 'Test partitions are never used for training' : ''}>{p.name}</option>{/each}
          </Select>
        </div>
      {/each}
      <div class="ov-row">
        <span>Test</span>
        <span class={d.data.test?.length ? '' : 'text-warning'} data-testid="train-kept">{#if d.data.test?.length}{d.data.test.join(', ')} <span class="text-muted-foreground">(never used for training)</span>{:else}None. The model cannot be evaluated independently.{/if}</span>
      </div>
      {#if learned.length > 0}
        <details>
          <summary class="flex items-center gap-2 py-1">Classes<span class="ml-auto text-muted-foreground">{learned.length}{remapped > 0 ? `, ${remapped} modified` : ', all included'}</span></summary>
          <div class="grid gap-1 pt-1 md:grid-cols-2">
            {#each learned as c (c)}
              {@const to = d.data.classes?.[c]}
              <label class={row}><span class="w-40 truncate">{data.className(c)} ({fit?.classes[c]})</span>
                <Select value={to === undefined ? c : (to ?? '')} aria-label="Use of class {data.className(c)}" onchange={(e) => rename(c, e.currentTarget.value)} data-testid="train-class-{c}">
                  <option value={c}>Include</option><option value="">Exclude</option>
                  {#each learned.filter((o) => o !== c) as o (o)}<option value={o}>Learn as {data.className(o)}</option>{/each}
                </Select>
              </label>
            {/each}
          </div>
        </details>
      {/if}
      <details>
        <summary class="flex items-center gap-2 py-1">Label filter<span class="ml-auto text-muted-foreground">{filters || 'None'}</span></summary>
        <div class="mt-1 flex flex-col gap-1">
          <label class={row}><input type="checkbox" checked={d.data.trust?.reviewed_only ?? false} onchange={(e) => about({ trust: { without_difficult: false, ...d.data.trust, reviewed_only: e.currentTarget.checked } })} />Only reviewed samples</label>
          <label class={row}><input type="checkbox" checked={d.data.trust?.without_difficult ?? false} onchange={(e) => about({ trust: { reviewed_only: false, ...d.data.trust, without_difficult: e.currentTarget.checked } })} />Exclude annotations marked ambiguous</label>
          <label class={row}><input
              type="checkbox"
              checked={d.data.trust?.weak !== undefined}
              onchange={(e) => {
                const { weak: _, ...trust } = { reviewed_only: false, without_difficult: false, ...d.data.trust };
                about({ trust: e.currentTarget.checked ? { ...trust, weak: { minimum_score: 0.8, weight: 0.3 } } : trust });
              }}
              data-testid="train-weak"
            />Include unreviewed proposals (training only)</label>
          {#if d.data.trust?.weak}
            {@const weak = d.data.trust.weak}
            <div class="{row} flex-wrap pl-6">Minimum score <NumberField min={0} max={1} class="w-16" value={weak.minimum_score} onchange={(n) => about({ trust: { ...d.data.trust!, weak: { ...weak, minimum_score: n } } })} />, weight <NumberField min={0.01} max={1} class="w-16" value={weak.weight} onchange={(n) => about({ trust: { ...d.data.trust!, weak: { ...weak, weight: n } } })} /> relative to reviewed annotations</div>
          {/if}
        </div>
      </details>
      <TrainVariations {data} value={d.data.augmentation} onchange={(augmentation) => about({ augmentation } as Partial<DataChoice>)} />
    </Section>

    <Section title="Model">
      {#if a.presets.length > 0}
        <div class="ov-row"><span>Preset</span><div class="flex flex-wrap gap-1">{#each a.presets as p (p.id)}<button type="button" class="ov-chip" title="Sets the hyperparameters of this preset" onclick={() => preset(p.id)} data-testid="train-preset-{p.id}">{p.title}</button>{/each}</div></div>
      {/if}
      <div class="ov-row" title="Images are resized to this size">
        <span>Input size</span>
        <div class="flex flex-wrap items-center gap-2">
          <NumberField optional whole min={1} class="w-20" label="Width" value={d.picture?.width ?? null} placeholder={String(a.size.width)} onchange={(n) => picture({ width: n ?? undefined } as object)} testid="train-width" />
          ×
          <NumberField optional whole min={1} class="w-20" label="Height" value={d.picture?.height ?? null} placeholder={String(a.size.height)} onchange={(n) => picture({ height: n ?? undefined } as object)} />
          <span class="text-muted-foreground">px</span>
          <Select value={d.picture?.fit ?? ''} onchange={(e) => picture({ fit: e.currentTarget.value || undefined } as object)} aria-label="Image resizing"><option value="">Default resizing</option>{#each FITS as [f, title] (f)}<option value={f}>{title}</option>{/each}</Select>
        </div>
      </div>
      <div class="ov-row" title={start && start.source !== '' ? `Source: ${start.source}. License: ${start.licence}.` : ''}>
        <span>Initial weights</span>
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <Select value={start?.id ?? ''} aria-label="Initial weights" onchange={(e) => train.change({ initialization: { id: e.currentTarget.value } })} data-testid="train-initialization">{#each a.initializations as i (i.id)}<option value={i.id}>{i.title}</option>{/each}</Select>
          {#if start && start.source !== ''}
            <Button size="xs" variant="outline" onclick={weights}>Choose file…</Button>
            <span class="min-w-0 truncate" class:text-destructive={!d.initialization?.file} title={d.initialization?.file}>{d.initialization?.file ?? 'Select the weights file; nothing is downloaded'}</span>
          {/if}
        </div>
      </div>
      {#if a.metrics.length > 1}
        <div class="ov-row" title="The checkpoint with the best value on the validation partition is kept"><span>Best checkpoint by</span><Select value={d.select ?? a.metrics[0]!.id} aria-label="Select best checkpoint by" onchange={(e) => train.change({ select: e.currentTarget.value })} data-testid="train-select">{#each a.metrics as m (m.id)}<option value={m.id}>{m.title}</option>{/each}</Select></div>
      {/if}
    </Section>

    <Section title="Hyperparameters" summary={tuned > 0 ? `${tuned} modified` : 'Defaults'}>
      <div class="grid gap-x-6 gap-y-1 md:grid-cols-2" data-testid="train-parameters"><Parameters fields={a.parameters} values={d.parameters ?? {}} usual={defaults} onchange={(id, v) => train.change({ parameters: withValue(d.parameters ?? {}, id, v) as Definition['parameters'] } as Partial<Definition>)} /></div>
    </Section>

    <Section title="Compute and limits" folds open={false} summary="{d.device ?? 'cpu'}, {d.precision ?? 'fp32'}{d.budget?.seconds ? `, up to ${d.budget.seconds / 60} min` : ''}">
      <div class="ov-row" title="Fails if this device is unavailable">
        <span>Device</span>
        <Select value={d.device ?? 'cpu'} aria-label="Device" onchange={(e) => train.change({ device: e.currentTarget.value })} data-testid="train-device">
          {#each environment?.environment?.devices ?? [{ id: 'cpu', name: 'processor' }] as v (v.id)}<option value={v.id}>{v.id} · {v.name}</option>{/each}
        </Select>
      </div>
      <div class="ov-row"><span>Precision</span><Select value={d.precision ?? 'fp32'} aria-label="Precision" onchange={(e) => train.change({ precision: e.currentTarget.value })}>{#each a.precisions as p (p)}<option value={p}>{p}</option>{/each}</Select></div>
      <div class="ov-row" title="The same seed repeats the same training on the same device"><span>Random seed</span><NumberField whole class="w-28" label="Random seed" value={d.seed ?? 0} onchange={(n) => train.change({ seed: n })} /></div>
      <div class="ov-row"><span>Threads</span><NumberField optional whole min={1} class="w-28" label="Threads" placeholder="all" value={d.budget?.threads ?? null} onchange={(n) => budget({ threads: n ?? undefined } as object)} /></div>
      <div class="ov-row"><span>Time limit</span><NumberField optional min={0} unit="min" class="w-28" label="Time limit" placeholder="none" value={d.budget?.seconds === undefined ? null : d.budget.seconds / 60} onchange={(n) => budget({ seconds: n === null ? undefined : whole(String(n * 60)) } as object)} /></div>
      <div class="ov-row"><span>Memory limit</span><NumberField optional whole min={1} unit="MB" class="w-28" label="Memory limit" placeholder="none" value={d.budget?.memory_mb ?? null} onchange={(n) => budget({ memory_mb: n ?? undefined } as object)} /></div>
      <div class="ov-row"><span>Checkpoints kept</span><NumberField optional whole min={1} class="w-28" label="Checkpoints kept" placeholder="default" value={d.budget?.checkpoints ?? null} onchange={(n) => budget({ checkpoints: n ?? undefined } as object)} /></div>
    </Section>

    {#if train.review}
      {@const r = train.review}
      <section class="flex flex-col gap-1 ov-part" data-testid="train-review">
        <p><span class="font-semibold">Validated.</span> Training: {r.data.training.samples} samples{r.data.training.variations ? ` and ${r.data.training.variations} variations` : ''} of {r.data.training.independent} independent parts{r.data.validation ? `. Validation: ${r.data.validation.samples} samples` : ''}. Prepared images: about {r.pictures_mb} MB.</p>
        {#each [...r.warnings, ...r.data.warnings, ...(r.check?.warnings ?? []).map((w) => w.message)] as w, i (i)}<p class="ov-text text-warning">{w}</p>{/each}
        {#if r.check && Object.keys(r.check.facts).length > 0}<Facts columns={['Training output', '']} rows={Object.entries(r.check.facts).map(([k, v]) => [words(k), typeof v === 'object' ? JSON.stringify(v) : String(v)])} />{/if}
      </section>
    {/if}
    <div class="ov-actions">
      <span class="min-w-0 flex-1 truncate text-muted-foreground">{d.name.trim() === '' ? 'Enter a name' : `${a.title}, ${fit?.training ?? 0} training samples${tuned > 0 ? `, ${tuned} modified hyperparameters` : ''}`}</span>
      <Button size="sm" variant="ghost" disabled={data.busy !== null || d.name.trim() === ''} onclick={() => train.create(false)} data-testid="train-create">Save without training</Button>
      <Button size="sm" variant="outline" disabled={data.busy !== null} title="Checks the data, the model and the memory it needs without training" onclick={() => train.check()} data-testid="train-check">Validate</Button>
      <Button size="sm" type="submit" disabled={data.busy !== null || d.name.trim() === ''} data-testid="train-start">Train</Button>
    </div>
  {/if}
</form>
