<script lang="ts">
  // Writes an experiment down: which data, which architecture, with what
  // values. What can be set comes from the architecture's description, and
  // the service checks it before anything runs.
  import type { Condition } from '$lib/bindings/data/Condition';
  import type { DataChoice } from '$lib/bindings/data/DataChoice';
  import type { Query } from '$lib/bindings/data/Query';
  import type { Definition } from '$lib/bindings/training/Definition';
  import type { Fit } from '$lib/bindings/training/Fit';
  import type { TrainingBudget } from '$lib/bindings/training/TrainingBudget';
  import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
  import { Button } from '$lib/components/ui/button';
  import Empty from '$lib/data/Empty.svelte';
  import Facts from '$lib/data/Facts.svelte';
  import Parameters from '$lib/data/Parameters.svelte';
  import { withValue, words } from '$lib/data/show';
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
    const file = await data.api.pickFile('Weights to begin with', []);
    if (file !== null && d) train.change({ initialization: { id: d.initialization?.id ?? a?.initializations[0]?.id ?? '', file } });
  }
  function rename(from: string, to: string): void {
    const { [from]: _, ...rest } = d?.data.classes ?? {};
    about({ classes: (to === from ? rest : { ...rest, [from]: to || null }) as DataChoice['classes'] });
  }
  const start = $derived(a?.initializations.find((i) => i.id === (d?.initialization?.id ?? a?.initializations[0]?.id)));
  const FITS: [Fit, string][] = [
    ['letterbox', 'whole, with a border'],
    ['stretch', 'stretched'],
    ['height', 'by its height'],
  ];
  const row = 'flex items-center gap-2';
  const name = 'w-36 shrink-0';
</script>

<form
  class="flex max-w-4xl flex-col gap-3"
  onsubmit={(e) => {
    e.preventDefault();
    void train.create(true);
  }}
  data-testid="train-form"
