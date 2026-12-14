<script lang="ts">
  // Two branches changed one workflow. What only one of them changed goes
  // together; what both changed, a person decides. The service refuses a
  // result that could not run.
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import { Button } from '$lib/components/ui/button';
  import type { Whose } from '$lib/bindings/Whose';
  import type { VersionsModel } from './versions.svelte';

  let { versions }: { versions: VersionsModel } = $props();
  const conflict = $derived(versions.conflict);
  const conflicts = $derived(conflict?.view.merge.conflicts ?? []);
  const open = $derived(conflicts.filter((c) => !versions.decided[c.id]).length);
  const SIDES: [Whose, string][] = [
    ['ours', 'Current'],
    ['theirs', 'Incoming'],
  ];
  const alone = $derived<[string, string[]][]>([
    ['Incoming changes, merged automatically', conflict?.view.theirs ?? []],
    ['Current changes, kept', conflict?.view.ours ?? []],
  ]);
</script>

{#if conflict}
  <header class="flex shrink-0 items-center gap-1 px-2 pb-1">
    <Button variant="ghost" size="icon-xs" aria-label="Back" title="Back without saving" onclick={() => (versions.conflict = null)} data-testid="conflict-back"><ArrowLeft /></Button>
    <span class="min-w-0 truncate font-semibold" title={conflict.path}>{conflict.path}</span>
  </header>
  <div class="ov-text min-h-0 flex-1 overflow-y-auto px-4 pb-4" data-testid="conflict">
    {#if versions.error}<p class="mb-1 rounded-md bg-field p-2 whitespace-pre-wrap text-destructive" role="alert" data-testid="versions-error">{versions.error}</p>{/if}
    {#each conflicts as c (c.id)}
      {@const [theirs, ours] = conflict.view.conflicts[c.id] ?? ['', '']}
      <fieldset class="mb-2 rounded-lg bg-field p-2" data-testid="conflict-{c.id}">
        <legend class="sr-only">{theirs}</legend>
        <p class="pb-1 text-[11px] text-muted-foreground">{c.why}</p>
        {#each SIDES as [whose, name] (whose)}
          <label class="flex items-start gap-1.5 py-0.5">
            <input class="mt-0.5 accent-primary" type="radio" name={c.id} value={whose} bind:group={versions.decided[c.id]} data-testid="{whose}-{c.id}" />
            <span class="min-w-0"><span class="text-muted-foreground">{name}:</span> {whose === 'ours' ? ours || 'without this change' : theirs}</span>
          </label>
        {/each}
      </fieldset>
    {:else}
      <p>No conflicts. Both branches changed different parts.</p>
    {/each}
    {#each alone as [title, all] (title)}
      {#if all.length > 0}
        <h3 class="pt-1 font-semibold">{title}</h3>
        <ul class="text-muted-foreground">
          {#each all as sentence, i (i)}<li>{sentence}</li>{/each}
        </ul>
      {/if}
    {/each}
    <Button class="mt-3" size="xs" disabled={open > 0} onclick={() => versions.resolve()} data-testid="resolve">{open > 0 ? `${open} conflict${open === 1 ? '' : 's'} left` : 'Save merged workflow'}</Button>
    <p class="pt-1 text-[11px] text-muted-foreground">The merged workflow opens for review. Run and check it before staging; a valid workflow is not necessarily correct.</p>
  </div>
{/if}
