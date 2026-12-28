<script lang="ts">
  // Set up comes first: the pictures, what a part can be, and what is kept for
  // the test. Each step says that it is done or what is missing, is finished
  // where it stands, and holds everything else about it folded.
  import Check from '@lucide/svelte/icons/check';
  import Folder from '@lucide/svelte/icons/folder';
  import FileText from '@lucide/svelte/icons/file-text';
  import X from '@lucide/svelte/icons/x';
  import { untrack, type Snippet } from 'svelte';
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import type { ClassRole } from '$lib/bindings/data/ClassRole';
  import type { Row } from '$lib/bindings/data/Row';
  import { Button } from '$lib/components/ui/button';
  import { Select } from '$lib/components/ui/select';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { addClass, deleteClass, OUTCOMES, roleName, ROLES, storeClasses } from './classes';
  import DataThumb from './DataThumb.svelte';
  import DeleteClass from './DeleteClass.svelte';
  import ImportReport from './ImportReport.svelte';
  import type { GroupId } from './options';
  import Options from './Options.svelte';
  import { identifier } from './show';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const overview = $derived(data.overview!);
  const schema = $derived(overview.header.schema);
  const revision = $derived(`${overview.revision}/${data.version}`);
  const of = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

  // The pictures -------------------------------------------------------------
  const importing = $derived(data.forms.import);
  const SHOWN = 14;
  /** The first of all, whatever is filtered elsewhere. */
  let first = $state.raw<Row[]>([]);
  $effect(() => {
    const at = revision;
    void untrack(() => data.ask({ op: 'page', query: {}, sort: [], offset: 0, limit: SHOWN })).then(
      (page) => {
        if (at === revision) first = page.rows.slice(0, SHOWN);
      },
      () => {},
    );
  });

  // What a part can be ---------------------------------------------------------
  const classes = $derived(schema.classes);
  const labels = $derived(classes.filter((c) => c.role === 'label' && !c.retired));
  let name = $state('');
  let role = $state<ClassRole>('label');
  let deleting = $state.raw<ClassDefinition | null>(null);
  const taken = $derived(classes.some((c) => c.id === identifier(name)));
  $effect(() => {
    const at = revision;
    void untrack(() => data.classUse()).then((counts) => {
      if (at === revision) data.used = counts;
    });
  });
  async function add(): Promise<void> {
    if (await addClass(data, name, role)) name = '';
  }
  /** Whether a part of this class is accepted; what else it can mean is in its full form. */
  const accept = (c: ClassDefinition) => storeClasses(data, classes.map((k) => (k.id === c.id ? { ...k, acceptance: c.acceptance === 'accept' ? ('reject' as const) : ('accept' as const) } : k)));
  const meaning = (c: ClassDefinition) => (c.acceptance === 'accept' ? 'accepted' : c.acceptance === 'reject' ? 'not accepted' : (OUTCOMES.find((o) => o.outcome === c.acceptance)?.name.toLowerCase() ?? 'accepted?'));
  function takeAway(c: ClassDefinition): void {
    if (data.used !== null && !data.used[c.id]) void deleteClass(data, c.id, '');
    else deleting = c;
  }

  // What is kept for the test ----------------------------------------------------
  const SHARES = [
    { share: 20, title: 'A fifth' },
    { share: 25, title: 'A quarter' },
    { share: 33, title: 'A third' },
  ];
  const dividing = $derived(data.forms.split);
  const tests = $derived(overview.header.partitions.filter((p) => p.role === 'test'));
  const test = $derived(dividing.first('test'));
  /** How many have no partition, and how many are kept; null while it is not known. */
  let where = $state.raw<{ free: number; kept: number } | null>(null);
  $effect(() => {
    const at = revision;
    const ids = tests.map((p) => p.id);
    const total = (condition: object) => data.ask({ op: 'page', query: { condition } as never, sort: [], offset: 0, limit: 1 }).then((p) => p.total);
    void untrack(() => Promise.all([total({ is: 'partition' }), ...ids.map((partition) => total({ is: 'partition', partition }))])).then(
      ([free, ...kept]) => {
        if (at === revision) where = { free: free!, kept: kept.reduce((a, b) => a + b, 0) };
      },
      () => {},
    );
  });
  const divided = $derived(overview.samples > 0 && where !== null && where.free === 0);
  const would = $derived(data.draft && overview.samples > 0 && test !== undefined && where !== null && where.free > 0);
  $effect(() => {
    if (!would) return;
    void [JSON.stringify(dividing.request({})), revision];
    void untrack(() => dividing.preview({}));
  });
  const report = $derived(would ? (dividing.found?.report ?? null) : null);
  const kept = $derived(test && report ? (report.counts[test.id] ?? 0) : 0);
  const lanes = $derived(
    Object.entries(report?.strata ?? {}).map(([stratum, counts]) => {
      const cls = data.classes.get(stratum);
      const all = Object.values(counts).reduce((a, b) => a + b, 0);
      return { name: stratum === 'all' ? 'All pictures' : stratum === '(none)' ? 'No label' : stratum.split('+').map((id) => data.className(id)).join(' and '), color: cls?.color ?? 'var(--muted-foreground)', all, test: test ? (counts[test.id] ?? 0) : 0 };
    }),
  );
  const most = $derived(Math.max(1, ...lanes.map((l) => l.all)));

  const unlabelled = $derived(data.label.counts.bare ?? null);
