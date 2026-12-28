<script lang="ts">
  // Labelling: the pictures, and one of them large. A key says what it is and
  // the next one without a label comes by itself. What a source suggests sits
  // on the same pictures, dashed: one is taken or struck by a key, and a
  // person accepts the rest as one step.
  import Check from '@lucide/svelte/icons/check';
  import Shapes from '@lucide/svelte/icons/shapes';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import type { Row } from '$lib/bindings/data/Row';
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import type { DataModel } from '$lib/state/data.svelte';
  import { KEYS, type Show } from '$lib/state/label.svelte';
  import type { TypeMap } from '$lib/types';
  import DataThumb from './DataThumb.svelte';
  import Empty from './Empty.svelte';
  import LabelSources from './LabelSources.svelte';
  import Options from './Options.svelte';
  import SampleGrid from './SampleGrid.svelte';
  import { describeCondition, sure, words } from './show';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const label = $derived(data.label);
  const labels = $derived(label.labels);
  const row = $derived(label.row);
  const found = $derived(data.reports.proposal?.found ?? null);
  const looked = $derived(found !== null && !found.stored ? found : null);
  let grid = $state<SampleGrid>();
  let columns = $state(1);

  // There is always one in front while there is any.
  $effect(() => {
    void data.pages;
    untrack(() => {
      if (label.row === null && data.row(0) !== undefined) label.settle();
    });
  });
  // The one the keys are for is in sight.
  $effect(() => {
    const at = label.index;
    if (at !== null) untrack(() => grid?.show(at));
  });

  // It large, the small picture until it is here ------------------------------
  const LARGE = 512;
  let large = $state<{ id: string; url: string } | null>(null);
  $effect(() => {
    const id = row?.id ?? null;
    if (id === null) return;
    let here = true;
    let made: string | null = null;
    void data.picture(id, LARGE).then((url) => {
      if (url === null) return;
      if (!here) return URL.revokeObjectURL(url);
      made = url;
      large = { id, url };
    });
    return () => {
      here = false;
      if (made !== null) URL.revokeObjectURL(made);
      large = null;
    };
  });

  function edit(at: Row): void {
    const index = data.placeOf(at.id);
    void data.annotate.open(at.id, index);
    data.go('annotate');
  }
  function pick(e: MouseEvent, index: number, at: Row): void {
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      // The one in front is where a selection begins.
      if (data.selectedCount === 0 && label.index !== null) data.pick(label.index, 'one');
      data.pick(index, e.shiftKey ? 'range' : 'toggle');
    } else if (data.selectedCount > 0) data.clearSelection();
    label.at(at.id, at);
  }
  /** Keys are for the pictures while nothing else takes them. */
  const elsewhere = (at: EventTarget | null) => at instanceof Element && at.closest('input, textarea, select, [contenteditable], [role="dialog"], [role="alertdialog"], [role="menu"], [role="combobox"], [data-options]') !== null;
  function key(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.altKey || !data.app.data.open || elsewhere(e.target) || document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
    const k = e.key.toLowerCase();
    if (e.ctrlKey || e.metaKey) {
      if (k !== 'a') return;
      data.selectAll();
      return e.preventDefault();
    }
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: columns, ArrowUp: -columns }[e.key];
    const n = Number(e.key);
    // Enter and Space belong to the button that has the focus.
    if (e.key === 'Enter' && e.target instanceof Element && e.target.closest('button')) return;
    if (by !== undefined) {
      if (data.selectedCount > 0) data.clearSelection();
      label.step(by);
    } else if (n >= 1 && n <= Math.min(KEYS, labels.length)) void label.label(labels[n - 1]!.id);
    else if (e.key === '0' || e.key === 'Backspace') void label.clear();
    else if (k === 'r') void label.again();
    else if (k === 'a' && row && label.suggested(row).length > 0) void label.accept();
    else if (k === 'x' && row && label.suggested(row).length > 0) void label.strike();
    else if (k === 'e' && row) edit(row);
    else if (e.key === 'Enter' && looked) void looked.again();
    else if (e.key === 'Enter' && label.waiting > 0) void label.rest();
    else if (e.key === 'Escape' && label.asking) label.asking = false;
    else if (e.key === 'Escape' && looked) dismiss();
    else if (e.key === 'Escape' && data.selectedCount > 0) data.clearSelection();
    else return;
    e.preventDefault();
  }
  const dismiss = () => (data.reports = { ...data.reports, proposal: undefined });

  const titles: Record<string, string> = { all: 'All', bare: 'No label', suggested: 'Suggested', again: 'To look at again' };
  const title = (s: Show) => titles[s] ?? data.className(s.slice(6));
  const colour = (s: Show) => (s.startsWith('class:') ? data.classes.get(s.slice(6))?.color : undefined);
  /** What is worth a place: how many wait of something only when some do. */
  const shows = $derived(label.shows.filter((s) => (s !== 'suggested' && s !== 'again') || label.show === s || (label.counts[s] ?? 0) > 0));
  /** Who suggested it. */
  const by = (a: { source?: string | null }) => (a.source === 'model' ? 'a model' : a.source === 'propagation' ? 'look-alikes' : a.source ? words(a.source) : 'a workflow');
  const locked = $derived(row !== null && (data.overview!.header.partitions.find((p) => p.id === row.partition)?.locked ?? false));
  const several = $derived(data.selectedCount > 1);
