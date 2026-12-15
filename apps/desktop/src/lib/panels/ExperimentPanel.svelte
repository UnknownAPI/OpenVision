<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import type { RecordedFile } from '$lib/bindings/RecordedFile';
  import type { RecordedOutput } from '$lib/bindings/RecordedOutput';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { Button } from '$lib/components/ui/button';
  import { partName, sides } from '$lib/changes';
  import { formatBytes, formatLiteral } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import ExperimentCleanup from './ExperimentCleanup.svelte';

  let { model }: { model: AppModel } = $props();
  const tried = $derived(model.experiment);
  const view = $derived(tried.view);
  const judged = $derived(tried.promotion?.promotion.changes ?? view?.changes.map((change) => ({ change, state: 'ready' as const })) ?? []);
  const differing = $derived(new Set(tried.comparison?.differing.map((d) => d.output) ?? []));
  const uncertain = $derived(new Set(tried.comparison?.differing.filter((d) => !d.certain).map((d) => d.output) ?? []));
  const outputs = $derived([...new Set([...Object.keys(tried.last.base?.outputs ?? {}), ...Object.keys(tried.last.experiment?.outputs ?? {})])].sort((a, b) => Number(differing.has(b)) - Number(differing.has(a))));
  const given = $derived(Object.entries({ ...view?.values.inputs, ...view?.values.variables }));
  /** The copy of this experiment is open in a tab of its own. */
  const editing = $derived(tried.file !== null && model.bench.documents.some((other) => other.experimentOf === tried.file));
</script>

