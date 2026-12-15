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
  import { titled } from '$lib/data/show';
  import { formatDuration } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { stopWork, wasStopped } from '$lib/state/stoppable';

  let { model }: { model: AppModel } = $props();
  const EVENTS = 100;

  let folder = $state<string | null>(null);
  let kept = $state.raw<RecordingView | null>(null);
  let page = $state.raw<TracePage | null>(null);
  let failed = $state(false);
  let at = $state.raw<Answers['moment'] | null>(null);
  let busy = $state(false);
  /** Stop was asked for, and the recording has not ended yet. */
  let stopping = $state(false);
  /** The last recording was stopped: nothing was kept. */
  let stopped = $state(false);
  /** The event whose moment is shown. */
  let chosen = $state<string | null>(null);

  async function record(): Promise<void> {
    const to = await model.backend.data.pickTarget('run.ovrecording');
    if (to === null) return;
    busy = true;
    stopped = false;
    let recorded = false;
    await model.attempt(async () => {
      try {
        await model.backend.recordWorkflow(to);
        recorded = true;
      } catch (error) {
        if (!wasStopped(error)) throw error;
        stopped = true;
      }
    });
    [busy, stopping] = [false, false];
    if (recorded && !model.error) await open(to);
  }
  async function stop(): Promise<void> {
    stopping = true;
    if (!(await model.attempt(async () => void (await stopWork(model, 'workflow.record'))))) stopping = false;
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
      const next = await model.backend.workbench({ op: 'moment', recording, ...(path === undefined ? {} : { at: path }) });
      at = next;
      chosen = path ?? null;
    });
  }
</script>

<section class="@container mt-3" aria-label="Recorded runs" data-testid="recordings">
  <div class="flex flex-wrap items-center gap-1 pb-1">
    <h3 class="mr-2 font-semibold">Recorded runs</h3>
    <Button size="xs" variant="outline" disabled={busy || !model.doc?.valid} title={model.doc?.valid ? 'Run the workflow once and record the execution in a new folder' : 'Fix the problems of the workflow first'} onclick={record} data-testid="record-run">{busy ? 'Recording…' : 'Record a run…'}</Button>
    {#if busy}<Button size="xs" variant="ghost" disabled={stopping} title="Stops the recorded run; nothing is kept" onclick={stop} data-testid="record-stop">{stopping ? 'Stopping…' : 'Stop'}</Button>{/if}
    {#if stopped && !busy}<span class="text-muted-foreground" data-testid="record-stopped">Recording stopped. Nothing was kept.</span>{/if}
    <Button size="xs" variant="ghost" onclick={choose} data-testid="open-recording">Open recording…</Button>
  </div>
  {#if kept}
    <div class="flex flex-wrap items-center gap-x-2 pb-1">
      <p class="min-w-0 flex-1 truncate" title={folder} data-testid="recording">
        <span class="font-medium">{kept.workflow}</span> ·
        <span class={kept.status === 'completed' ? 'text-success' : 'text-destructive'}>{titled(kept.status)}</span> in {formatDuration(kept.duration_ns)} · {kept.events} events
        <span class="text-muted-foreground">· {new Date(kept.created * 1000).toLocaleString()}</span>
      </p>
      <label class="flex items-center gap-1.5"><input type="checkbox" bind:checked={failed} onchange={() => void model.attempt(() => events())} />Failures only</label>
    </div>
    <div class="grid gap-2 @xl:grid-cols-2">
      <div class="max-h-64 overflow-auto rounded-lg bg-field p-1">
        {#each page?.events ?? [] as e (e.id)}
          <button class="flex h-6 w-full items-center gap-2 rounded-md px-1.5 text-left hover:bg-accent {at && chosen === e.path ? 'bg-chosen' : ''}" aria-current={at && chosen === e.path} onclick={() => moment(e.path)} data-testid="event-{e.path}">
            <span class="min-w-0 flex-1 truncate font-mono" style="padding-left:{e.depth * 12}px" title={e.path}>{e.path}</span>
            <span class={e.status === 'failed' ? 'text-destructive' : 'text-muted-foreground'}>{titled(e.status)}</span>
            <span class="w-16 text-right text-muted-foreground tabular-nums">{formatDuration(e.inclusive_ns)}</span>
          </button>
        {:else}
          <p class="p-1 text-muted-foreground">{failed ? 'No failures in this run.' : 'No events recorded.'}</p>
        {/each}
        {#if page?.next !== undefined}<Button size="xs" variant="ghost" onclick={() => model.attempt(() => events(page?.next))}>Show {page.total - page.events.length} more</Button>{/if}
      </div>
      {#if at}
        <div class="min-w-0" data-testid="moment">
          {#if Object.keys(at.values).length > 0}
            <table class="w-full text-left">
              <tbody>
                {#each Object.entries(at.values) as [node, ports] (node)}
                  {#each Object.entries(ports ?? {}) as [port, value] (port)}
                    <tr class="border-b"><td class="py-1 pr-3 font-mono whitespace-nowrap">{node}.{port}</td><td class="py-1">{#if value}<ValueView value={value.summary as ValueSummary} types={model.types} />{/if}</td></tr>
                  {/each}
                {/each}
              </tbody>
            </table>
          {:else if at.not_recorded.length === 0}<p class="ov-text text-muted-foreground">No node of this graph had a value at this point.</p>
          {/if}
          {#if at.not_recorded.length > 0}<p class="ov-text pt-1 text-muted-foreground">Values not recorded: {at.not_recorded.join(', ')}.</p>{/if}
        </div>
      {:else}<p class="ov-text self-center text-center text-muted-foreground">Select an event to see the values at that moment. Nothing is run again.</p>{/if}
    </div>
  {/if}
</section>
