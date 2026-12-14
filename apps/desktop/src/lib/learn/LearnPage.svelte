<script lang="ts">
  // One entry, or one node as the catalog and the entries about it have it,
  // and where to go from there.
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import type { ExampleLabel } from '$lib/bindings/ExampleLabel';
  import type { Found } from '$lib/bindings/Found';
  import type { LearningView } from '$lib/bindings/LearningView';
  import type { InputDefinition } from '$lib/bindings/InputDefinition';
  import type { OutputDefinition } from '$lib/bindings/OutputDefinition';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatType } from '$lib/types';
  import DemonstrationView from './DemonstrationView.svelte';
  import ParameterNotes from './ParameterNotes.svelte';
  import TutorialView from './TutorialView.svelte';

  let { model, view }: { model: AppModel; view: LearningView } = $props();
  const learn = $derived(model.bench.learn);
  const entry = $derived(view.entry);
  const node = $derived(view.node);
  const example = $derived(entry?.example);

  const LABELS: Record<ExampleLabel, [string, string]> = {
    synthetic: ['Synthetic', 'Its pictures are drawn or computed.'],
    real_images: ['Real images', 'Its pictures were taken by a camera.'],
    trained_model: ['Trained model', 'It uses a model that was trained.'],
    illustrative: ['Illustrative', 'It shows how something is done; its limits are not those of a real part.'],
    independently_validated: ['Independently validated', 'Someone else checked its results.'],
  };
  const size = $derived(view.files.reduce((sum, [, bytes]) => sum + bytes, 0));
  /** The definition of an input a note is about, whatever the entry is. */
  const nameOf = (port: string) => {
    for (const id of node ? [node.definition.id] : (entry?.nodes ?? [])) {
      const found = model.definitions.get(id)?.definition.inputs.find((i) => i.id === port);
      if (found) return found.display_name;
    }
    return port;
  };
  const addable = $derived(node && !model.bench.studio.open && !model.bench.data.open ? node.definition : null);
</script>

