<script lang="ts">
  // Deleting a class that is used: what becomes of its annotations.
  import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
  import { Button } from '$lib/components/ui/button';
  import { Select } from '$lib/components/ui/select';
  import AskSheet from '$lib/shell/AskSheet.svelte';

  let { cls, classes, used, answer }: { cls: ClassDefinition; classes: readonly ClassDefinition[]; used: number | null; /** `null`: it stays. Otherwise the class its annotations get; '' deletes them. */ answer: (to: string | null) => void } = $props();
  // What has no position cannot become what needs one, and the other way round.
  const others = $derived(classes.filter((c) => c.id !== cls.id && (c.role === 'label') === (cls.role === 'label')));
  let how = $state<'delete' | 'move'>('delete');
  let chosen = $state('');
  const to = $derived(chosen || (others[0]?.id ?? ''));
</script>

<AskSheet label="Delete the class {cls.name}?" testid="class-delete" leave={() => answer(null)}>
  <h2 class="text-sm font-semibold">Delete the class “{cls.name}”?</h2>
  {#if used === 0}
    <p class="text-muted-foreground">No annotation uses it. You can undo this.</p>
  {:else}
    <p class="text-muted-foreground">{used === null ? 'Annotations may use it.' : `${used === 1 ? '1 sample has' : `${used} samples have`} annotations of this class.`} Frozen versions keep them, and you can undo this.</p>
    <fieldset class="flex flex-col gap-2 py-1">
      <legend class="sr-only">Existing annotations</legend>
      <label class="flex items-center gap-2"><input type="radio" name="annotations" bind:group={how} value="delete" />Delete the annotations</label>
      {#if others.length > 0}
        <div class="flex items-center gap-2">
          <label class="flex items-center gap-2"><input type="radio" name="annotations" bind:group={how} value="move" data-testid="class-reassign" />Reassign them to</label>
          <Select value={to} onchange={(e) => ((chosen = e.currentTarget.value), (how = 'move'))} aria-label="New class of the annotations" data-testid="class-reassign-to">
            {#each others as c (c.id)}<option value={c.id} data-color={c.color}>{c.name}</option>{/each}
          </Select>
        </div>
      {/if}
    </fieldset>
  {/if}
  <div class="flex justify-end gap-1.5">
    <Button size="xs" variant="outline" onclick={() => answer(null)}>Cancel</Button>
    <Button size="xs" variant="destructive" onclick={() => answer(how === 'move' ? to : '')} data-testid="class-delete-yes">Delete class</Button>
  </div>
</AskSheet>
