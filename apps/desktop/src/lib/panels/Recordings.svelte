<script lang="ts">
  // Runs that were kept (docs/recordings.md): what happened, looked at
  // afterwards. Nothing is executed to show it, and what was not kept is
  // said, not reconstructed.
  import { untrack } from 'svelte';
  import type { Answers } from '$lib/bindings/workbench/Answers';
  import type { RecordingView } from '$lib/bindings/workbench/RecordingView';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TracePage } from '$lib/bindings/TracePage';
  import { Button } from '$lib/components/ui/button';
  import { formatDuration } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  const EVENTS = 100;

  let folder = $state<string | null>(null);
  let kept = $state.raw<RecordingView | null>(null);
  let page = $state.raw<TracePage | null>(null);
  let failed = $state(false);
  let at = $state.raw<Answers['moment'] | null>(null);
  let busy = $state(false);

  async function record(): Promise<void> {
    const to = await model.backend.data.pickTarget('run.ovrecording');
    if (to === null) return;
    busy = true;
    await model.attempt(async () => {
      await model.backend.recordWorkflow(to);
    });
    busy = false;
    if (!model.error) await open(to);
  }
  async function choose(): Promise<void> {
    const chosen = await model.backend.pickFolder();
    if (chosen !== null) await open(chosen);
  }
  async function open(path: string): Promise<void> {
    await model.attempt(async () => {
      kept = await model.backend.workbench({ op: 'recording', recording: path });
      folder = path;
      at = null;
      failed = kept.first_failure !== null;
      await events();
    });
  }
  $effect(() => {
    const wanted = model.recordingWanted;
    if (wanted === null) return;
    model.recordingWanted = null;
    void untrack(() => open(wanted));
  });
  async function events(after?: number): Promise<void> {
    if (folder === null) return;
    const query = { limit: EVENTS, ...(failed ? { status: 'failed' } : {}), ...(after === undefined ? {} : { after }) };
    const next = await model.backend.workbench({ op: 'events', recording: folder, query });
    page = after === undefined || page === null ? next : { ...next, events: [...page.events, ...next.events] };
  }
  async function moment(path?: string): Promise<void> {
    const recording = folder;
    if (recording === null) return;
    await model.attempt(async () => {
      at = await model.backend.workbench({ op: 'moment', recording, ...(path === undefined ? {} : { at: path }) });
    });
  }
</script>

<div class="mt-3 flex flex-col gap-2" data-testid="recordings">
  <div class="flex items-center gap-2">
    <Button size="xs" variant="outline" disabled={busy || !model.doc?.valid} title="Runs the workflow once and keeps what happened in a new folder" onclick={record} data-testid="record-run">Record a run…</Button>
    <Button size="xs" variant="ghost" onclick={choose} data-testid="open-recording">Open a recording…</Button>
  </div>
  {#if kept}
    <p data-testid="recording">
      {kept.workflow} · {new Date(kept.created * 1000).toLocaleString()} ·
      <span class:text-destructive={kept.status !== 'completed'}>{kept.status}</span> in {formatDuration(kept.duration_ns)} · {kept.events} events
    </p>
    <label class="flex items-center gap-1"><input type="checkbox" class="accent-primary" bind:checked={failed} onchange={() => void model.attempt(() => events())} />only what failed</label>
    <div class="max-h-40 overflow-auto border rounded-md">
      {#each page?.events ?? [] as e (e.id)}
        <button class="flex w-full gap-2 border-b px-1 text-left hover:bg-accent" onclick={() => moment(e.path)} data-testid="event-{e.path}">
          <span class="min-w-0 flex-1 truncate font-mono" style="padding-left:{e.depth * 8}px">{e.path}</span>
          <span class:text-destructive={e.status === 'failed'}>{e.status}</span>
          <span class="w-16 text-right text-muted-foreground">{formatDuration(e.inclusive_ns)}</span>
        </button>
      {:else}
        <p class="p-1 text-muted-foreground">{failed ? 'Nothing failed.' : 'No events.'}</p>
      {/each}
      {#if page?.next !== undefined}<Button size="xs" variant="ghost" onclick={() => model.attempt(() => events(page?.next))}>More ({page.total - page.events.length})</Button>{/if}
    </div>
    {#if at}
      <table class="text-left" data-testid="moment">
        <caption class="text-left text-[11px] font-semibold text-muted-foreground">What there was when it started, and what it made</caption>
        <tbody>
          {#each Object.entries(at.values) as [node, ports] (node)}
            {#each Object.entries(ports ?? {}) as [port, value] (port)}
              <tr class="border-b"><td class="px-1 font-mono whitespace-nowrap">{node}.{port}</td><td class="px-1">{#if value}<ValueView value={value.summary as ValueSummary} types={model.types} />{/if}</td></tr>
            {/each}
          {/each}
        </tbody>
      </table>
      {#if at.not_recorded.length > 0}<p class="text-muted-foreground">Not kept: the values of {at.not_recorded.join(', ')}.</p>{/if}
    {/if}
  {/if}
</div>
