<script lang="ts">
  // What can suggest labels, each with what it would suggest and for how many
  // pictures. A source that has nothing to suggest says why.
  import FileText from '@lucide/svelte/icons/file-text';
  import Images from '@lucide/svelte/icons/images';
  import Shapes from '@lucide/svelte/icons/shapes';
  import Workflow from '@lucide/svelte/icons/workflow';
  import type { Component } from 'svelte';
  import { fileName } from '$lib/format';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { LabelModel } from '$lib/state/label.svelte';

  let { data }: { data: DataModel } = $props();
  const label = $derived(data.label);
  const form = $derived(data.forms.suggest);
  const many = $derived(`${form.count} picture${form.count === 1 ? '' : 's'}`);
  const open = $derived(label.open);
  const doc = $derived(data.app.doc);
  /** How many a person has labelled, and how many of those looked at have none. */
  const bare = $derived(label.counts.bare ?? null);
  const labelled = $derived(label.labels.some((c) => (label.counts[`class:${c.id}`] ?? 0) > 0));
  const alike = $derived(label.labels.length === 0 ? 'No class is a label.' : !labelled ? 'Label one picture of each class first.' : bare === 0 ? 'Every picture has a label.' : '');
  const model = (m: LabelModel['models'][number]) => `${m.id}${m.task ? `, ${String(m.task).replaceAll('_', ' ')}` : ''}`;
</script>

{#snippet source(id: string, Icon: Component<{ class?: string }>, title: string, says: string, can: string, why: string, go: () => unknown)}
  <button class="flex flex-col gap-1 rounded-xl bg-card px-3.5 py-3 text-left ring-1 ring-border hover:bg-accent disabled:opacity-60 disabled:hover:bg-card" disabled={why !== '' || form.held} onclick={go} data-testid="source-{id}">
    <span class="flex items-center gap-1.5 font-semibold"><Icon class="size-3.5" />{title}</span>
    <span class="ov-text text-muted-foreground">{says}</span>
    <span class={why ? 'text-muted-foreground' : 'text-primary'} data-testid="source-{id}-says">{why || can}</span>
  </button>
{/snippet}

<div class="flex shrink-0 flex-col gap-2 px-3 pb-2.5" role="group" aria-label="What suggests" data-testid="sources">
  <div class="grid grid-cols-[repeat(auto-fit,minmax(13rem,1fr))] gap-2">
    {@render source(
      'workflow',
      Workflow,
      'The open workflow',
      doc?.path ? `${open?.face.name || fileName(doc.path)}, as it was last saved${doc.dirty ? '. Its unsaved changes are not in it' : ''}.` : 'What it says of each picture.',
      open && Object.keys(open.becomes).length > 0 ? `Would suggest ${label.tells(open)} for ${many}` : open ? 'Choose what its outputs become' : 'Reading it…',
      label.why || (open === null && doc?.path ? 'Reading it…' : ''),
      () => open && label.from(open),
    )}
    {@render source('file', FileText, 'Another workflow…', 'A workflow file, chosen from the disk.', `For ${many}`, '', () => label.fromFile())}
    {@render source('alike', Images, 'Look-alikes', 'The label of the labelled pictures that look most like it.', bare === null ? 'For the pictures without a label' : `For ${data.asked.length === 0 && !form.chosen ? `${bare} without a label` : `those of ${many} without a label`}`, alike, () => label.fromAlike())}
    {#each label.models.slice(0, 3) as m (m.id)}
      {@render source(`model-${m.id}`, Shapes, model(m), 'A model that was trained here, through its workflow.', `For ${many}`, '', () => label.fromModel(m))}
    {:else}
      {@render source('model', Shapes, 'A model', 'A model that was trained here.', '', 'None is trained here yet. A workflow with any other model works too.', () => {})}
    {/each}
  </div>
  <p class="text-muted-foreground">
    What is suggested is shown first and is no label before you accept it.
    <button class="underline hover:text-foreground" onclick={() => ((label.asking = false), data.shows('suggest-existing'))} data-testid="sources-more">More about where suggestions come from</button>
    {#if label.models.length > 3}· <button class="underline hover:text-foreground" onclick={() => data.go('train')}>{label.models.length - 3} more models</button>{/if}
  </p>
</div>