{#snippet output(of: RecordedOutput | undefined)}
  {#if !of}<span class="text-muted-foreground">none</span>
  {:else if of.validity !== 'valid'}<span class="text-warning">{of.reason ?? 'invalid'}</span>
  {:else}<ValueView value={(of.value?.summary ?? null) as ValueSummary} types={model.types} />{#if of.unit}<span class="text-muted-foreground"> {of.unit}</span>{/if}{/if}
{/snippet}

{#snippet read(file: RecordedFile | null)}
  {#if file}<span title={file.hash ?? 'Too large to be hashed'}>{formatBytes(file.bytes)}{file.hash ? ` · ${file.hash.slice(-8)}` : ''}</span>{:else}<span class="text-muted-foreground">not read</span>{/if}
{/snippet}

{#if tried.older}
  <ExperimentCleanup {model} />
{:else if view}
  <div class="flex h-full min-h-0 flex-col text-xs" data-testid="experiment">
    <div class="flex shrink-0 items-center gap-2 px-3 pb-2">
      <span class="truncate font-semibold">{view.name}</span>
      <span class="min-w-0 flex-1 truncate text-muted-foreground" title="Input values">{given.map(([id, value]) => `${id} ${value === undefined ? '' : formatLiteral(value)}`).join(' · ')}</span>
      <Button size="xs" variant="ghost" title="Opens the changed workflow of the experiment in a tab of its own, to change it in the graph. Saving keeps it in the experiment file; the workflow does not change." onclick={() => tried.edit()} data-testid="experiment-edit">{editing ? 'Show in its tab' : 'Edit in a tab'}</Button>
      <Button size="xs" variant="ghost" title="Lists the experiments of the folder with their size and date, to delete old ones" onclick={() => tried.listOlder()} data-testid="experiment-older">Clean up…</Button>
      <Button size="xs" variant="outline" disabled={tried.running} title="Runs the original and the experiment with the same inputs. Nodes with side effects are skipped." onclick={() => tried.run()} data-testid="experiment-run">{tried.running ? 'Running…' : 'Run both'}</Button>
      <Button size="xs" disabled={tried.chosen.length === 0 || !!tried.promotion?.problem} title="Applies the changes to the open workflow as one undoable step" onclick={() => tried.takeOver()} data-testid="experiment-take">Apply to workflow {tried.chosen.length}</Button>
      <Button size="icon-xs" variant="ghost" title="Close the experiment. Its file is kept." aria-label="Close the experiment" onclick={() => tried.close()}><X /></Button>
    </div>
    <div class="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)] gap-3 overflow-auto px-3 pb-2">
      <div>
        <div class="pb-1 text-[11px] text-muted-foreground">Changes</div>
        {#each judged as { change, ...how }, i (i)}
          <label class="flex items-start gap-2 rounded-md px-1 py-1 hover:bg-accent" data-state={how.state} data-testid="experiment-change">
            <input type="checkbox" class="mt-0.5 size-3.5 accent-primary" disabled={how.state !== 'ready'} checked={tried.chosen.includes(i)} onchange={(e) => tried.choose(i, e.currentTarget.checked)} />
            <span class="min-w-0 flex-1">
              <span class="block truncate font-mono">{change.function ? `${change.function} / ` : ''}{change.id}{change.port ? `.${change.port}` : ''}</span>
              <span class="block text-[11px] text-muted-foreground">{partName(change.part)} {change.kind === 'changed' ? '' : change.kind}{how.state === 'done' ? ' · the workflow has it already' : ''}</span>
              {#each sides(change) as side (side.name)}
                <span class="ov-text block text-[11px] break-words">{#if side.name}<span class="text-muted-foreground">{side.name}</span>{' '}{/if}<span class="text-muted-foreground line-through">{side.before}</span> {side.after}</span>
              {/each}
              {#if how.state === 'conflict'}<span class="block text-[11px] text-warning">The workflow has also changed since this experiment was created.</span>{/if}
            </span>
          </label>
        {:else}<p class="text-muted-foreground">No changes yet. Edit the experiment in a tab to change it.</p>{/each}
        {#if tried.promotion?.problem}<p class="ov-text py-1 text-[11px] text-warning">{tried.promotion.problem.message}</p>{/if}
      </div>
      <div>
        {#if outputs.length > 0}
          <table class="w-full" data-testid="experiment-outputs">
            <thead><tr class="text-left text-[11px] text-muted-foreground"><th class="pb-1 font-normal">Output</th><th class="pb-1 font-normal">Original</th><th class="pb-1 font-normal">Changed</th></tr></thead>
            <tbody>
              {#each outputs as id (id)}
                <tr class="h-7" class:text-muted-foreground={tried.comparison !== null && !differing.has(id)} data-differs={differing.has(id)} data-testid="experiment-output-{id}">
                  <td class="pr-2 font-mono">{id}</td>
                  <td class="pr-2">{@render output(tried.last.base?.outputs[id])}</td>
                  <td class:font-semibold={differing.has(id)}>{@render output(tried.last.experiment?.outputs[id])}{#if uncertain.has(id)}<span class="font-normal text-muted-foreground"> cannot be compared</span>{/if}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if tried.comparison && !tried.comparison.same_configuration}<p class="pt-1 text-[11px] text-warning">The two runs used different input values.</p>{/if}
          <p class="ov-text pt-1 text-[11px] text-muted-foreground">A single run is not evidence. Use an evaluation study to compare them on a dataset.</p>
        {:else}<p class="text-muted-foreground">Run both to compare their results.</p>{/if}
        {#if tried.files.length > 0}
          <details class="mt-2" open={tried.files.some((f) => f.differs)} data-testid="experiment-files">
            <summary class="cursor-pointer text-[11px] text-muted-foreground">Files used: {tried.files.length}{tried.files.some((f) => f.differs) ? ', some differ between the runs' : ''}</summary>
            <table class="mt-1 w-full">
              <thead><tr class="text-left text-[11px] text-muted-foreground"><th class="pb-1 font-normal">File</th><th class="pb-1 font-normal">Original</th><th class="pb-1 font-normal">Changed</th></tr></thead>
              <tbody>
                {#each tried.files as file (file.path)}
                  <tr class="h-6" data-differs={file.differs} data-testid="experiment-file">
                    <td class="max-w-0 truncate pr-2 font-mono" title={file.path}>{file.path}</td>
                    <td class="pr-2 whitespace-nowrap">{@render read(file.base)}</td>
                    <td class="whitespace-nowrap" class:font-semibold={file.differs}>{@render read(file.experiment)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </details>
        {/if}
      </div>
    </div>
  </div>
{/if}