</script>

<svelte:window onkeydown={key} />

{#snippet key1(k: string, on = false)}<kbd class="rounded px-1 text-2xs {on ? 'bg-primary-foreground/20' : 'bg-field text-muted-foreground'}">{k}</kbd>{/snippet}
{#snippet dot(color: string | null | undefined, hollow = false)}<span class="size-2 shrink-0 rounded-full {hollow ? 'border-[1.5px]' : ''}" style:background={hollow ? undefined : (color ?? 'var(--muted-foreground)')} style:border-color={hollow ? (color ?? 'var(--muted-foreground)') : undefined}></span>{/snippet}

{#if data.wants.length > 0}
  <div class="flex h-full flex-col items-center justify-center gap-2 text-center" data-testid="label-wants">
    <p class="text-sm font-semibold">{data.wants[0] === 'pictures' ? 'There is no picture to label yet.' : 'Name what a part can be first.'}</p>
    <p class="text-muted-foreground">{data.wants[0] === 'pictures' ? 'A dataset starts with its pictures.' : 'A label is one of the classes of the dataset, and it has none.'}</p>
    <Button size="sm" onclick={() => data.go('setup')} data-testid="label-to-setup">To Set up</Button>
  </div>
{:else}
  <div class="flex h-full min-h-0 flex-col" data-testid="data-label">
    <div class="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 px-3 pb-2">
      <div class="flex min-w-0 flex-wrap gap-0.5" role="radiogroup" aria-label="Pictures that are shown">
        {#each shows as s (s)}
          <button role="radio" aria-checked={label.show === s} class="flex h-6.5 items-center gap-1.5 rounded-lg px-2.5 {label.show === s ? 'bg-chosen font-medium' : 'text-muted-foreground hover:bg-accent hover:text-foreground'}" onclick={() => label.look(s)} data-testid="show-{s}">
            {#if colour(s)}{@render dot(colour(s))}{/if}{title(s)}{#if label.counts[s] !== undefined}<span class="font-normal opacity-70 tabular-nums">{label.counts[s]}</span>{/if}
          </button>
        {/each}
      </div>
      {#if label.show === null}
        <span class="flex min-w-0 items-center gap-1 text-muted-foreground" data-testid="label-filter">
          <span class="max-w-80 truncate">{[data.search.trim() && `“${data.search.trim()}”`, ...data.conditions.map((c) => describeCondition(c, data.overview!.header))].filter(Boolean).join(' · ')}</span>
          <button class="rounded-full p-0.5 hover:bg-accent" aria-label="Show all pictures" title="Show all pictures" onclick={() => label.look('all')}><X class="size-3" /></button>
        </span>
      {/if}
      <span class="ml-auto shrink-0 text-muted-foreground" data-testid="data-total">{data.total} of {data.overview!.samples} samples</span>
      {#if several}<span class="font-medium" data-testid="data-selected">{data.selectedCount} selected</span>{/if}
      <Button size="xs" variant={label.waiting > 0 || looked ? 'outline' : 'default'} disabled={!data.draft} aria-expanded={label.asking} onclick={() => (label.asking ? (label.asking = false) : void label.offer())} data-testid="suggest"><Sparkles />Suggest labels</Button>
    </div>
    {#if label.asking}<LabelSources {data} />{/if}

    <div class="flex min-h-0 flex-1 border-t">
      <SampleGrid bind:this={grid} {data} size={150} under={label.waiting > 0 || label.shapes > 0 ? 62 : 42} bind:top={label.top} bind:columns many label="Pictures" {card} {none} />
      {#if row}{@render one(row)}{/if}
    </div>

    {#if looked}
      {@const p = looked.proposal}
      {@const problems = Object.values(p.problem_counts).reduce((a, b) => a + b, 0)}
      <div class="mx-3 my-2 flex shrink-0 items-center gap-2 rounded-xl bg-card px-3 py-2 ring-1 ring-border" role="status" data-testid="label-preview">
        <span class="min-w-0 flex-1"><b>{p.annotations}</b> suggestion{p.annotations === 1 ? '' : 's'} on {p.with_proposals} of {p.samples} picture{p.samples === 1 ? '' : 's'}{problems > 0 ? `, ${problems} without a result` : ''}. <span class="text-muted-foreground">Nothing is stored yet.</span> <button class="underline" onclick={() => data.shows('suggest-preview')}>Details</button></span>
        <Button size="xs" variant="ghost" onclick={dismiss}>Discard{@render key1('Esc')}</Button>
        <Button size="xs" disabled={p.annotations === 0 || data.busy !== null} onclick={() => looked.again()} data-testid="label-preview-store">Show them on the pictures{@render key1('Enter', true)}</Button>
      </div>
    {:else if label.waiting > 0 || label.shapes > 0}
      <div class="mx-3 my-2 flex shrink-0 items-center gap-2 rounded-xl bg-card px-3 py-2 ring-1 ring-border" data-testid="label-rest">
        <span class="min-w-0 flex-1">
          {#if label.waiting > 0}<b>{label.waiting}</b> picture{label.waiting === 1 ? ' has' : 's have'} a suggested label. <span class="text-muted-foreground">Strike the wrong ones with {@render key1('X')}; the rest become labels.</span>{/if}
          {#if label.shapes > 0}<span class="text-muted-foreground">{label.shapes} picture{label.shapes === 1 ? ' has' : 's have'} suggested shapes.</span>{/if}
        </span>
        {#if label.shapes > 0}<Button size="xs" variant="outline" onclick={() => data.annotateAmong(null, [...data.asked, { is: 'annotations', filter: { state: 'proposed', placed: true } }])} data-testid="label-shapes"><Shapes />Review the shapes</Button>{/if}
        {#if label.waiting > 0}<Button size="xs" disabled={!data.draft || data.busy !== null} onclick={() => label.rest()} data-testid="label-accept-rest">Accept {label.waiting}{@render key1('Enter', true)}</Button>{/if}
      </div>
    {/if}
    <div class="flex max-h-[46%] min-h-0 shrink-0 flex-col border-t px-2 py-1"><Options {data} {types} groups={['shown', 'suggest', 'many']} /></div>
  </div>
{/if}

{#snippet none()}
  <div data-testid="label-none">
    {#if label.show === 'bare'}<Empty title="Every picture has a label">Look through them again, or see what Check finds.</Empty>
    {:else if label.show === 'suggested'}<Empty title="Nothing is suggested">“Suggest labels” offers what can suggest something.</Empty>
    {:else}<Empty title="No matching pictures">Show all of them, or change the filter.</Empty>{/if}
  </div>
{/snippet}

{#snippet card(index: number, at: Row | undefined, box: { left: number; top: number; width: number; height: number })}
  {@const front = at !== undefined && at.id === label.id}
  {@const chosen = at !== undefined && (data.allSelected || data.selected.has(at.id))}
  {@const says = at ? label.suggested(at) : []}
  {@const given = at ? label.given(at) : []}
  <!-- The keys are the page's; a press is a help on top of them. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="absolute flex flex-col gap-0.5 rounded-xl p-1.5 {front ? 'bg-chosen' : 'hover:bg-accent'} {chosen ? 'ring-[1.5px] ring-primary' : ''} {says.length > 0 ? 'outline-[1.5px] -outline-offset-[1.5px] outline-primary/70 outline-dashed' : ''}"
    style:left="{box.left}px"
    style:top="{box.top}px"
    style:width="{box.width}px"
    style:height="{box.height}px"
    role="option"
    tabindex="-1"
    aria-selected={front || chosen}
    onclick={(e) => at && pick(e, index, at)}
    ondblclick={() => at && edit(at)}
    data-testid="data-sample"
    data-sample={at?.id}
  >
    {#if at}
      <div class="relative min-h-0 w-full flex-1 overflow-hidden rounded-lg">
        <DataThumb {data} row={at} />
        {#if at.state === 'needs_correction'}<span class="absolute top-1 left-1 rounded-full bg-warning px-1.5 text-2xs text-background">again</span>{/if}
        {#if label.shapesOf(at) > 0}<span class="absolute right-1 bottom-1 rounded-full bg-background/85 px-1.5 text-2xs text-primary" title="Suggested shapes">{label.shapesOf(at)} shape{label.shapesOf(at) === 1 ? '' : 's'}</span>{/if}
      </div>
      <span class="truncate px-0.5 text-2xs leading-4" title="{at.name} ({at.id})">{at.name}</span>
      <span class="flex items-center gap-1 px-0.5 text-2xs leading-4">
        {#if given.length > 0}{#each given.slice(0, 3) as id (id)}{@render dot(data.classes.get(id)?.color)}{/each}<span class="truncate">{given.map((id) => data.className(id)).join(', ')}</span>
        {:else}<span class="truncate text-muted-foreground">{labels.length > 0 ? 'No label' : (at.annotations ?? []).length > 0 ? `${at.annotations!.length} annotations` : 'Not annotated'}</span>{/if}
      </span>
      {#if says.length > 0}
        {@const s = says[0]!}
        <span class="flex h-5 items-center gap-1 px-0.5 text-2xs text-primary" data-testid="suggested-{at.id}" title="Suggested by {by(s)}">
          {@render dot(data.classes.get(s.class)?.color, true)}<span class="min-w-0 flex-1 truncate">{data.className(s.class)}{s.score == null ? '' : ` ${sure(s.score)}`}</span>
          <button class="grid size-5 place-items-center rounded-md hover:bg-chosen" title="It is (A)" aria-label="Accept {data.className(s.class)} for {at.name}" disabled={!data.draft} onclick={(e) => (e.stopPropagation(), label.accept(at))} data-testid="accept-{at.id}"><Check class="size-3" /></button>
          <button class="grid size-5 place-items-center rounded-md text-muted-foreground hover:bg-chosen hover:text-destructive" title="It is not (X)" aria-label="Not {data.className(s.class)} for {at.name}" disabled={!data.draft} onclick={(e) => (e.stopPropagation(), label.strike(at))} data-testid="strike-{at.id}"><X class="size-3" /></button>
        </span>
      {/if}
    {/if}
  </div>
{/snippet}

{#snippet one(at: Row)}
  {@const given = label.given(at)}
  {@const says = label.suggested(at)}
  <aside class="flex w-80 shrink-0 flex-col gap-2.5 overflow-y-auto border-l p-3" aria-label="The picture in front" data-testid="label-one" data-sample={at.id}>
    <button class="aspect-[4/3] w-full overflow-hidden rounded-xl bg-field" title="Open it in the annotation editor (E)" onclick={() => edit(at)}>
      {#if large?.id === at.id}<img src={large.url} alt={at.name} class="size-full object-contain" draggable="false" />{:else}<DataThumb {data} row={at} />{/if}
    </button>
    <p class="flex items-baseline gap-2">
      <b class="min-w-0 truncate" title={at.name}>{at.name}</b>
      {#if at.partition}<span class="shrink-0 text-muted-foreground">{data.overview!.header.partitions.find((p) => p.id === at.partition)?.name ?? at.partition}{locked ? ', locked' : ''}</span>{/if}
    </p>
    {#if labels.length > 0}
      <div class="flex flex-col gap-1" role="group" aria-label={several ? `What the ${data.selectedCount} selected are` : 'What it is'}>
        {#if several}<p class="text-muted-foreground">For the {data.selectedCount} selected pictures:</p>{/if}
        {#each labels as c, i (c.id)}
          {@const on = !several && given.includes(c.id)}
          {@const said = several ? undefined : says.find((s) => s.class === c.id)}
          <button class="flex h-8 shrink-0 items-center gap-2 rounded-lg px-3 text-left disabled:opacity-60 {on ? 'bg-chosen font-medium ring-[1.5px] ring-primary ring-inset' : said ? 'outline-[1.5px] -outline-offset-[1.5px] outline-primary/70 outline-dashed hover:bg-accent' : 'bg-field hover:bg-accent'}" aria-pressed={on} disabled={!data.draft || (!several && locked)} onclick={() => label.label(c.id)} data-testid="say-{c.id}">
            {@render dot(c.color)}<span class="min-w-0 flex-1 truncate">{c.name}</span>
            {#if said}<span class="font-normal text-muted-foreground">suggested{said.score == null ? '' : `, ${sure(said.score)}`}</span>{/if}
            {#if i < KEYS}{@render key1(String(i + 1))}{/if}
          </button>
        {/each}
        <button class="flex h-7 items-center rounded-lg px-3 text-left text-muted-foreground hover:bg-accent disabled:opacity-60" disabled={!data.draft || (!several && (locked || given.length === 0))} onclick={() => label.clear()} data-testid="say-none"><span class="flex-1">No label</span>{@render key1('0')}</button>
      </div>
      {#if says.length > 0}
        <div class="flex items-center gap-1.5" data-testid="label-says">
          <span class="min-w-0 flex-1 text-muted-foreground">Suggested by {by(says[0]!)}</span>
          <Button size="xs" variant="outline" disabled={label.held} onclick={() => label.accept()}>It is{@render key1('A')}</Button>
          <Button size="xs" variant="outline" disabled={label.held} onclick={() => label.strike()}>It is not{@render key1('X')}</Button>
        </div>
      {/if}
    {:else}
      <p class="ov-text text-muted-foreground">The classes of this dataset are drawn on the picture: {label.placed.map((c) => c.name).join(', ')}.</p>
    {/if}
    {#if locked}<p class="text-warning">Its partition is locked: its labels cannot be changed. <button class="underline" onclick={() => data.shows('partitions')}>Partitions</button></p>{/if}
    <div class="flex flex-wrap gap-1.5">
      <Button size="xs" variant={labels.length === 0 ? 'default' : 'outline'} onclick={() => edit(at)} data-testid="label-edit"><Shapes />{label.shapesOf(at) > 0 ? `Review ${label.shapesOf(at)} suggested shapes` : 'Annotation editor'}{@render key1('E')}</Button>
      <Button size="xs" variant="outline" aria-pressed={at.state === 'needs_correction'} disabled={label.held} onclick={() => label.again()} data-testid="label-again">{at.state === 'needs_correction' ? 'Looked at again' : 'Look at it again later'}{@render key1('R')}</Button>
    </div>
    <p class="mt-auto text-2xs text-muted-foreground">{@render key1('←')} {@render key1('→')} through the pictures{#if data.proposing.path}. Source: {fileName(data.proposing.path)}{/if}</p>
  </aside>
{/snippet}
