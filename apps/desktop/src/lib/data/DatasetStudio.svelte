<script lang="ts">
  // The Dataset Studio: images with what is known of them, versions that
  // never change, and what workflows make of them. A view of the dataset
  // and evaluation service the command line and agents use too.
  import { Select } from '$lib/components/ui/select';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import type { DataPlace, DataTab } from '$lib/state/data.svelte';
  import DataAnnotate from './DataAnnotate.svelte';
  import DataCheck from './DataCheck.svelte';
  import DataEvaluate from './DataEvaluate.svelte';
  import DataHome from './DataHome.svelte';
  import DataLabel from './DataLabel.svelte';
  import DataSamples from './DataSamples.svelte';
  import DataSetup from './DataSetup.svelte';
  import Journey from './Journey.svelte';
  import More from './More.svelte';
  import { foundIn, toLookAt } from './findings';

  import TrainStudio from '$lib/train/TrainStudio.svelte';

  let { model }: { model: AppModel } = $props();
  const data = $derived(model.data);
  const overview = $derived(data.overview);

  /** The work, in its order. */
  const tabs: { id: DataTab; title: string }[] = [
    { id: 'setup', title: 'Set up' },
    { id: 'label', title: 'Label' },
    { id: 'check', title: 'Check' },
    { id: 'train', title: 'Train' },
    { id: 'evaluate', title: 'Evaluate' },
  ];
  /** Looked into from everywhere: every sample as a table, and the editor. */
  const views: { id: DataTab; title: string }[] = [
    { id: 'samples', title: 'Samples' },
    { id: 'annotate', title: 'Annotate' },
  ];
  // How much waits is counted again after a change; in full where it is shown.
  $effect(() => {
    void [overview?.path, overview?.revision, data.version, JSON.stringify(data.asked), data.tab === 'label'];
    if (overview) untrack(() => void data.label.count(data.tab === 'label'));
  });
  const journey = (step: string) => data.journey?.steps.find((s) => s.step === step && s.standing === 'open')?.count ?? 0;
  /** What waits in each part, and what that is. */
  const waits = $derived<Partial<Record<DataTab, { n: number; what: string }>>>({
    setup: { n: data.wants.length, what: 'missing before anything can be labelled' },
    label: { n: data.label.counts.bare ?? 0, what: 'pictures without a label' },
    check: { n: toLookAt(foundIn(data.reports, (id) => id)).length, what: 'things to look at' },
    train: { n: journey('improve'), what: 'chosen samples to look at' },
    evaluate: { n: journey('evaluate') > 0 ? 1 : 0, what: 'version to evaluate' },
  });

  /** The part one came from, with what was looked at there. */
  function cameFrom(p: DataPlace): string {
    const about = p.tab === 'evaluate' ? (p.evaluate.part === 'search' ? p.evaluate.search : p.evaluate.study) : p.tab === 'train' ? p.train.about : p.tab === 'annotate' ? p.annotate : null;
    return `${[...tabs, ...views].find((t) => t.id === p.tab)!.title}${about ? ` · ${about}` : ''}`;
  }
  function goOn(to: 'train' | 'evaluate', version: string): void {
    data.notice = null;
    data.made = null;
    data.go(to);
    if (to === 'train') {
      data.train.view = 'new';
      void data.train.begin(version);
    } else {
      data.evaluate.about = version;
      data.evaluate.part = 'new';
    }
  }

  let message = $state('');
  let allowErrors = $state(false);
  let manage = $state(false);
  async function freeze(): Promise<void> {
    const made = await data.freeze(message, allowErrors, manage);
    if (made === null) return;
    data.freezing = false;
    message = '';
  }

  function keydown(event: KeyboardEvent): void {
    const at = event.target;
    if (at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement || at instanceof HTMLSelectElement) return;
    if (!(event.ctrlKey || event.metaKey) || !overview || !data.draft) return;
    const key = event.key.toLowerCase();
    if (key === 'z') void (event.shiftKey ? data.redo() : data.undo());
    else if (key === 'y') void data.redo();
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="flex min-h-0 flex-1 flex-col text-xs" aria-label="Dataset Studio" data-testid="dataset-studio">
  <header class="flex min-h-12 shrink-0 flex-wrap items-center gap-x-2 gap-y-1 px-3 py-1.5">
    {#if overview}
      <span class="max-w-48 truncate text-sm font-semibold" title={overview.path} data-testid="data-name">{overview.header.name || fileName(overview.path)}</span>
      <Select class="max-w-44" aria-label="Version shown" title="Only the draft can be edited; frozen versions are read-only" data-testid="data-version" value={data.version ?? ''} onchange={(e) => data.show(e.currentTarget.value || null)}>
        <option value="">draft{overview.changed ? ' (changed)' : ''}</option>
        {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id}>{v.id} · {v.message || v.created.slice(0, 10)}</option>{/each}
      </Select>
      <div class="ov-pick" role="tablist" aria-label="Dataset">
        {#each tabs as t (t.id)}
          {@const w = waits[t.id]}
          <button role="tab" aria-selected={data.tab === t.id} onclick={() => data.go(t.id)} title={w && w.n > 0 ? `${w.n} ${w.what}` : undefined} data-testid="data-tab-{t.id}">{t.title}{#if w && w.n > 0}<span class="ml-1 opacity-60 tabular-nums" data-testid="data-waits-{t.id}">{w.n}</span>{/if}</button>
        {/each}
      </div>
      <div class="flex gap-0.5" role="group" aria-label="Look into">
        {#each views as t (t.id)}<button class="h-6.5 rounded-lg px-2 {data.tab === t.id ? 'bg-chosen font-medium' : 'text-muted-foreground hover:bg-accent hover:text-foreground'}" aria-current={data.tab === t.id ? 'page' : undefined} onclick={() => data.go(t.id)} data-testid="data-tab-{t.id}">{t.title}</button>{/each}
      </div>
      {#if data.before && data.tab !== 'samples'}<Button variant="ghost" size="xs" title="Return to where you left it" onclick={() => data.back()} data-testid="data-back"><ArrowLeft />{cameFrom(data.before)}</Button>{/if}
      {#if !data.draft}<span class="text-muted-foreground" data-testid="data-frozen">{data.version} is frozen: looking only</span>{/if}
    {:else}
      <span class="text-sm font-semibold">Datasets</span>
    {/if}
    <div class="ml-auto flex items-center gap-1">
      {#if data.asking > 0 && !data.busy}<span class="ov-late text-muted-foreground" role="status" data-testid="data-asking">Loading dataset…</span>{/if}
      {#if data.busy}
        <span data-testid="data-busy">{data.busy.label}{data.busy.total > 0 ? ` ${data.busy.done} of ${data.busy.total}` : '…'}</span>
        <Button variant="destructive" size="xs" disabled={data.stopping !== null} title={data.stopping !== null ? 'Stopping after the current computation' : undefined} onclick={() => data.cancel()} data-testid="data-cancel">{data.stopping !== null ? 'Stopping…' : 'Cancel'}</Button>
      {/if}
      {#if overview}
        <Journey {data} />
        <Button variant="ghost" size="icon-sm" aria-label="Undo" title={overview.undo ? `Undo: ${overview.undo} (Ctrl+Z)` : 'Nothing to undo'} disabled={!data.draft || !overview.undo} onclick={() => data.undo()} data-testid="data-undo"><Undo2 /></Button>
        <Button variant="ghost" size="icon-sm" aria-label="Redo" title={overview.redo ? `Redo: ${overview.redo} (Ctrl+Y)` : 'Nothing to redo'} disabled={!data.draft || !overview.redo} onclick={() => data.redo()} data-testid="data-redo"><Redo2 /></Button>
        <Button variant="outline" size="xs" disabled={!data.draft || !overview.changed || data.busy !== null} title={overview.changed ? 'Freeze the draft as a read-only version' : 'The draft has no changes since the last version'} aria-expanded={data.freezing} onclick={() => (data.freezing = !data.freezing)} data-testid="data-freeze">Freeze…</Button>
      {/if}
      <More testid="data-more" stays>
        <label class="flex flex-col gap-1 px-2 pt-1 pb-2 text-muted-foreground" title="Recorded with every change you make">Author
          <input class="ov-field w-full text-foreground" value={data.author} onchange={(e) => data.setAuthor(e.currentTarget.value)} aria-label="Author" data-testid="data-author" />
        </label>
        {#if overview}<button onclick={() => data.close()} data-testid="data-close">Close dataset</button>{/if}
        <button onclick={() => data.leave()} data-testid="data-leave">Return to the workflow</button>
      </More>
    </div>
  </header>

  {#if data.freezing && overview}
    <form
      class="mx-3 mb-2 flex shrink-0 flex-wrap items-center gap-3 rounded-lg bg-field px-3 py-2"
      onsubmit={(e) => {
        e.preventDefault();
        void freeze();
      }}
    >
      <label class="flex min-w-60 flex-1 items-center gap-1">Description <input class="ov-field flex-1" bind:value={message} data-testid="data-freeze-message" /></label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={manage} />Copy linked images into the dataset</label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={allowErrors} />Freeze despite errors in the rule checks</label>
      <Button size="xs" type="submit" disabled={message.trim() === ''} data-testid="data-freeze-do">Freeze</Button>
      <Button variant="ghost" size="xs" onclick={() => (data.freezing = false)}>Cancel</Button>
    </form>
  {/if}
  {#if data.error}
    <div class="ov-text flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1 text-destructive" role="alert" data-testid="data-error">
      <span class="min-w-0 flex-1">{data.error.message} <span class="font-mono text-2xs opacity-70">[{data.error.kind}]</span></span>
      <button aria-label="Dismiss" onclick={() => (data.error = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if data.notice ?? overview?.notices[0]}
    <div class="ov-text flex shrink-0 items-center gap-2 border-b bg-accent/40 px-3 py-1" role="status" data-testid="data-notice">
      <span class="min-w-0 flex-1 truncate">{data.notice ?? overview?.notices.join(' ')}</span>
      {#if data.notice && data.made}
        {@const version = data.made}
        <Button size="xs" variant="outline" onclick={() => goOn('train', version)} data-testid="made-train">Train a model</Button>
        <Button size="xs" variant="outline" onclick={() => goOn('evaluate', version)} data-testid="made-evaluate">Evaluate</Button>
      {/if}
      {#if data.notice}<button aria-label="Dismiss" onclick={() => ((data.notice = null), (data.made = null))}><X class="size-3.5" /></button>{/if}
    </div>
  {/if}

  {#if !overview}
    <DataHome {data} />
  {:else}
    <div class="min-h-0 flex-1" role="tabpanel" aria-label={[...tabs, ...views].find((t) => t.id === data.tab)?.title}>
      {#if data.tab === 'samples'}<DataSamples {data} />
      {:else if data.tab === 'annotate'}<DataAnnotate {data} types={model.types} />
      {:else if data.tab === 'setup'}<DataSetup {data} types={model.types} />
      {:else if data.tab === 'label'}<DataLabel {data} types={model.types} />
      {:else if data.tab === 'check'}<DataCheck {data} types={model.types} />
      {:else if data.tab === 'evaluate'}<DataEvaluate {data} types={model.types} />
      {:else}<TrainStudio {data} />{/if}
    </div>
  {/if}
</section>