</script>

{#snippet step(id: string, n: number, title: string, done: boolean, says: string, group: GroupId, body: Snippet)}
  <section class="flex flex-col gap-2.5 rounded-xl bg-card px-4 py-3.5 ring-1 ring-border" aria-label={title} data-testid="step-{id}" data-done={done}>
    <h2 class="ov-title flex items-center gap-2.5">
      <span class="grid size-5 shrink-0 place-items-center rounded-full text-2xs {done ? 'bg-primary text-primary-foreground' : 'bg-field'}">{#if done}<Check class="size-3" />{:else}{n}{/if}</span>
      {title}<span class="min-w-0 truncate text-xs font-normal text-muted-foreground" data-testid="step-{id}-says">{says}</span>
    </h2>
    {@render body()}
    <Options {data} {types} groups={[group]} />
  </section>
{/snippet}

{#snippet pictures()}
  {#if overview.samples > 0}
    <div class="flex flex-wrap gap-1.5">
      {#each first as row (row.id)}<button class="size-14 overflow-hidden rounded-md" title="{row.name}: look at it" onclick={() => (data.label.at(row.id, row), data.go('label'))}><DataThumb {data} {row} /></button>{/each}
      {#if overview.samples > first.length}<button class="px-2 text-muted-foreground hover:text-foreground" onclick={() => data.go('samples')}>and {overview.samples - first.length} more</button>{/if}
    </div>
  {/if}
  {#if data.draft}
    <div class="flex flex-wrap items-center gap-2 {overview.samples === 0 ? 'justify-center rounded-lg border border-dashed py-6' : ''}">
      {#if overview.samples > 0}<span class="text-muted-foreground">Add more:</span>{/if}
      <Button size="xs" variant={overview.samples === 0 ? 'default' : 'outline'} disabled={data.busy !== null} onclick={() => importing.pick(true)} data-testid="import-folder"><Folder />Folder of images…</Button>
      <Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => importing.pick(false)} data-testid="import-file"><FileText />Annotation file…</Button>
      {#if importing.source}<span class="min-w-0 truncate font-mono text-2xs text-muted-foreground" title={importing.source} data-testid="import-source">{importing.source}</span>{/if}
    </div>
    {#if importing.source}
      <ImportReport {data} />
      {#if !importing.report?.done}
        <div class="flex gap-2">
          {#if !importing.current}<Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => importing.preview()} data-testid="import-preview">Preview again</Button>{/if}
          <Button size="xs" disabled={!importing.current || data.busy !== null} onclick={() => importing.take()} data-testid="import-do">Import{importing.current ? ` ${of(importing.report!.added, 'sample')}` : ''}</Button>
        </div>
      {/if}
    {/if}
  {/if}
{/snippet}

{#snippet naming()}
  <div class="flex flex-wrap items-center gap-1.5">
    {#each classes as c (c.id)}
      <span class="flex h-7 items-center gap-1 rounded-full bg-field pr-1 pl-2.5" class:opacity-60={c.retired}>
        <button class="flex items-center gap-1.5 hover:text-primary" title="{c.name} in full" onclick={() => ((data.classShown = c.id), data.shows('class-meaning'))} data-testid="class-row-{c.id}">
          <span class="size-2 rounded-full" style:background={c.color ?? 'var(--muted)'}></span>{c.name}
          {#if data.used?.[c.id]}<span class="text-2xs text-muted-foreground tabular-nums" title={of(data.used[c.id]!, 'sample')}>{data.used[c.id]}</span>{/if}
        </button>
        {#if c.role === 'label'}
          <button class="rounded-full px-1.5 text-2xs hover:bg-accent {c.acceptance === 'accept' ? 'text-primary' : 'text-muted-foreground'}" role="switch" aria-checked={c.acceptance === 'accept'} aria-label="A part that is {c.name} is accepted" title="Whether a part of this class is accepted" disabled={!data.draft} onclick={() => accept(c)} data-testid="class-accepts-{c.id}">{meaning(c)}</button>
        {:else}<span class="px-1 text-2xs text-muted-foreground">{roleName(c.role)}{c.retired ? ' · deprecated' : ''}</span>{/if}
        {#if data.draft}<button class="grid size-5 place-items-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground" aria-label="Take {c.name} away" title="Take {c.name} away" onclick={() => takeAway(c)} data-testid="class-away-{c.id}"><X class="size-3" /></button>{/if}
      </span>
    {/each}
    {#if data.draft}
      <form
        class="flex items-center gap-1.5"
        onsubmit={(e) => {
          e.preventDefault();
          void add();
        }}
      >
        <input class="ov-field w-52" bind:value={name} placeholder={classes.length === 0 ? 'Name the first one, e.g. Good' : 'Name another one'} aria-label="Name of the new class" aria-invalid={taken} title={taken ? `A class with the identifier ${identifier(name)} exists` : undefined} data-testid="class-new" />
        <Select class="w-32" bind:value={role} aria-label="Annotation type of the new class" title="A classification says what the whole part is; an object or a region is drawn on it" data-testid="class-role">
          {#each ROLES as r (r.role)}<option value={r.role} title={r.about}>{r.name}</option>{/each}
        </Select>
        <Button size="xs" type="submit" variant={classes.length === 0 ? 'default' : 'outline'} disabled={identifier(name) === '' || taken} data-testid="class-add">Add class</Button>
      </form>
    {/if}
  </div>
  {#if labels.length > 1 && !labels.some((c) => c.acceptance === 'accept')}<p class="text-warning" data-testid="class-none-accepted">No class says yet that a part is accepted. A model that learns what a good part looks like needs one.</p>{/if}
{/snippet}

{#snippet keeping()}
  {#if overview.samples === 0}
    <p class="text-muted-foreground">Pictures that were never learned from show how good a result is. This can wait until there are some.</p>
  {:else if would}
    <div class="flex flex-wrap items-center gap-2">
      <span>Keep of each class</span>
      <div class="ov-pick" role="group" aria-label="How much is kept for the test">
        {#each SHARES as s (s.share)}<button aria-pressed={Math.round(dividing.part(test!.id)) === s.share} onclick={() => dividing.keep(s.share)} data-testid="keep-{s.share}">{s.title}</button>{/each}
      </div>
      <span class="min-w-0 flex-1 text-muted-foreground">{report ? `for the test, which is ${kept} of ${of(where!.free, 'picture')}` : 'for the test'}{where!.free < overview.samples ? ' without a partition' : ''}.</span>
      <Button size="xs" disabled={!dividing.current({}) || data.busy !== null} onclick={() => dividing.divide({})} data-testid="divide-do">Divide</Button>
    </div>
    {#if dividing.refused}<p class="text-destructive" role="alert">{dividing.refused}</p>{/if}
    {#if lanes.length > 0}
      <div class="flex flex-col gap-1" data-testid="divide-lanes">
        {#each lanes.slice(0, 12) as l (l.name)}
          <div class="grid grid-cols-[8rem_minmax(0,1fr)_6rem] items-center gap-2.5">
            <span class="flex items-center gap-1.5 truncate"><span class="size-2 shrink-0 rounded-full" style:background={l.color}></span>{l.name}</span>
            <span class="flex h-2.5 gap-0.5" style:width="{(100 * l.all) / most}%">
              <i class="rounded-sm opacity-60" style:flex={l.all - l.test} style:background={l.color}></i>{#if l.test > 0}<i class="rounded-sm ring-2 ring-inset" style:flex={l.test} style:--tw-ring-color={l.color}></i>{/if}
            </span>
            <span class="text-muted-foreground tabular-nums">{l.test} of {l.all} kept</span>
          </div>
        {/each}
        {#if lanes.length > 12}<p class="text-muted-foreground">and {lanes.length - 12} more</p>{/if}
      </div>
    {/if}
  {:else if test === undefined && !divided}
    <p class="text-muted-foreground">{tests.length > 0 ? 'The test partition is locked: nothing can be added to it.' : 'No partition is for the test.'} <button class="underline" onclick={() => data.shows('partitions')}>Partitions</button></p>
  {:else if divided}
    <p class="text-muted-foreground">Training never sees them. <button class="underline" onclick={() => data.shows('split')} data-testid="divide-again">Divide again…</button></p>
  {/if}
{/snippet}

<div class="h-full overflow-y-auto" data-testid="data-setup">
  <div class="flex max-w-4xl flex-col gap-2.5 px-5 pt-2 pb-8">
    {@render step('pictures', 1, 'Pictures', overview.samples > 0, overview.samples > 0 ? of(overview.samples, 'picture') : 'none yet', 'pictures', pictures)}
    {@render step('classes', 2, 'What a part can be', !data.wants.includes('classes'), data.wants.includes('classes') ? 'no class yet' : classes.filter((c) => !c.retired).map((c) => c.name).join(', '), 'class', naming)}
    {@render step('divide', 3, 'What is kept for the test', divided, divided ? `${where!.kept} of ${of(overview.samples, 'picture')}` : where && where.free > 0 && where.free < overview.samples ? `${of(where.free, 'picture')} without a partition` : 'nothing yet; this can wait', 'divide', keeping)}
    {#if data.wants.length === 0}
      <p class="flex items-center gap-3 px-1 py-1.5">
        <Button size="sm" variant={unlabelled === 0 ? 'outline' : 'default'} onclick={() => data.go('label')} data-testid="to-label">Label the pictures</Button>
        <span class="text-muted-foreground">{unlabelled === null ? '' : unlabelled === 0 ? 'Every picture has a label.' : `${unlabelled} ${unlabelled === 1 ? 'has' : 'have'} no label yet.`}</span>
      </p>
    {/if}
    <div class="px-2"><Options {data} {types} groups={['dataset']} /></div>
  </div>
</div>
{#if deleting}
  <DeleteClass
    cls={deleting}
    {classes}
    used={data.used === null ? null : (data.used[deleting.id] ?? 0)}
    answer={(to) => {
      const id = deleting!.id;
      deleting = null;
      if (to !== null) void deleteClass(data, id, to);
    }}
  />
{/if}
