<script lang="ts">
  // One entry, or one node as the catalog and the entries about it have it,
  // and where to go from there. The same page in the panel beside the work
  // and in the Learning Center; `full` gives it the room of the latter.
  import Check from '@lucide/svelte/icons/check';
  import Minus from '@lucide/svelte/icons/minus';
  import { Button } from '$lib/components/ui/button';
  import type { ExampleLabel } from '$lib/bindings/ExampleLabel';
  import type { Found } from '$lib/bindings/Found';
  import type { LearningKind } from '$lib/bindings/LearningKind';
  import type { LearningView } from '$lib/bindings/LearningView';
  import type { OutputDefinition } from '$lib/bindings/OutputDefinition';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatType } from '$lib/types';
  import ComparisonView from './ComparisonView.svelte';
  import DemonstrationView from './DemonstrationView.svelte';
  import Figure from './Figure.svelte';
  import ParameterNotes from './ParameterNotes.svelte';
  import Parameters from './Parameters.svelte';
  import PathView from './PathView.svelte';
  import TutorialView from './TutorialView.svelte';

  let { model, view, full = false }: { model: AppModel; view: LearningView; full?: boolean } = $props();
  const learn = $derived(model.bench.learn);
  const entry = $derived(view.entry);
  const node = $derived(view.node);
  const example = $derived(entry?.example);

  const KIND: Record<LearningKind, string> = {
    guide: 'Guide',
    tutorial: 'Tutorial',
    example: 'Example',
    concept: 'Concept',
    node: 'Algorithm',
    problem: 'Troubleshooting',
    path: 'Learning path',
    comparison: 'Choosing a method',
    demonstration: 'Demonstration',
  };
  const LABELS: Record<ExampleLabel, [string, string]> = {
    synthetic: ['Synthetic images', 'The images were generated, not taken with a camera.'],
    real_images: ['Camera images', 'The images were taken with a camera.'],
    trained_model: ['Trained model', 'It uses a model that was trained.'],
    illustrative: ['Illustrative', 'It shows how something is done; its limits are not those of a real part.'],
    independently_validated: ['Independently validated', 'Someone else checked its results.'],
  };
  const eyebrow = $derived(node ? `Algorithm · ${node.definition.category}` : entry ? [KIND[entry.kind], entry.topic].filter(Boolean).join(' · ') : '');
  const size = $derived(view.files.reduce((sum, [, bytes]) => sum + bytes, 0));
  /** The definition of an input a note is about, whatever the entry is. */
  const nameOf = (port: string) => {
    for (const id of node ? [node.definition.id] : (entry?.nodes ?? [])) {
      const found = model.definitions.get(id)?.definition.inputs.find((i) => i.id === port);
      if (found) return found.display_name;
    }
    return port;
  };
  const addable = $derived(node && !model.bench.studio.open && !model.bench.data.open && !learn.center ? node.definition : null);
  /** What a lead names: an entry, a node, or what this build does not have. */
  const lead = (id: string): Found | null => view.leads[id] ?? null;
  const steps = $derived(entry?.method ?? []);
  const methodTitle = $derived(entry?.kind === 'problem' ? 'What to do' : entry?.kind === 'guide' ? 'Procedure' : 'How it works');
  const along = $derived(learn.along(view.id));
</script>

