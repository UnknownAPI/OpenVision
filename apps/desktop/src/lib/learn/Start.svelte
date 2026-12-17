<script lang="ts">
  // What one can do on an empty graph. It goes with the first node, and for
  // good when it is put away; everything it leads to has another way.
  import X from '@lucide/svelte/icons/x';
  import { carry } from '$lib/graph/carry.svelte';
  import { withKeys } from '$lib/shell/commands';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  const learn = $derived(model.bench.learn);
  const shown = $derived(model.blank && learn.start && carry.phase !== 'held');
  const ways: [string, string, () => unknown][] = $derived([
    ['Open a folder', 'Work on the files of a project', () => model.bench.project.choose().then(() => model.shell.show('project'))],
    ['Open a workflow', withKeys(model.shell, 'file.open', 'From a file'), () => model.bench.open()],
    ['Make your first inspection', 'A tutorial of ten minutes', () => learn.open('openvision.tutorial.first')],
    ['Browse examples', 'Copies that run as they are', () => ((learn.page = null), (learn.kind = 'example'), learn.show(), learn.search())],
  ]);
</script>

{#if shown}
  <div class="pointer-events-none absolute inset-x-0 bottom-20 z-10 flex justify-center" data-testid="start">
    <div class="ov-float pointer-events-auto flex max-w-[calc(100%-1rem)] flex-wrap items-center gap-1 p-1.5 text-xs" role="group" aria-label="Getting started">
      {#each ways as [name, title, go] (name)}<button class="rounded-md px-2.5 py-1.5 hover:bg-accent" {title} onclick={go}>{name}</button>{/each}
      <button class="rounded-md p-1.5 text-muted-foreground hover:bg-accent" aria-label="Do not show this again" title="Do not show this again" onclick={() => learn.dismissStart()} data-testid="start-dismiss"><X class="size-3.5" /></button>
    </div>
  </div>
{/if}
