<script lang="ts">
  // A shape was put on a picture nothing relates to the one it was drawn on.
  // What is not known is said, and a person says what may be assumed. What is
  // assumed is written down with the annotation it becomes.
  import { Button } from '$lib/components/ui/button';
  import AskSheet from './AskSheet.svelte';
  import type { Assumption } from '$lib/bindings/Assumption';
  import type { Question } from '$lib/graph/forms.svelte';

  let { question }: { question: Question } = $props();
  const picture = $derived(question.form.picture);
  const problem = $derived(question.problem.charAt(0).toUpperCase() + question.problem.slice(1) + (/[.?!]$/.test(question.problem) ? '' : '.'));
  const ways = $derived<Record<Assumption, { title: string; about: string }>>({
    same_pixels: { title: 'Same pixel coordinates', about: `Both images are ${picture.width} × ${picture.height}. Use this for a fixed camera and consistently positioned parts.` },
    whole_picture: { title: 'Same scene at a different resolution', about: 'Coordinates are scaled with the image size.' },
    same_frame: { title: `“${picture.frame}” is the same frame in both images`, about: 'Coordinates are kept unchanged.' },
  });
</script>

<AskSheet label="Transfer shape" testid="shape-question" leave={() => question.answer(null)}>
  <h2 class="text-sm font-semibold">{question.choices.length > 0 ? 'Confirm transfer' : 'Shape cannot be transferred'}</h2>
  <p class="ov-text"><b class="font-medium">{question.name}</b> was drawn on {question.form.from}, and {question.onto} {question.choices.length > 0 ? 'is of another picture' : 'does not take it'}.</p>
  <p class="ov-text text-muted-foreground" data-testid="shape-problem">{problem}</p>
  {#each question.choices as choice (choice)}
    <button class="way" onclick={() => question.answer(choice)} data-testid="assume-{choice}">
      <span class="font-medium">{ways[choice].title}</span>
      <span class="text-muted-foreground">{ways[choice].about}</span>
    </button>
  {/each}
  <Button class="self-end" size="xs" variant="ghost" onclick={() => question.answer(null)} data-testid="assume-nothing">{question.choices.length > 0 ? 'Leave it' : 'Close'}</Button>
</AskSheet>

<style>
  .way {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    border-radius: var(--radius-lg);
    background: var(--field);
    text-align: left;
  }
  .way:hover {
    background: var(--accent);
  }
</style>