{#snippet links(title: string, all: Found[])}
  {#if all.length > 0}
    <h3>{title}</h3>
    <ul class="links">{#each all as f (f.id)}<li><button class="link" onclick={() => learn.open(f.id)} data-testid="learn-{f.id}">{f.title}</button><span class="text-muted-foreground">{' · '}{f.summary}</span></li>{/each}</ul>
  {/if}
{/snippet}
{#snippet outputs(all: OutputDefinition[])}
  {#if all.length > 0}
    <h3>Outputs</h3>
    <dl class="outputs">
      {#each all as port (port.id)}
        <dt><span class="font-medium">{port.display_name}</span> <span class="text-muted-foreground">{formatType(port.type, model.types)}</span></dt>
        <dd>{port.description}</dd>
      {/each}
    </dl>
  {/if}
{/snippet}
{#snippet goTo(id: string, fallback: string)}
  {@const to = lead(id)}
  {#if to}<button class="link" onclick={() => learn.open(id)}>{to.title}</button>{:else}<span class="text-muted-foreground" title="Not part of this build">{fallback}</span>{/if}
{/snippet}

<article class="ov-text page" class:full data-testid="learn-page" data-entry={view.id}>
  <header>
    {#if eyebrow}<p class="eyebrow">{eyebrow}</p>{/if}
    <h2>{entry?.title ?? node?.definition.display_name ?? view.id}</h2>
    <p class="lead">{entry?.summary ?? node?.definition.description}</p>
  </header>
  {#if learn.problem}<p class="text-destructive" role="alert">{learn.problem}</p>{/if}

  {#if addable}
    <div><Button size="xs" variant="outline" onclick={() => carry.add({ kind: 'node', id: addable.id, name: addable.display_name, definition: addable }, model)} data-testid="learn-add">Add to the graph</Button></div>
  {/if}

  {#if example}
    <ul class="flex flex-wrap gap-1" aria-label="About this example">
      {#each example.labels as label (label)}<li class="chip" title={LABELS[label][1]}>{LABELS[label][0]}</li>{/each}
    </ul>
    {#if example.open}
      <div class="flex flex-wrap items-center gap-1.5">
        <Button size="xs" onclick={() => learn.begin(view)} data-testid="example-open">Open a copy</Button>
        <Button size="xs" variant="outline" title="Copies its {view.files.length} files to a folder you choose" onclick={() => learn.copy(view)} data-testid="example-copy">Copy to a folder…</Button>
      </div>
    {/if}
    {#if example.obtain}
      {@const o = example.obtain}
      <div class="box" data-testid="example-obtain">
        <p class="font-medium">Needs {o.what}, which does not come with OpenVision and is not fetched by it.</p>
        <p>{o.how}</p>
        <p class="small text-muted-foreground">{o.download_mb} MiB to download, {o.storage_mb} MiB on the disk · {o.license}<br />{o.integrity}</p>
      </div>
    {/if}
  {/if}

  {#if entry?.figure}<Figure figure={entry.figure} />{/if}
  {#if entry?.tutorial}<TutorialView {model} {view} tutorial={entry.tutorial} />{/if}
  {#each entry?.text ?? [] as paragraph, i (i)}<p>{paragraph}</p>{/each}
  {#if entry?.path}<PathView {learn} {view} path={entry.path} />{/if}
  {#if entry?.comparison}<ComparisonView {learn} {view} comparison={entry.comparison} {full} />{/if}
  {#if entry?.demonstration}<DemonstrationView {model} id={view.id} demo={entry.demonstration} unavailable={view.unavailable ?? null} />{/if}
  {#each view.demonstrations as demo (demo.id)}
    <h3>Try it: {demo.title}</h3>
    <DemonstrationView {model} id={demo.id} demo={demo.demonstration} unavailable={demo.unavailable ?? null} />
  {/each}

  {#if steps.length > 0}
    <h3>{methodTitle}</h3>
    <ol class="steps">{#each steps as step, i (i)}<li>{step}</li>{/each}</ol>
  {/if}
  {#if entry && (entry.suited.length > 0 || entry.unsuited.length > 0)}
    <div class="suits">
      {#if entry.suited.length > 0}
        <section aria-label="Suitable for"><h3>Suitable for</h3><ul>{#each entry.suited as s, i (i)}<li><Check class="sign text-success" aria-hidden="true" />{s}</li>{/each}</ul></section>
      {/if}
      {#if entry.unsuited.length > 0}
        <section aria-label="Less suitable for"><h3>Less suitable for</h3><ul>{#each entry.unsuited as s, i (i)}<li><Minus class="sign text-muted-foreground" aria-hidden="true" />{s}</li>{/each}</ul></section>
      {/if}
    </div>
  {/if}

  {#if node}
    {#if entry}<h3>Description</h3><p>{node.definition.description}</p>{/if}
    {#if node.definition.inputs.length > 0}
      <h3>Parameters</h3>
      <Parameters inputs={node.definition.inputs} notes={node.parameters} types={model.types} />
    {/if}
    {@render outputs(node.definition.outputs)}
  {:else if entry && entry.parameters.length > 0}
    <h3>Parameter effects</h3>
    {#each entry.parameters as note (note.port)}<div class="param"><p class="font-medium">{nameOf(note.port)}</p><ParameterNotes {note} /></div>{/each}
  {/if}

  {#if entry && entry.mistakes.length > 0}
    <h3>Common mistakes</h3>
    <ul class="mistakes">{#each entry.mistakes as m, i (i)}<li><p class="font-medium">{m.what}</p><p>{m.instead}</p></li>{/each}</ul>
  {/if}
  {#if entry && entry.accuracy.length > 0}
    <h3>Accuracy</h3>
    {#each entry.accuracy as a, i (i)}<p>{a}</p>{/each}
  {/if}
  {#if entry && entry.cost.length > 0}
    <h3>Computation time</h3>
    {#each entry.cost as c, i (i)}<p>{c}</p>{/each}
  {/if}
  {#if entry && entry.alternatives.length > 0}
    <h3>Alternatives</h3>
    <dl class="alternatives">
      {#each entry.alternatives as a (a.entry)}<dt>{@render goTo(a.entry, a.entry.replace(/^node:/, ''))}</dt><dd>{a.when}</dd>{/each}
    </dl>
  {/if}
  {#if node && node.codes.length > 0}
    <h3>Failure modes</h3>
    <ul class="links">
      {#each node.codes as [code, found] (code)}
        <li>{#if found}<button class="link" onclick={() => learn.open(found.id)}>{found.title}</button> {/if}<code>{code}</code></li>
      {/each}
    </ul>
  {/if}

  {@render links('In learning paths', view.paths)}
  {@render links('Used in', view.used_in)}
  {@render links('See also', view.related)}

  {#if along && !entry?.path}
    {@const all = along.path.entry?.path?.steps ?? []}
    {@const next = all[along.at + 1]}
    <nav class="along" aria-label="Learning path" data-testid="learn-along">
      <button class="link" onclick={() => learn.open(along.path.id)}>{along.path.entry?.title}</button>
      <span class="text-muted-foreground">Step {along.at + 1} of {all.length}</span>
      {#if next}<span class="ml-auto">Next: {@render goTo(next.entry, next.entry)}</span>{/if}
    </nav>
  {/if}

  {#if node}<p class="small text-muted-foreground"><code>{node.definition.id}</code> version {node.definition.version}, from {node.extension}</p>{/if}
  {#if example}<p class="small text-muted-foreground">{example.source}{view.files.length ? ` ${view.files.length} files, ${Math.ceil(size / 1024)} KiB, ${example.license}.` : ''} Not suitable for production as it is.</p>{/if}
  {#if view.extension && view.extension !== 'openvision.learn'}<p class="small text-muted-foreground">From {view.extension}</p>{/if}
</article>

<style>
  .page {
    line-height: 1.5;
  }
  .page > :global(* + *) {
    margin-top: 0.5rem;
  }
  .page.full {
    font-size: var(--text-sm);
    line-height: 1.6;
  }
  .page.full > :global(* + *) {
    margin-top: 0.75rem;
  }
  .eyebrow {
    color: var(--muted-foreground);
    font-size: var(--text-2xs);
    font-weight: 600;
    letter-spacing: 0.02em;
  }
  h2 {
    font-size: var(--text-base);
    font-weight: 600;
    line-height: 1.3;
  }
  .full h2 {
    margin-top: 0.125rem;
    font-size: var(--text-base);
    letter-spacing: -0.01em;
  }
  .lead {
    color: var(--muted-foreground);
  }
  .full .lead {
    font-size: var(--text-sm);
  }
  h3 {
    padding-top: 0.5rem;
    font-weight: 600;
  }
  .full h3 {
    padding-top: 1rem;
    font-size: var(--text-sm);
  }
  .link {
    padding: 0.0625rem 0;
    color: var(--primary);
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
  .links > li + li,
  .mistakes > li + li {
    margin-top: 0.25rem;
  }
  .steps {
    padding-left: 1.25rem;
    list-style: decimal;
  }
  .steps > li + li {
    margin-top: 0.25rem;
  }
  .suits {
    display: grid;
    gap: 0 1.5rem;
    grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
  }
  .suits li {
    display: flex;
    gap: 0.375rem;
  }
  .suits li + li {
    margin-top: 0.25rem;
  }
  .suits :global(.sign) {
    flex-shrink: 0;
    width: 0.875rem;
    height: 0.875rem;
    margin-top: 0.2em;
  }
  .mistakes > li {
    padding-left: 0.625rem;
    border-left: 2px solid var(--warning);
  }
  .alternatives,
  .outputs {
    display: grid;
    gap: 0.375rem 1rem;
  }
  .full .alternatives,
  .full .outputs {
    grid-template-columns: minmax(8rem, 13rem) minmax(0, 1fr);
  }
  .outputs dd,
  .alternatives dd {
    color: var(--muted-foreground);
  }
  .param + .param {
    margin-top: 0.5rem;
  }
  .chip {
    padding: 0.125rem 0.5rem;
    border-radius: var(--radius-md);
    background: var(--field);
    font-size: var(--text-2xs);
  }
  .box {
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius-lg);
    background: var(--field);
  }
  .along {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    margin-top: 1.25rem;
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius-lg);
    background: var(--chosen);
  }
  .small {
    font-size: var(--text-2xs);
  }
  code {
    font-size: var(--text-2xs);
    color: var(--muted-foreground);
  }
</style>