{#snippet links(title: string, all: Found[])}
  {#if all.length > 0}
    <h3>{title}</h3>
    <ul>{#each all as f (f.id)}<li><button class="link" title={f.summary} onclick={() => learn.open(f.id)} data-testid="learn-{f.id}">{f.title}</button></li>{/each}</ul>
  {/if}
{/snippet}
{#snippet ports(title: string, all: (InputDefinition | OutputDefinition)[])}
  {#if all.length > 0}
    <h3>{title}</h3>
    <dl>
      {#each all as port (port.id)}
        {@const note = node?.parameters.find((p) => p.port === port.id)}
        <div class="py-1">
          <dt><span class="font-medium">{port.display_name}</span> <span class="text-[11px] text-muted-foreground">{formatType(port.type, model.types)}</span></dt>
          <dd class="text-muted-foreground">{port.description}{#if note}<ParameterNotes {note} />{/if}</dd>
        </div>
      {/each}
    </dl>
  {/if}
{/snippet}

<header class="flex shrink-0 items-center gap-1 px-2 pb-1">
  <Button variant="ghost" size="icon-xs" aria-label="Back" title="Back" onclick={() => learn.back()} data-testid="learn-back"><ArrowLeft /></Button>
  <button class="min-w-0 flex-1 truncate text-left text-muted-foreground hover:underline" onclick={() => learn.list()} data-testid="learn-all">Learn</button>
  {#if learn.beside}<Button variant="ghost" size="icon-xs" aria-label="Close" title="Close" onclick={() => (learn.beside = false)}><X /></Button>{/if}
</header>

{#key view.id}
<article class="ov-text page min-h-0 flex-1 overflow-y-auto px-3 pb-6" data-testid="learn-page" data-entry={view.id}>
  <h2>{entry?.title ?? node?.definition.display_name ?? view.id}</h2>
  <p class="text-muted-foreground">{entry?.summary ?? node?.definition.description}</p>
  {#if learn.problem}<p class="text-destructive" role="alert">{learn.problem}</p>{/if}

  {#if example}
    <ul class="flex flex-wrap gap-1" aria-label="What stands behind it">
      {#each example.labels as label (label)}<li class="rounded-md bg-field px-1.5 py-0.5 text-[11px]" title={LABELS[label][1]}>{LABELS[label][0]}</li>{/each}
    </ul>
    {#if example.open}
      <div class="flex flex-wrap items-center gap-1.5 py-1">
        <Button size="xs" onclick={() => learn.begin(view)} data-testid="example-open">Open a copy</Button>
        <Button size="xs" variant="outline" title="Write its {view.files.length} files into a folder of yours" onclick={() => learn.copy(view)} data-testid="example-copy">Copy to a folder…</Button>
      </div>
    {/if}
    {#if example.obtain}
      {@const o = example.obtain}
      <div class="rounded-lg bg-field p-2" data-testid="example-obtain">
        <p class="font-medium">Needs {o.what}, which does not come with OpenVision and is not fetched by it.</p>
        <p>{o.how}</p>
        <p class="text-[11px] text-muted-foreground">{o.download_mb} MiB to download, {o.storage_mb} MiB on the disk · {o.license}<br />{o.integrity}</p>
      </div>
    {/if}
  {/if}
  {#if entry?.tutorial}<TutorialView {model} {view} tutorial={entry.tutorial} />{/if}

  {#each entry?.text ?? [] as paragraph, i (i)}<p>{paragraph}</p>{/each}
  {#if entry?.demonstration}<DemonstrationView {model} id={view.id} demo={entry.demonstration} unavailable={view.unavailable ?? null} />{/if}

  {#if entry && !node && entry.parameters.length > 0}
    <h3>What changes what</h3>
    {#each entry.parameters as note (note.port)}<div class="py-1"><span class="font-medium">{nameOf(note.port)}</span><ParameterNotes {note} /></div>{/each}
  {/if}

  {#if node}
    {#if addable}
      <div class="py-1"><Button size="xs" variant="outline" onclick={() => carry.add({ kind: 'node', id: addable.id, name: addable.display_name, definition: addable }, model)} data-testid="learn-add">Add to the graph</Button></div>
    {/if}
    {#if entry}<h3>Exactly</h3><p>{node.definition.description}</p>{/if}
    {@render ports('Inputs', node.definition.inputs)}
    {@render ports('Outputs', node.definition.outputs)}
    {#if node.codes.length > 0}
      <h3>How it can fail</h3>
      <ul>
        {#each node.codes as [code, found] (code)}
          <li>{#if found}<button class="link" onclick={() => learn.open(found.id)}>{found.title}</button> {/if}<code>{code}</code></li>
        {/each}
      </ul>
    {/if}
    <p class="text-[11px] text-muted-foreground"><code>{node.definition.id}</code> v{node.definition.version}, from {node.extension}</p>
  {/if}

  {@render links('Used in', view.used_in)}
  {@render links('See also', view.related)}
  {#if example}<p class="text-[11px] text-muted-foreground">{example.source}{view.files.length ? ` ${view.files.length} files, ${Math.ceil(size / 1024)} KiB, ${example.license}.` : ''} Nothing here is fit for production as it is.</p>{/if}
  {#if view.extension && view.extension !== 'openvision.learn'}<p class="text-[11px] text-muted-foreground">From {view.extension}</p>{/if}
</article>
{/key}

<style>
  .page {
    line-height: 1.5;
  }
  .page > :global(* + *) {
    margin-top: 0.5rem;
  }
  h2 {
    font-size: 14px;
    font-weight: 600;
    line-height: 1.3;
  }
  h3 {
    padding-top: 0.375rem;
    font-weight: 600;
  }
  .link {
    padding: 0.0625rem 0;
    color: var(--primary);
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
  code {
    font-size: 11px;
    color: var(--muted-foreground);
  }
</style>
