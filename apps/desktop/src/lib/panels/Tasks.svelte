<script lang="ts">
  // The Task Center (docs/tasks.md): a sign in the bar, there while something
  // works or has ended since one looked, and the list behind it. It can be
  // called with Ctrl K at any time.
  import { onMount } from 'svelte';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import { Popup } from '$lib/components/ui/popup';
  import { Button } from '$lib/components/ui/button';
  import { titled, words } from '$lib/data/show';
  import { fileName } from '$lib/format';
  import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
  import type { AppModel } from '$lib/state/app.svelte';
  import { isOver, type KnownTask } from '$lib/state/tasks.svelte';
  import '$lib/shell/results';

  let { model, below = false }: { model: AppModel; below?: boolean } = $props();
  const PAGE = 20;
  const tasks = $derived(model.tasks);
  let chosen = $state<string | null>(null);
  let most = $state(PAGE);
  let which = $state<'all' | 'failed'>('all');
  let at = $state<HTMLElement | null>(null);
  onMount(() => tasks.follow());

  const badly = (t: TaskRecord) => t.status === 'failed' || t.status === 'interrupted';
  const over = $derived(tasks.all.filter((t) => isOver(t.task) && (which === 'all' || badly(t.task))));
  const ended = $derived(tasks.all.filter((t) => tasks.news.includes(t.key)));
  /** One running: how far it is, else how many. */
  const sign = $derived.by(() => {
    const [first, ...more] = tasks.active;
    if (first) {
      const { done, of } = first.task.progress;
      return more.length > 0 ? `${tasks.active.length} in the background` : of > 0 ? `${first.task.title}, ${done} of ${of}` : first.task.title;
    }
    const [last, ...others] = ended;
    if (!last) return 'No background tasks';
    return others.length > 0 ? `${ended.length} tasks finished` : `${last.task.title}: ${words(last.task.status)}`;
  });

  function lasted(seconds: number): string {
    const s = Math.round(seconds);
    return s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min ${s % 60} s` : `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  }
  const when = (date: string) => new Date(date).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'medium' });
  function far(t: TaskRecord): string {
    const { done, of, stage } = t.progress;
    return [of > 0 ? `${done} of ${of}` : '', stage ?? '', t.waits_for ? `waits for ${t.waits_for}` : '', t.seconds >= 1 ? lasted(t.seconds) : ''].filter(Boolean).join(' · ');
  }
</script>