>
  {#if overview.versions.length === 0}
    <Empty title="No version to learn from yet" action="Freeze a version…" onact={() => (data.freezing = true)} testid="train-no-version">
      A model learns from a version, which never changes: so it can always be said what it learned from. Training samples are those of a partition meant for it.
    </Empty>
  {:else}
    {#if train.original}<p data-testid="train-original">A copy of {train.original.id}: what you change is remembered.</p>{/if}
    <div class="flex flex-wrap items-center gap-3">
      <label class={row}>Version
        <select class="ov-select" value={train.version ?? ''} onchange={(e) => train.begin(e.currentTarget.value)} data-testid="train-version">
          {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id}>{v.id} · {v.message || v.created.slice(0, 10)}</option>{/each}
        </select>
      </label>
      <label class={row}>Learn
        <select class="ov-select" value={d?.data.task ?? ''} onchange={(e) => e.currentTarget.value && train.outline(e.currentTarget.value as TrainingTask, null)} data-testid="train-task">
          <option value="">what…</option>
          {#each train.fits as f (f.task)}<option value={f.task} disabled={f.problem !== null} title={f.problem ?? ''}>{words(f.task)}{f.problem ? ' – not with this data' : ''}</option>{/each}
        </select>
      </label>
      {#if d && fit}
        <label class={row}>with
          <select class="ov-select" value={d.architecture} onchange={(e) => train.outline(d.data.task, e.currentTarget.value)} data-testid="train-architecture">
            {#each train.backends.flatMap((b) => b.architectures.filter((x) => x.tasks.includes(d.data.task)).map((x) => ({ ...x, by: b }))) as x (x.id)}<option value={x.id}>{x.title} ({x.by.name}{x.by.remote ? ', another computer' : ''})</option>{/each}
          </select>
        </label>
      {/if}
    </div>
    {#if !d}
      <Facts testid="train-fits" columns={['task', 'to learn from', 'to validate with', 'what is missing']} rows={train.fits.map((f) => [words(f.task), f.training, f.validation, f.problem ?? '—'])} />
    {/if}
  {/if}

  {#if d && a}
    <p class="ov-text text-muted-foreground">{a.description} Needs: {a.needs.join('; ')}. Licence: {a.licence}.</p>
    {#each a.limitations as l (l)}<p class="ov-text text-muted-foreground">{l}</p>{/each}
    {#if environment && !environment.environment}
      <p class="ov-text text-destructive" data-testid="train-cannot">It cannot train here yet: {environment.problem} <button type="button" class="underline" onclick={() => train.computer(d.backend)}>What to install</button></p>
    {/if}
    {#if d.resume}
      <p class={row} data-testid="train-resume">Goes on from {d.resume.experiment} ({d.resume.checkpoint ?? 'its last checkpoint'}).<Button size="xs" variant="ghost" onclick={() => train.change({ resume: undefined } as unknown as Partial<Definition>)}>Begin anew instead</Button></p>
    {/if}
    <label class={row}><span class={name}>Name</span><input class="ov-select flex-1" value={d.name} oninput={(e) => train.change({ name: e.currentTarget.value })} data-testid="train-name" /></label>
    <label class={row}><span class={name}>What is tried</span><input class="ov-select flex-1" value={d.description ?? ''} oninput={(e) => train.change({ description: e.currentTarget.value })} /></label>

    <fieldset class="flex flex-col gap-2 ov-part">
      <legend class="px-1 font-semibold">Data</legend>
      <div class="flex flex-wrap gap-3">
        {#each [['training', 'Learns from'], ['validation', 'Is chosen with']] as const as [part, title] (part)}
          {@const now = partition(d.data[part])}
          <label class={row}>{title}
            <select class="ov-select" value={now ?? '?'} onchange={(e) => about({ [part]: part === 'validation' && e.currentTarget.value === '' ? undefined : within(e.currentTarget.value) })} data-testid="train-{part}">
              {#if now === null}<option value="?">{several(d.data[part])}</option>{/if}
              <option value="">{part === 'training' ? 'all samples' : 'nothing'}</option>
              {#each partitions as p (p.id)}<option value={p.id} disabled={p.locked || p.role === 'test'}>{p.name}{p.locked ? ' (locked)' : p.role === 'test' ? ' (for tests)' : ''}</option>{/each}
            </select>
          </label>
        {/each}
      </div>
      <p class="text-muted-foreground" data-testid="train-kept">
        {#if d.data.test?.length}Kept for tests, never sent to a training: {d.data.test.join(', ')}.{:else}No part is kept for tests: the model cannot be judged independently.{/if}
      </p>
      {#if learned.length > 0}
        <details>
          <summary class="cursor-pointer">Classes ({learned.length})</summary>
          <div class="mt-1 grid gap-1 md:grid-cols-2">
            {#each learned as c (c)}
              {@const to = d.data.classes?.[c]}
              <label class={row}><span class="w-40 truncate">{data.className(c)} ({fit?.classes[c]})</span>
                <select class="ov-select" value={to === undefined ? c : (to ?? '')} onchange={(e) => rename(c, e.currentTarget.value)} data-testid="train-class-{c}">
                  <option value={c}>is learned</option><option value="">is left out</option>
                  {#each learned.filter((o) => o !== c) as o (o)}<option value={o}>is learned as {data.className(o)}</option>{/each}
                </select>
              </label>
            {/each}
          </div>
        </details>
      {/if}
      <details>
        <summary class="cursor-pointer">Which labels are trusted</summary>
        <div class="mt-1 flex flex-col gap-1">
          <label class={row}><input type="checkbox" checked={d.data.trust?.reviewed_only ?? false} onchange={(e) => about({ trust: { without_difficult: false, ...d.data.trust, reviewed_only: e.currentTarget.checked } })} />only samples somebody finished reviewing</label>
          <label class={row}><input type="checkbox" checked={d.data.trust?.without_difficult ?? false} onchange={(e) => about({ trust: { reviewed_only: false, ...d.data.trust, without_difficult: e.currentTarget.checked } })} />leave out what is marked as difficult</label>
          <label class={row}><input
              type="checkbox"
              checked={d.data.trust?.weak !== undefined}
              onchange={(e) => {
                const { weak: _, ...trust } = { reviewed_only: false, without_difficult: false, ...d.data.trust };
                about({ trust: e.currentTarget.checked ? { ...trust, weak: { minimum_score: 0.8, weight: 0.3 } } : trust });
              }}
              data-testid="train-weak"
            />also proposals nobody accepted, for learning only</label>
          {#if d.data.trust?.weak}
            {@const weak = d.data.trust.weak}
            <div class="{row} pl-6">from a score of <input type="number" min="0" max="1" step="any" class="ov-select w-16" value={weak.minimum_score} onchange={(e) => about({ trust: { ...d.data.trust!, weak: { ...weak, minimum_score: Number(e.currentTarget.value) } } })} />, counting <input type="number" min="0.01" max="1" step="any" class="ov-select w-16" value={weak.weight} onchange={(e) => about({ trust: { ...d.data.trust!, weak: { ...weak, weight: Number(e.currentTarget.value) } } })} /> of a reviewed one</div>
          {/if}
        </div>
      </details>
      <TrainVariations {data} value={d.data.augmentation} onchange={(augmentation) => about({ augmentation } as Partial<DataChoice>)} />
    </fieldset>

    <fieldset class="flex flex-col gap-2 ov-part">
      <legend class="px-1 font-semibold">Model</legend>
      <div class="flex flex-wrap gap-3">
        <label class={row}>Sees pictures of <input class="ov-select w-16" value={d.picture?.width ?? ''} placeholder={String(a.size.width)} onchange={(e) => picture({ width: whole(e.currentTarget.value) } as object)} aria-label="Width" data-testid="train-width" /> × <input class="ov-select w-16" value={d.picture?.height ?? ''} placeholder={String(a.size.height)} onchange={(e) => picture({ height: whole(e.currentTarget.value) } as object)} aria-label="Height" /></label>
        <select class="ov-select" value={d.picture?.fit ?? ''} onchange={(e) => picture({ fit: e.currentTarget.value || undefined } as object)} aria-label="How the picture fits"><option value="">as usual</option>{#each FITS as [f, title] (f)}<option value={f}>{title}</option>{/each}</select>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <label class={row}>Begins with
          <select class="ov-select" value={start?.id ?? ''} onchange={(e) => train.change({ initialization: { id: e.currentTarget.value } })} data-testid="train-initialization">{#each a.initializations as i (i.id)}<option value={i.id}>{i.title}</option>{/each}</select>
        </label>
        {#if start && start.source !== ''}
          <Button size="xs" variant="outline" onclick={weights}>Weights…</Button>
          <span class="max-w-72 truncate" class:text-destructive={!d.initialization?.file}>{d.initialization?.file ?? 'choose the file: nothing is downloaded'}</span>
        {/if}
      </div>
      {#if start && start.source !== ''}<p class="ov-text text-muted-foreground">Source: {start.source}. Licence: {start.licence}.</p>{/if}
      {#if a.presets.length > 0}<div class={row}>Values for {#each a.presets as p (p.id)}<Button size="xs" variant="outline" onclick={() => preset(p.id)} data-testid="train-preset-{p.id}">{p.title}</Button>{/each}</div>{/if}
      <div class="grid gap-x-4 gap-y-1 md:grid-cols-2" data-testid="train-parameters"><Parameters fields={a.parameters} values={d.parameters ?? {}} usual={defaults} onchange={(id, v) => train.change({ parameters: withValue(d.parameters ?? {}, id, v) as Definition['parameters'] } as Partial<Definition>)} /></div>
      {#if a.metrics.length > 1}
        <label class={row}><span class={name}>The best one by</span><select class="ov-select" value={d.select ?? a.metrics[0]!.id} onchange={(e) => train.change({ select: e.currentTarget.value })} data-testid="train-select">{#each a.metrics as m (m.id)}<option value={m.id}>{m.title}</option>{/each}</select></label>
      {/if}
    </fieldset>

    <fieldset class="flex flex-col gap-2 ov-part">
      <legend class="px-1 font-semibold">Computer</legend>
      <div class="flex flex-wrap gap-3">
        <label class={row} title="Never replaced by another one">Device
          <select class="ov-select" value={d.device ?? 'cpu'} onchange={(e) => train.change({ device: e.currentTarget.value })} data-testid="train-device">
            {#each environment?.environment?.devices ?? [{ id: 'cpu', name: 'processor' }] as v (v.id)}<option value={v.id}>{v.id} · {v.name}</option>{/each}
          </select>
        </label>
        <label class={row}>Precision<select class="ov-select" value={d.precision ?? 'fp32'} onchange={(e) => train.change({ precision: e.currentTarget.value })}>{#each a.precisions as p (p)}<option value={p}>{p}</option>{/each}</select></label>
        <label class={row}>Seed<input type="number" class="ov-select w-20" value={d.seed ?? 0} onchange={(e) => train.change({ seed: Number(e.currentTarget.value) })} /></label>
        <label class={row}>Threads<input class="ov-select w-14" value={d.budget?.threads ?? ''} placeholder="all" onchange={(e) => budget({ threads: whole(e.currentTarget.value) } as object)} /></label>
        <label class={row}>At most<input class="ov-select w-16" value={d.budget?.seconds === undefined ? '' : d.budget.seconds / 60} placeholder="any" onchange={(e) => budget({ seconds: whole(String(Number(e.currentTarget.value) * 60)) } as object)} />minutes</label>
        <label class={row}><input class="ov-select w-16" value={d.budget?.memory_mb ?? ''} placeholder="any" onchange={(e) => budget({ memory_mb: whole(e.currentTarget.value) } as object)} aria-label="Memory" />MB of memory</label>
        <label class={row}>Keeps<input class="ov-select w-14" value={d.budget?.checkpoints ?? ''} placeholder="usual" onchange={(e) => budget({ checkpoints: whole(e.currentTarget.value) } as object)} />checkpoints</label>
      </div>
    </fieldset>

    {#if train.review}
      {@const r = train.review}
      <section class="flex flex-col gap-1 ov-part" data-testid="train-review">
        <p>It fits: {r.data.training.samples} samples{r.data.training.variations ? ` and ${r.data.training.variations} variations` : ''} of {r.data.training.independent} parts to learn from{r.data.validation ? `, ${r.data.validation.samples} to validate with` : ''}. The prepared pictures take about {r.pictures_mb} MB.</p>
        {#each [...r.warnings, ...r.data.warnings, ...(r.check?.warnings ?? []).map((w) => w.message)] as w, i (i)}<p class="ov-text text-warning">{w}</p>{/each}
        {#if r.check && Object.keys(r.check.facts).length > 0}<Facts columns={['the training says', '']} rows={Object.entries(r.check.facts).map(([k, v]) => [words(k), typeof v === 'object' ? JSON.stringify(v) : String(v)])} />{/if}
      </section>
    {/if}
    <div class="flex gap-2">
      <Button size="sm" type="submit" disabled={data.busy !== null || d.name.trim() === ''} data-testid="train-start">Train</Button>
      <Button size="sm" variant="outline" disabled={data.busy !== null} onclick={() => train.check()} data-testid="train-check">Check only</Button>
      <Button size="sm" variant="ghost" disabled={data.busy !== null || d.name.trim() === ''} onclick={() => train.create(false)} data-testid="train-create">Write down for later</Button>
    </div>
  {/if}
</form>
