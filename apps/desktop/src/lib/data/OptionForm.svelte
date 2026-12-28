<script lang="ts">
  // The form of an option.
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { CheckPart } from '$lib/state/studio-forms.svelte';
  import type { TypeMap } from '$lib/types';
  import CheckOption from './CheckOption.svelte';
  import type { ClassPart } from './ClassEditor.svelte';
  import ClassOption from './ClassOption.svelte';
  import FilterForm from './FilterForm.svelte';
  import SetupExport from './SetupExport.svelte';
  import SetupFields from './SetupFields.svelte';
  import SetupImport from './SetupImport.svelte';
  import SetupPartitions from './SetupPartitions.svelte';
  import SetupVersions from './SetupVersions.svelte';
  import { describeCondition } from './show';
  import SuggestOption, { type SuggestPart } from './SuggestOption.svelte';
  import ViewForm from './ViewForm.svelte';

  let { data, types, id }: { data: DataModel; types: TypeMap; id: string } = $props();
  const rest = $derived(id.slice(id.indexOf('-') + 1));
</script>

{#snippet filter()}
  <div class="flex flex-wrap items-center gap-1 pb-2 empty:hidden">
    {#each data.conditions as c, i (i)}
      <button class="ov-chip" title="Remove this filter" onclick={() => data.filter(data.conditions.filter((_, j) => j !== i))}>{describeCondition(c, data.overview!.header)} ✕</button>
    {/each}
  </div>
  <FilterForm {data} />
{/snippet}

{#if id.startsWith('import-')}<SetupImport {data} part={rest as 'source' | 'assign' | 'preview'} />
{:else if id.startsWith('class-')}<ClassOption {data} {types} part={rest as ClassPart} />
{:else if id === 'partitions' || id === 'split' || id === 'leakage'}<SetupPartitions {data} part={id} />
{:else if id === 'about' || id === 'fields'}<SetupFields {data} part={id} />
{:else if id === 'versions'}<SetupVersions {data} />
{:else if id === 'export' || id === 'export-training'}<SetupExport {data} part={id === 'export' ? 'samples' : 'training'} />
{:else if id === 'author'}
  <label class="ov-row max-w-xl" title="Recorded with every change you make"><span>Author</span><input class="ov-field" value={data.author} onchange={(e) => data.setAuthor(e.currentTarget.value)} aria-label="Author" /></label>
  <div class="flex gap-2 pt-2">
    <Button size="xs" variant="outline" onclick={() => data.close()}>Close dataset</Button>
    <Button size="xs" variant="outline" onclick={() => data.leave()}>Return to the workflow</Button>
  </div>
{:else if id === 'filter'}
  <label class="ov-row max-w-sm pb-2"><span>Find</span><input class="ov-field" type="search" placeholder="Name, tag or text" value={data.search} onchange={(e) => data.find(e.currentTarget.value)} spellcheck={false} /></label>
  {@render filter()}
{:else if id === 'order'}<ViewForm {data} />
{:else if id === 'check-scope'}
  <div class="ov-pick mb-2 w-fit" role="group" aria-label="Which samples are looked at">
    <button aria-pressed={data.forms.check.set.now.scope === 'all'} onclick={() => (data.forms.check.set.now.scope = 'all')} data-testid="check-scope-all">All</button>
    <button aria-pressed={data.forms.check.set.now.scope === 'filter'} onclick={() => (data.forms.check.set.now.scope = 'filter')} data-testid="check-scope-filter">Only what the filter finds</button>
  </div>
  {#if data.forms.check.set.now.scope === 'filter'}
    <p class="ov-text pb-2 text-muted-foreground">It is the filter of Label and Samples too, and finds {data.total} of {data.overview!.samples} now.</p>
    {@render filter()}
  {/if}
{:else if id.startsWith('check-')}<CheckOption {data} part={rest as CheckPart} />
{:else if id === 'propagate'}<SuggestOption {data} {types} part="propagate" />
{:else if id === 'review-many'}<SuggestOption {data} {types} part="many" />
{:else}<SuggestOption {data} {types} part={rest as SuggestPart} />{/if}
