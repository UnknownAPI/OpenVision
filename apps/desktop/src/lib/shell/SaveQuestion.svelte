<script lang="ts">
  // Something else would take the place of work that is in no file yet.
  import { Button } from '$lib/components/ui/button';
  import AskSheet from './AskSheet.svelte';
  import type { Unsaved } from './workbench.svelte';

  let { question }: { question: Unsaved } = $props();
</script>

<AskSheet label="Save the changes?" testid="save-question" leave={() => question.answer(null)}>
  <h2 class="text-sm font-semibold">Save the changes of {question.name}?</h2>
  <p class="ov-text text-muted-foreground">They are in no file yet. Without saving they are lost.</p>
  <div class="flex justify-end gap-1">
    <Button class="mr-auto" size="xs" variant="ghost" onclick={() => question.answer('lose')} data-testid="save-lose">Do not save</Button>
    <Button size="xs" variant="outline" onclick={() => question.answer(null)} data-testid="save-keep">Keep working</Button>
    <Button size="xs" onclick={() => question.answer('save')} data-testid="save-first">{question.model.doc?.path ? 'Save' : 'Save as…'}</Button>
  </div>
</AskSheet>