{#snippet one(known: KnownTask)}
  {@const t = known.task}
  {@const leads = tasks.leads(known)}
  <li class="rounded-lg px-2 py-1.5 {chosen === known.key ? 'bg-accent' : 'hover:bg-accent'}" data-testid="task-{t.id}" data-status={t.status}>
    <div class="flex items-center gap-2">
      {#if badly(t)}<CircleX class="size-3.5 shrink-0 text-destructive" />{:else if t.status === 'completed'}<CircleCheck class="size-3.5 shrink-0 text-success" />{:else if isOver(t)}<CircleX class="size-3.5 shrink-0 text-muted-foreground" />{:else}<LoaderCircle class="size-3.5 shrink-0 text-primary {t.status === 'queued' || t.status === 'waiting' ? '' : 'animate-spin motion-reduce:animate-none'}" />{/if}
      <button class="min-w-0 flex-1 text-left" aria-expanded={chosen === known.key} onclick={() => (chosen = chosen === known.key ? null : known.key)}>
        <span class="block truncate">{t.title}</span>
        <span class="block truncate text-[11px] text-muted-foreground">{t.status === 'cancelling' ? 'Stopping' : titled(t.status)}{far(t) ? ` · ${far(t)}` : ''}</span>
      </button>
      {#if leads}<Button size="xs" variant="ghost" onclick={() => tasks.go(known)} data-testid="task-go-{t.id}">{leads.to.name}</Button>{/if}
      {#if !isOver(t) && t.status !== 'cancelling'}<Button size="xs" variant="ghost" onclick={() => tasks.stop(known)} data-testid="task-stop-{t.id}">Stop</Button>{/if}
    </div>
    {#if t.progress.of > 0 && !isOver(t)}<progress class="mt-1 block h-1 w-full" max={t.progress.of} value={t.progress.done} aria-label="How far {t.title} is"></progress>{/if}
    {#if t.failure}<p class="ov-text mt-1 ml-5.5 text-[11px] text-destructive">{t.failure.message}</p>{/if}
    {#if t.status === 'interrupted'}<p class="ov-text mt-1 ml-5.5 text-[11px] text-muted-foreground">The application ended before this task finished. Completed work is kept{leads ? ' and can be resumed in its studio' : ''}.</p>{/if}
    {#if chosen === known.key}
      <dl class="mt-1 ml-5.5 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 text-[11px]" data-testid="task-details">
        {#each [['Type', t.kind], ['Subject', t.subject], ['Started', when(t.started ?? t.created)], ['Ended', t.ended ? when(t.ended) : null], ['Started by', `${t.by.name || 'not recorded'}${t.by.agent ? ' (program)' : ''}`], ['Runs in', `${t.program.name}, process ${t.program.process}`], ['Backend', t.needs.backend], ['Memory', t.needs.memory_mb ? `${t.needs.memory_mb} MiB expected` : null], ['Error code', t.failure?.code]] as [what, value] (what)}
          {#if value}<dt class="text-muted-foreground">{what}</dt><dd class="truncate" title={value}>{value}</dd>{/if}
        {/each}
      </dl>
    {/if}
  </li>
{/snippet}

{#if tasks.active.length > 0 || ended.length > 0 || tasks.open}
  <span class="relative min-w-0" bind:this={at}>
    <button class="flex h-7 max-w-56 items-center gap-1.5 rounded-md px-2 text-xs hover:bg-accent" aria-expanded={tasks.open} title="Background tasks" onclick={() => tasks.show(!tasks.open)} data-testid="tasks-open">
      {#if tasks.active.length > 0}<LoaderCircle class="size-3.5 shrink-0 animate-spin text-primary motion-reduce:animate-none" />{:else if ended.some((t) => badly(t.task))}<CircleX class="size-3.5 shrink-0 text-destructive" />{:else if ended.length > 0}<CircleCheck class="size-3.5 shrink-0 text-success" />{/if}
      <span class="truncate">{sign}</span>
    </button>
    {#if tasks.open}
      <Popup anchor={at ?? undefined} side={below ? 'below' : 'above'} align="end" role="dialog" label="Background tasks" class="w-[26rem]" testid="tasks" onclose={() => tasks.show(false)}><div class="flex max-h-[min(32rem,70vh)] flex-col">
        <div class="min-h-0 overflow-y-auto p-1.5">
          {#if tasks.active.length > 0}
            <ul aria-label="At work" data-testid="tasks-active">{#each tasks.active as t (t.key)}{@render one(t)}{/each}</ul>
          {/if}
          {#if tasks.all.some((t) => isOver(t.task))}
            <div class="flex items-center gap-2 px-2 pt-2 pb-1 text-[11px] text-muted-foreground">
              <span class="flex-1">Finished</span>
              {#if which === 'failed' || tasks.all.some((t) => badly(t.task))}
                <button class="rounded-md px-1.5 hover:bg-accent" aria-pressed={which === 'failed'} class:text-primary={which === 'failed'} onclick={() => (which = which === 'all' ? 'failed' : 'all')} data-testid="tasks-failed">Failures only</button>
              {/if}
            </div>
            <ul aria-label="Ended" data-testid="tasks-over">{#each over.slice(0, most) as t (t.key)}{@render one(t)}{/each}</ul>
            {#if over.length > most}<button class="px-2 py-1 text-[11px] text-muted-foreground underline" onclick={() => (most += PAGE)}>{over.length - most} more</button>{/if}
          {:else if tasks.active.length === 0}
            <p class="ov-text p-2 text-muted-foreground">No background tasks. Imports, evaluations, optimizations, trainings, recordings and calibrations are listed here.</p>
          {/if}
        </div>
        <p class="ov-text shrink-0 border-t px-3 py-1.5 text-[11px] text-muted-foreground">Tasks stop when their application closes{tasks.all.some((t) => t.folder) ? `. Datasets keep their list: ${[...new Set(tasks.all.flatMap((t) => (t.folder ? [fileName(t.folder)] : [])))].join(', ')}` : ''}.</p>
      </div></Popup>
    {/if}
  </span>
{/if}
