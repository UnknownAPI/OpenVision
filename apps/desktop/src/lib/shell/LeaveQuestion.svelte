<script lang="ts">
  // The window is to close, and something would be lost by it.
  import { Button } from '$lib/components/ui/button';
  import AskSheet from './AskSheet.svelte';
  import type { Leaving } from './confirm.svelte';

  let { question }: { question: Leaving & { answer: (what: 'save' | 'lose' | null) => void } } = $props();
</script>

<AskSheet label="Close OpenVision Studio?" testid="leave-question" leave={() => question.answer(null)}>
  <h2 class="text-sm font-semibold">{question.unsaved.length > 0 ? "Save changes before closing?" : "Close OpenVision Studio?"}</h2>
  {#if question.unsaved.length > 0}
    <div>
      <p class="text-muted-foreground">Unsaved changes in</p>
      <ul class="ov-text pt-1">{#each question.unsaved as name, i (i)}<li>{name}</li>{/each}</ul>
    </div>
  {/if}
  {#if question.working.length > 0}
    <div>
      <p class="text-muted-foreground">Still running; closing stops it</p>
      <ul class="ov-text pt-1">{#each question.working as name, i (i)}<li>{name}</li>{/each}</ul>
    </div>
  {/if}
  <div class="flex justify-end gap-1.5">
    <Button class="mr-auto" size="xs" variant="ghost" onclick={() => question.answer('lose')} data-testid="leave-lose">{question.unsaved.length > 0 ? "Don't save" : 'Stop and close'}</Button>
    <Button size="xs" variant="outline" onclick={() => question.answer(null)} data-testid="leave-keep">Cancel</Button>
    {#if question.unsaved.length > 0}<Button size="xs" onclick={() => question.answer('save')} title={question.unsaved.length > 1 ? 'Saves every workflow, then closes' : 'Saves, then closes'} data-testid="leave-save">{question.unsaved.length > 1 ? 'Save all' : 'Save'}</Button>{/if}
  </div>
</AskSheet>
