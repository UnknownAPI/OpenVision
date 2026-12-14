<script lang="ts">
  // The Dataset Studio: images with what is known of them, versions that
  // never change, and what workflows make of them. A view of the dataset
  // and evaluation service the command line and agents use too.
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import { fileName } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import type { DataTab } from '$lib/state/data.svelte';
  import DataAnnotate from './DataAnnotate.svelte';
  import DataAssist from './DataAssist.svelte';
  import DataEvaluate from './DataEvaluate.svelte';
  import DataHome from './DataHome.svelte';
  import DataQuality from './DataQuality.svelte';
  import DataSamples from './DataSamples.svelte';
  import DataSetup from './DataSetup.svelte';

  import TrainStudio from '$lib/train/TrainStudio.svelte';

  let { model }: { model: AppModel } = $props();
  const data = $derived(model.data);
  const overview = $derived(data.overview);

  const tabs: { id: DataTab; title: string }[] = [
    { id: 'samples', title: 'Samples' },
    { id: 'annotate', title: 'Annotate' },
    { id: 'assist', title: 'Proposals' },
    { id: 'setup', title: 'Classes, partitions, files' },
    { id: 'quality', title: 'Quality' },
    { id: 'evaluate', title: 'Evaluate' },
    { id: 'train', title: 'Train' },
  ];

  let freezing = $state(false);
  let message = $state('');
  let allowErrors = $state(false);
  let manage = $state(false);
  async function freeze(): Promise<void> {
    const made = await data.freeze(message, allowErrors, manage);
    if (made === null) return;
    freezing = false;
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
  <header class="flex h-9 shrink-0 items-center gap-1 border-b bg-panel px-2">
    <span class="font-semibold">Dataset Studio</span>
    {#if overview}
      <span class="max-w-56 truncate" title={overview.path} data-testid="data-name">{overview.header.name || fileName(overview.path)}</span>
      <select class="ov-select" aria-label="Version shown" data-testid="data-version" value={data.version ?? ''} onchange={(e) => data.show(e.currentTarget.value || null)}>
        <option value="">draft{overview.changed ? ' (changed)' : ''}</option>
        {#each [...overview.versions].reverse() as v (v.id)}<option value={v.id}>{v.id} · {v.message || v.created.slice(0, 10)}</option>{/each}
      </select>
      <Button variant="ghost" size="icon-xs" aria-label="Undo" title={overview.undo ? `Undo: ${overview.undo} (Ctrl+Z)` : 'Nothing to undo'} disabled={!data.draft || !overview.undo} onclick={() => data.undo()} data-testid="data-undo"><Undo2 /></Button>
      <Button variant="ghost" size="icon-xs" aria-label="Redo" title={overview.redo ? `Redo: ${overview.redo} (Ctrl+Y)` : 'Nothing to redo'} disabled={!data.draft || !overview.redo} onclick={() => data.redo()} data-testid="data-redo"><Redo2 /></Button>
      <Button variant="outline" size="xs" disabled={!data.draft || !overview.changed || data.busy !== null} title="Make the draft a version, which never changes again" onclick={() => (freezing = !freezing)} data-testid="data-freeze">Freeze a version…</Button>
      <Button variant="ghost" size="xs" onclick={() => data.close()} data-testid="data-close">Close</Button>
    {/if}
    {#if data.busy}
      <span data-testid="data-busy">{data.busy.label}{data.busy.total > 0 ? ` ${data.busy.done} of ${data.busy.total}` : '…'}</span>
      <Button variant="destructive" size="xs" disabled={data.stopping !== null} title={data.stopping !== null ? 'Asked to stop. What computes right now ends first; nothing more is begun' : undefined} onclick={() => data.cancel()} data-testid="data-cancel">{data.stopping !== null ? 'Stopping…' : 'Cancel'}</Button>
    {/if}
    <label class="ml-auto flex items-center gap-1 text-muted-foreground" title="Recorded with every change and annotation you make">
      as <input class="ov-select w-28" value={data.author} onchange={(e) => data.setAuthor(e.currentTarget.value)} aria-label="Your name" data-testid="data-author" />
    </label>
    <Button variant="outline" size="xs" onclick={() => data.leave()} data-testid="data-leave">Back to the workflow</Button>
  </header>

  {#if freezing && overview}
    <form
      class="flex shrink-0 flex-wrap items-center gap-2 border-b bg-panel px-3 py-1.5"
      onsubmit={(e) => {
        e.preventDefault();
        void freeze();
      }}
    >
      <label class="flex min-w-60 flex-1 items-center gap-1">What is in it <input class="ov-select flex-1" bind:value={message} data-testid="data-freeze-message" /></label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={manage} />copy linked images into the dataset</label>
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={allowErrors} />although checks find errors</label>
      <Button size="xs" type="submit" disabled={message.trim() === ''} data-testid="data-freeze-do">Freeze</Button>
      <Button variant="ghost" size="xs" onclick={() => (freezing = false)}>Cancel</Button>
    </form>
  {/if}
  {#if data.error}
    <div class="ov-text flex shrink-0 items-start gap-2 border-b border-destructive/40 bg-destructive/10 px-3 py-1 text-destructive" role="alert" data-testid="data-error">
      <span class="min-w-0 flex-1">{data.error.message} <span class="font-mono text-[10px] opacity-70">[{data.error.kind}]</span></span>
      <button aria-label="Dismiss" onclick={() => (data.error = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if data.notice ?? overview?.notices[0]}
    <div class="ov-text flex shrink-0 items-center gap-2 border-b bg-accent/40 px-3 py-1" role="status" data-testid="data-notice">
      <span class="min-w-0 flex-1 truncate">{data.notice ?? overview?.notices.join(' ')}</span>
      {#if data.notice}<button aria-label="Dismiss" onclick={() => (data.notice = null)}><X class="size-3.5" /></button>{/if}
    </div>
  {/if}

  {#if !overview}
    <DataHome {data} />
  {:else}
    <div class="flex shrink-0 border-b bg-panel" role="tablist" aria-label="Dataset">
      {#each tabs as t (t.id)}
        <button
          role="tab"
          aria-selected={data.tab === t.id}
          class="border-b-2 px-3 py-1.5 {data.tab === t.id ? 'border-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}"
          onclick={() => (data.tab = t.id)}
          data-testid="data-tab-{t.id}">{t.title}</button
        >
      {/each}
      {#if !data.draft}<span class="ml-auto self-center px-3 text-muted-foreground" data-testid="data-frozen">{data.version} is frozen: looking only</span>{/if}
    </div>
    <div class="min-h-0 flex-1" role="tabpanel">
      {#if data.tab === 'samples'}<DataSamples {data} />
      {:else if data.tab === 'annotate'}<DataAnnotate {data} types={model.types} />
      {:else if data.tab === 'assist'}<DataAssist {data} types={model.types} />
      {:else if data.tab === 'setup'}<DataSetup {data} types={model.types} />
      {:else if data.tab === 'quality'}<DataQuality {data} />
      {:else if data.tab === 'evaluate'}<DataEvaluate {data} types={model.types} />
      {:else}<TrainStudio {data} />{/if}
    </div>
  {/if}
</section>
