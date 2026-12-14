<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  let { calm = false }: { calm?: boolean } = $props();
  import { shell } from './shell.svelte';
  const now = $derived(shell.tasks.filter((t) => t.state === 'working' || t.state === 'stopping'));
</script>
<div class="holder">
  <button class="told" aria-expanded={shell.tasksOpen} onclick={() => (shell.tasksOpen = !shell.tasksOpen)} data-testid="tasks" title={now[0] ? undefined : "Nothing running"} aria-label={now[0] ? undefined : "Nothing running"}>
    {#if now[0]}<i class="bar"><i style:scale="{now[0].part / now[0].of} 1"></i></i>{now[0].state === 'stopping' ? 'Stopping…' : `${now[0].part} of ${now[0].of}`}{:else}<Check size={14} />{#if !calm}Nothing running{/if}{/if}
  </button>
  {#if shell.tasksOpen}
    <div class="float list" data-testid="task-list">
      <div class="head">Work in the background</div>
      {#each shell.tasks as t (t.id)}
        <div class="task">
          <div class="grow"><button class="name cut" onclick={() => { shell.open(t.leads); shell.tasksOpen = false; }}>{t.name}</button>
            <div class="quiet">{t.state === 'working' ? `${t.part} of ${t.of} pictures` : t.state === 'stopping' ? 'Stopping after the picture in progress' : t.state === 'stopped' ? `Stopped after ${t.part} of ${t.of}` : `Done, ${t.of} pictures`}</div>
            {#if t.state === 'working' || t.state === 'stopping'}<i class="bar wide"><i style:scale="{t.part / t.of} 1"></i></i>{/if}
          </div>
          {#if t.state === 'working'}<button class="btn" onclick={() => shell.stop(t.id)}>Stop</button>{/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
<style>
  .holder { position: relative; }
  .told { display: flex; align-items: center; gap: 6px; padding: 0 8px; height: 28px; border-radius: var(--r-2); color: var(--text-2); } .told:hover { background: var(--hover); }
  .bar { display: inline-block; width: 46px; height: 3px; border-radius: 2px; background: var(--active); overflow: hidden; } .bar.wide { width: 100%; margin-top: 6px; } .bar > i { display: block; height: 100%; background: var(--accent); transform-origin: 0 0; }
  .list { position: absolute; right: 0; bottom: 42px; width: 320px; z-index: 60; padding-bottom: 6px; animation: up var(--m-menu) var(--ease-out); }
  .task { display: flex; gap: 10px; align-items: center; padding: 7px 14px; } .name:hover { color: var(--accent); }
  @keyframes up { from { opacity: 0; translate: 0 5px; } }
</style>
