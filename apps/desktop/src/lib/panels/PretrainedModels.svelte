<script lang="ts">
  // Optional pretrained models (fixtures/pretrained/manifest.json): nothing is
  // fetched before a person has seen licence, size, source and SHA-256 and
  // pressed Download. The service fetches, checks every file against its pinned
  // size and SHA-256, and deletes and refuses what differs (`download`).
  import { onMount } from 'svelte';
  import { toBackendError } from '$lib/backend/api';
  import type { DownloadOffer } from '$lib/bindings/workbench/DownloadOffer';
  import type { Downloaded } from '$lib/bindings/workbench/Downloaded';
  import { Button } from '$lib/components/ui/button';
  import AskSheet from '$lib/shell/AskSheet.svelte';
  import { join } from '$lib/shell/project.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { size } from '$lib/train/show';

  let { model, close }: { model: AppModel; close: () => void } = $props();
  const project = $derived(model.bench.project);
  let offers = $state.raw<DownloadOffer[] | null>(null);
  let chosen = $state.raw<DownloadOffer | null>(null);
  let busy = $state(false);
  let refused = $state<string | null>(null);
  let done = $state.raw<Downloaded | null>(null);
  const bytes = (offer: DownloadOffer) => offer.files.reduce((n, f) => n + f.bytes, 0);
  const target = (offer: DownloadOffer) => (project.folder === null ? null : join(project.folder, `pretrained/${offer.id}`));
  const host = (url: string) => {
    try {
      return new URL(url).host || url;
    } catch {
      return url;
    }
  };

  onMount(async () => {
    try {
      offers = await model.backend.workbench({ op: 'downloads' });
    } catch (error) {
      refused = toBackendError(error).message;
      offers = [];
    }
  });

  async function fetchIt(offer: DownloadOffer) {
    const folder = target(offer);
    if (folder === null) return;
    busy = true;
    refused = null;
    try {
      done = await model.backend.workbench({ op: 'download', id: offer.id, folder, licence: offer.licence });
      await project.load();
    } catch (error) {
      refused = toBackendError(error).message;
    } finally {
      busy = false;
    }
  }
</script>

<AskSheet label="Download a pretrained model" testid="pretrained" leave={() => !busy && close()}>
  {#if done && chosen}
    <h2 class="text-sm font-semibold">Downloaded and verified</h2>
    <p class="ov-text" data-testid="pretrained-done">
      {chosen.name}: {done.fetched.length} {done.fetched.length === 1 ? 'file' : 'files'} fetched{done.kept.length ? `, ${done.kept.length} already there` : ''}; every file matches its pinned SHA-256.
    </p>
    {#if done.model}<p class="ov-text break-all text-muted-foreground">{done.model}</p>{/if}
    <div class="flex justify-end gap-1.5">
      {#if done.model && project.inside(done.model)}<Button size="xs" variant="outline" onclick={() => (close(), void project.reveal(project.inside(done!.model!)!))}>Show in project</Button>{/if}
      <Button size="xs" onclick={close} data-testid="pretrained-close">Done</Button>
    </div>
  {:else if chosen}
    {@const offer = chosen}
    <h2 class="text-sm font-semibold">Download {offer.name}?</h2>
    <dl class="ov-text grid grid-cols-[auto_1fr] gap-x-3 gap-y-1" data-testid="pretrained-confirm">
      <dt class="text-muted-foreground">Licence</dt>
      <dd data-testid="pretrained-licence">{offer.licence}{#if offer.licence_notes}<span class="block text-muted-foreground">{offer.licence_notes}</span>{/if}</dd>
      <dt class="text-muted-foreground">Size</dt>
      <dd>{size(bytes(offer))} in {offer.files.length} {offer.files.length === 1 ? 'file' : 'files'}</dd>
      <dt class="text-muted-foreground">Source</dt>
      <dd>{offer.origin}{#if offer.redistribution}<span class="block text-muted-foreground">{offer.redistribution}</span>{/if}</dd>
    </dl>
    <ul class="flex max-h-40 flex-col gap-1 overflow-y-auto" data-testid="pretrained-files">
      {#each offer.files as file (file.name)}
        <li class="rounded-md bg-field px-2 py-1">
          <span class="font-medium">{file.name}</span> · {size(file.bytes)} · <span title={file.url}>{host(file.url)}</span>
          <span class="block font-mono text-2xs break-all text-muted-foreground select-all" title="SHA-256">SHA-256 {file.sha256}</span>
        </li>
      {/each}
    </ul>
    {#if target(offer)}
      <p class="ov-text text-muted-foreground">It goes to <span class="break-all">{target(offer)}</span>. Each file is checked against its SHA-256 before it is kept; one that differs is deleted.</p>
    {:else}
      <p class="ov-text text-warning">Open a project folder first: the model is saved in it.</p>
    {/if}
    {#if refused}<p class="ov-text text-destructive" role="alert" data-testid="pretrained-refused">{refused}</p>{/if}
    <div class="flex justify-end gap-1.5">
      <Button class="mr-auto" size="xs" variant="ghost" disabled={busy} onclick={() => ((chosen = null), (refused = null))}>Back</Button>
      <Button size="xs" variant="outline" disabled={busy} onclick={close}>Cancel</Button>
      <Button size="xs" disabled={busy || target(offer) === null} onclick={() => fetchIt(offer)} data-testid="pretrained-download">{busy ? 'Downloading and checking…' : 'Download'}</Button>
    </div>
  {:else}
    <h2 class="text-sm font-semibold">Pretrained models</h2>
    <p class="ov-text text-muted-foreground">Optional models for trying and verifying. Nothing is fetched until you confirm one.</p>
    {#if offers === null}<p class="text-muted-foreground">Loading…</p>{/if}
    {#if refused}<p class="ov-text text-destructive" role="alert">{refused}</p>{/if}
    <div class="flex max-h-72 flex-col gap-0.5 overflow-y-auto">
      {#each offers ?? [] as offer (offer.id)}
        <button class="rounded-md px-2 py-1 text-left hover:bg-accent" onclick={() => (chosen = offer)} data-testid="pretrained-{offer.id}">
          <span class="block font-medium">{offer.name}</span>
          <span class="block text-muted-foreground">{offer.task} · {size(bytes(offer))} · {offer.licence.split(' (')[0]}</span>
        </button>
      {/each}
    </div>
    <div class="flex justify-end"><Button size="xs" variant="outline" onclick={close}>Close</Button></div>
  {/if}
</AskSheet>
