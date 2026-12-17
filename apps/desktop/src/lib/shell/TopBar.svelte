<script lang="ts">
  // The bar along the top of the window, the same in every place: where one is
  // and where else one can go on the left, then what is open there, and on the
  // right what works in the background. It lies on the ground of the window, not
  // on a sheet of its own.
  import Save from '@lucide/svelte/icons/save';
  import { Button } from '$lib/components/ui/button';
  import Tasks from '$lib/panels/Tasks.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { withKeys } from './commands';
  import DocumentTabs from './DocumentTabs.svelte';
  import PlaceSwitch from './PlaceSwitch.svelte';
  import { placeOf } from './places';

  let { model }: { model: AppModel } = $props();
  const bench = $derived(model.bench);
  const doc = $derived(bench.active.doc);
  const here = $derived(placeOf(model));
</script>

<header class="bar" aria-label="Window" data-testid="top-bar">
  <PlaceSwitch {model} />
  {#if here === 'workflow'}
    <span class="mx-1 h-4 w-px shrink-0 bg-border"></span>
    <DocumentTabs {bench} />
    <Button
      variant="ghost"
      size="icon-sm"
      class="relative shrink-0"
      title={withKeys(bench.shell, 'file.save', doc?.dirty || doc?.layout_dirty ? 'Save changes' : 'Save')}
      aria-label="Save"
      disabled={!doc || (!doc.dirty && !doc.layout_dirty && doc.path !== null)}
      onclick={() => bench.active.save()}
      data-testid="save"
    >
      <Save />
    </Button>
  {/if}
  <div class="ml-auto flex shrink-0 items-center text-xs text-muted-foreground"><Tasks {model} below /></div>
</header>

<style>
  .bar {
    display: flex;
    height: 100%;
    min-width: 0;
    align-items: center;
    gap: 2px;
  }
</style>
