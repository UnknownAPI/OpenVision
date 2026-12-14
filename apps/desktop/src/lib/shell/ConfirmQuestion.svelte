<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import AskSheet from './AskSheet.svelte';
  import type { Doubt } from './confirm.svelte';

  let { doubt }: { doubt: Doubt } = $props();
</script>

<AskSheet label={doubt.question} testid="confirm" leave={() => doubt.answer(false)}>
  <h2 class="ov-text text-sm font-semibold whitespace-pre-wrap">{doubt.question}</h2>
  {#if doubt.about}<p class="ov-text whitespace-pre-wrap text-muted-foreground">{doubt.about}</p>{/if}
  <div class="flex justify-end gap-1.5">
    <Button size="xs" variant="outline" onclick={() => doubt.answer(false)} data-testid="confirm-no">Cancel</Button>
    <Button size="xs" variant={doubt.danger ? 'destructive' : 'default'} onclick={() => doubt.answer(true)} data-testid="confirm-yes">{doubt.action}</Button>
  </div>
</AskSheet>
