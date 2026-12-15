<script lang="ts">
  // Resource files (ADR 0042, ADR 0057), the Model Manager among them. At the
  // side what there is: the files the workflow's loader nodes read, checked
  // now (missing, changed, another version than the one pinned), and those of
  // the project. Beside it one thing at a time: what a file holds and what it
  // differs in from another, or a new one made of a source file (a model file
  // and its description) with a form built from the format's options schema.
  // Generic: no format is named here.
  import { Select } from '$lib/components/ui/select';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import Locate from '@lucide/svelte/icons/locate';
  import Plus from '@lucide/svelte/icons/plus';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Replace from '@lucide/svelte/icons/replace';
  import X from '@lucide/svelte/icons/x';
  import { untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
  import type { ResourceUse } from '$lib/bindings/ResourceUse';
  import More from '$lib/data/More.svelte';
  import { words } from '$lib/data/show';
  import { size } from '$lib/train/show';
  import { carry } from '$lib/graph/carry.svelte';
  import { itemOf } from '$lib/properties/files';
  import { join } from '$lib/shell/project.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import type { OptionField } from '$lib/state/resource-manager.svelte';
  import PretrainedModels from './PretrainedModels.svelte';
  import ResourceSummaryView from './ResourceSummaryView.svelte';

  let { model }: { model: AppModel } = $props();
  const r = $derived(model.resources);
  const revision = $derived(model.doc?.revision ?? null);
  const stale = $derived(r.usesRevision !== revision);

  // The references are checked again whenever the document changes while
  // the panel is shown; never shown from an older revision.
  $effect(() => {
    if (revision !== null && r.usesRevision !== revision) void r.refresh();
  });

  function status(use: ResourceUse): { text: string; cls: string; title: string } {
    if (use.path === null) return { text: 'no fixed path', cls: 'text-muted-foreground', title: 'The path is determined when the workflow runs.' };
    if (use.error) return { text: use.error.code, cls: 'text-destructive font-semibold', title: use.error.message };
    const differing = use.pins.filter((p) => !p.matches);
    if (differing.length > 0)
      return {
        text: 'other version',
        cls: 'text-warning font-semibold',
        title: differing.map((p) => `${p.port}: the workflow asks for ${p.pinned ?? 'any'}, the file holds ${p.actual ?? 'nothing'}`).join('\n'),
      };
    return { text: 'verified', cls: 'text-success', title: 'Read completely; every checksum matches.' };
  }
  const pinned = (use: ResourceUse, port: string) => use.pins.find((p) => p.port === port)?.pinned ?? null;
  const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? path;

  // Those of the project, as its index knows them.
  const project = $derived(model.bench.project);
  $effect(() => {
    if (project.folder !== null) untrack(() => project.entries === null && void project.load());
  });
  const files = $derived(project.all.filter((e) => e.category === 'resource').sort((a, b) => a.path.localeCompare(b.path)));
  let wanted = $state('');
  const found = $derived(files.filter((e) => `${e.path} ${e.name ?? ''}`.toLowerCase().includes(wanted.trim().toLowerCase())));
  const whole = (e: ProjectEntry) => join(project.folder!, e.path);
  const plain = (path: string | undefined) => path?.replaceAll('\\', '/').toLowerCase();

  const shown = $derived(r.shown);
  const main = $derived(shown?.files[0]);
  const isShown = (path: string | undefined) => !r.making && path !== undefined && plain(path) === plain(main);
  const alike = $derived(files.filter((e) => e.format === shown?.format.format && plain(whole(e)) !== plain(main)));
  const used = $derived(r.uses.some((u) => u.info !== null && plain(u.info.files[0]) === plain(main)));
  const making = $derived(r.making || shown === null);

  // What is set directly, then every object in a part of its own.
  const direct = $derived(r.fields.filter((f) => f.path.length === 1));
  const grouped = $derived([...r.groups.values()].filter((g) => g.depth === 1).map((g) => ({ ...g, fields: r.fields.filter((f) => f.path.length > 1 && f.path[0] === g.key) })));
  const filled = (fields: OptionField[]) => fields.filter((f) => (r.text[f.key] ?? '') !== '').length;
  /** Optional pretrained models are being looked at. */
  let fetching = $state(false);
</script>

{#snippet option(field: OptionField, deep: number)}
  <label for="resource-option-{field.key}" class="pt-1 whitespace-nowrap" style="padding-left: {deep * 0.75}rem" title={field.description}>
    {words(field.label)}{#if field.required}<span class={field.path.length === 1 ? 'text-destructive' : 'text-muted-foreground'} title={field.path.length === 1 ? 'required' : 'required when this object is given'}>*</span>{/if}
  </label>
  <div class="min-w-0">
      {#if field.kind === 'choice'}
        <Select
          id="resource-option-{field.key}"
          class="w-full"
          value={r.text[field.key] ?? ''}
          onchange={(e) => r.setField(field.key, e.currentTarget.value)}
          data-testid="resource-option-{field.key}"
        >
          <option value="">—</option>
          {#each field.choices as choice (choice)}<option value={choice}>{choice}</option>{/each}
        </Select>
      {:else if field.kind === 'lines' || field.kind === 'json'}
        <textarea
          id="resource-option-{field.key}"
          class="h-16 rounded-md bg-field p-1.5 w-full {field.kind === 'json' ? 'font-mono' : ''}"
          placeholder={field.kind === 'lines' ? 'one per line' : '{ }'}
          title={field.description}
          value={r.text[field.key] ?? ''}
          oninput={(e) => r.setField(field.key, e.currentTarget.value)}
          data-testid="resource-option-{field.key}"
        ></textarea>
      {:else if field.kind === 'flag'}
        <input
          id="resource-option-{field.key}"
          type="checkbox"
          checked={r.text[field.key] === 'true'}
          onchange={(e) => r.setField(field.key, e.currentTarget.checked ? 'true' : '')}
          data-testid="resource-option-{field.key}"
        />
      {:else}
        <input
          id="resource-option-{field.key}"
          class="ov-field w-full"
          type={field.kind === 'number' ? 'number' : 'text'}
          step={field.kind === 'number' ? 'any' : undefined}
          placeholder={field.kind === 'numbers' ? 'numbers, separated by commas' : field.placeholder}
          title={field.description}
          value={r.text[field.key] ?? ''}
          oninput={(e) => r.setField(field.key, e.currentTarget.value)}
          data-testid="resource-option-{field.key}"
        />
      {/if}
  </div>
{/snippet}

<div class="flex h-full min-h-0 text-xs" data-testid="resources-panel">
  <nav class="ov-side w-72 overflow-y-auto pb-2" aria-label="Models and other resources">
    <div class="flex items-center gap-1 px-2 pb-1">
      <Button size="xs" variant={making ? 'default' : 'outline'} onclick={() => (r.making = true)} disabled={r.creatable.length === 0} title={r.creatable.length === 0 ? 'No resource format can be created from another file.' : undefined} data-testid="resources-new"><FilePlus />Create from file…</Button>
      <span class="flex-1"></span>
      <More testid="resources-more">
        <button onclick={() => model.useResourceFile().then(() => r.refresh())} data-testid="resources-use">Add loader for a file…</button>
        <button onclick={() => r.inspect()} data-testid="resources-inspect">Inspect file…</button>
        <button onclick={() => (fetching = true)} title="Optional pretrained models: licence, size, source and SHA-256 are shown before anything is fetched" data-testid="resources-pretrained">Download pretrained model…</button>
      </More>
    </div>
    <h3 class="flex items-center px-2 pb-1 text-2xs font-medium text-muted-foreground">
      Used by this workflow
      <button class="ml-1 rounded-md p-1 hover:bg-accent hover:text-foreground" onclick={() => r.refresh()} aria-label="Verify files again" title="Verify files again" data-testid="resources-refresh"><RefreshCw class="size-3" /></button>
      {#if stale}<span data-testid="resources-stale">checking…</span>{/if}
    </h3>
    <ul data-testid="resource-uses">
      {#each r.uses as use (`${use.subgraph ?? ''}/${use.node}`)}
        {@const s = status(use)}
        <li class="group/row" data-chosen={use.info !== null && isShown(use.info.files[0])} data-testid="resource-use-{use.node}">
          <button class="min-w-0 flex-1 px-2 py-1 text-left disabled:cursor-default" disabled={use.info === null} title={use.path ?? undefined} onclick={() => r.show(use)} data-testid="resource-use-{use.node}-details">
            <span class="block truncate">{use.info?.summary.name ?? (use.path === null ? 'File path from the graph' : nameOf(use.path))} <span class="text-muted-foreground" data-testid="resource-use-{use.node}-version">{pinned(use, 'version') ?? use.info?.summary.details.version ?? ''}</span></span>
            <span class="block truncate text-muted-foreground">{use.subgraph ? `${use.subgraph} › ` : ''}{use.node} · <span class={s.cls} title={s.title} data-testid="resource-use-{use.node}-status">{s.text}</span></span>
          </button>
          <span class="flex pr-1 {use.error || use.pins.some((p) => !p.matches) ? '' : 'opacity-0 group-hover/row:opacity-100 focus-within:opacity-100'}">
            <Button variant="ghost" size="icon-sm" title="Show node" aria-label="Show {use.node} in the graph" onclick={() => model.revealNode(use.subgraph ?? null, use.node)}><Locate /></Button>
            <Button variant="ghost" size="icon-sm" title="Replace…" aria-label="Replace the file of {use.node}" onclick={() => r.replace(use)} data-testid="resource-use-{use.node}-replace"><Replace /></Button>
          </span>
        </li>
      {:else}
        <li class="px-2 py-1 text-muted-foreground">This workflow does not load resource files.{files.length > 0 ? ' Draw one from below onto the graph.' : ''}</li>
      {/each}
    </ul>
    {#if project.folder !== null}
      <h3 class="px-2 pt-3 pb-1 text-2xs font-medium text-muted-foreground">In the project</h3>
      {#if files.length > 8}<input class="ov-field mx-2 mb-1" type="search" bind:value={wanted} placeholder="Find" aria-label="Find a resource" />{/if}
      <ul data-testid="resource-files">
        {#each found as entry (entry.path)}
          {@const item = itemOf(model.filePorts, project.folder, entry)}
          <li class="group/row" data-chosen={isShown(whole(entry))}>
            <button
              class="min-w-0 flex-1 px-2 py-1 text-left"
              title={[entry.path, ...(entry.problems ?? []).map((p) => p.message)].join('\n')}
              onpointerdown={(event) => item && carry.press(event, item, model)}
              onclick={(event) => {
                // The end of a drag is no click.
                if (event.detail > 0 && item && carry.moved) return;
                void r.inspect(whole(entry));
              }}
              data-testid="resource-file-{entry.path}"
            >
              <span class="block truncate">{entry.name ?? nameOf(entry.path)}</span>
              <span class="block truncate text-muted-foreground" class:text-destructive={(entry.problems ?? []).length > 0}>{entry.problems?.length ? entry.problems[0]!.message : entry.path}</span>
            </button>
            {#if item}<Button class="mr-1 opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100" variant="ghost" size="icon-sm" title="Add a loader node to the current graph" aria-label="Read {entry.path} in the graph" onclick={() => carry.add(item, model)}><Plus /></Button>{/if}
          </li>
        {:else}<li class="px-2 py-1 text-muted-foreground">{files.length > 0 ? 'No matching resource.' : 'No resources yet. Create one from a model file or save a trained tool.'}</li>{/each}
      </ul>
    {/if}
  </nav>

  {#if shown}
    <section class="min-w-0 flex-1 overflow-y-auto px-4 pb-4" class:hidden={making} aria-label="One resource" data-testid="resource-shown">
      <header class="flex flex-wrap items-center gap-2 pb-2">
        <h2 class="text-sm font-semibold">{shown.summary.name ?? nameOf(main ?? '')}</h2>
        {#if shown.summary.details.version}<span class="ov-key">{shown.summary.details.version}</span>{/if}
        <span class="ml-auto flex items-center gap-1">
          {#if !used && shown.format.loader}<Button size="xs" onclick={() => model.useResourceFile(main).then(() => r.refresh())} data-testid="resource-shown-use">Use in this workflow</Button>{/if}
          <Button variant="outline" size="xs" onclick={() => r.createStarter(main)} title="Creates a workflow that loads this resource, to run it and inspect its outputs." data-testid="resource-shown-starter">Test in new workflow…</Button>
          {#if alike.length > 0}
            <Select class="w-36" value="" onchange={(e) => { const other = e.currentTarget.value; e.currentTarget.value = ''; if (other) void r.compare(other); }} aria-label="Compare with another one" data-testid="resource-compare">
              <option value="">Compare with…</option>
              {#each alike as e (e.path)}<option value={whole(e)}>{e.path}</option>{/each}
            </Select>
          {/if}
          <Button variant="ghost" size="icon-sm" aria-label="Close" title="Close" onclick={() => (r.shown = null)}><X /></Button>
        </span>
      </header>
      <p class="pb-3 text-muted-foreground">
        {shown.format.format} v{shown.version}, {size(shown.bytes)}{shown.files.length > 1 ? ` in ${shown.files.length} files` : ''} · <span class="break-all select-text">{main}</span>
        {#if shown.summary.checksum}· <span class="font-mono text-2xs select-all" title="{shown.summary.checksum}\nChecksum of the content, verified when read">{shown.summary.checksum.slice(0, 19)}…</span>{/if}
      </p>
      {#if r.comparison}
        {@const c = r.comparison}
        <div class="ov-part mb-3 flex flex-col gap-1" data-testid="resource-differences">
          <div class="flex items-center gap-2"><span class="font-semibold">Against {nameOf(c.after.files[0] ?? '')}</span><Button class="ml-auto" variant="ghost" size="icon-sm" aria-label="Close the comparison" onclick={() => (r.comparison = null)}><X /></Button></div>
          {#if c.differences.length > 0}
            <table class="border-collapse text-left">
              <thead><tr class="text-muted-foreground"><th class="pr-5 font-normal"></th><th class="pr-5 font-normal">this one</th><th class="pr-5 font-normal">the other</th><th></th></tr></thead>
              <tbody>{#each c.differences as d, i (i)}<tr class="border-t"><td class="py-0.5 pr-5 align-top">{words(d.what)}</td><td class="max-w-72 py-0.5 pr-5 align-top break-words">{d.before ?? '—'}</td><td class="max-w-72 py-0.5 pr-5 align-top break-words">{d.after ?? '—'}</td><td class="py-0.5 align-top text-muted-foreground">{d.meaning ?? ''}</td></tr>{/each}</tbody>
            </table>
          {:else}<p>{c.before.summary.checksum === c.after.summary.checksum ? 'Identical contents.' : 'Metadata is identical, contents differ.'}</p>{/if}
          {#if !c.by_format}<p class="text-muted-foreground">Compares metadata, not individual values.</p>{/if}
        </div>
      {/if}
      <ResourceSummaryView summary={shown.summary} testid="resource-shown-summary" heading={false} />
    </section>
  {/if}

  <section class="min-w-0 flex-1 overflow-y-auto px-4 pb-4" class:hidden={!making} data-opener="resources-new" aria-label="Create a resource">
    {#if r.creatable.length === 0}
      <p class="text-muted-foreground">Select a resource to view its contents.</p>
    {:else}
      <div class="flex max-w-3xl flex-col gap-3">
        <div class="flex flex-wrap items-center gap-2">
          <Select value={r.chosen?.format ?? ''} onchange={(e) => r.choose(e.currentTarget.value)} data-testid="resource-create-format" aria-label="Resource format">
            {#each r.creatable as f (f.format)}<option value={f.format}>{f.format} ({f.suffix})</option>{/each}
          </Select>
          <span>from</span>
          <Button variant={r.source === null ? 'default' : 'outline'} size="xs" onclick={() => r.pickSource()} data-testid="resource-create-source">{r.source === null ? 'Choose file…' : 'Change file…'}</Button>
          <span class="min-w-0 truncate text-muted-foreground" title={r.source ?? undefined} data-testid="resource-create-source-path">{r.source ?? 'No file selected'}</span>
        </div>
        {#if r.chosen?.source}
          <p class="text-muted-foreground">{r.chosen.source.description}</p>
          <div class="flex flex-wrap items-center gap-2">
            {#if r.presets.length > 0}
              <label for="resource-create-preset">Template</label>
              <Select id="resource-create-preset" value={r.preset ?? ''} onchange={(e) => r.applyPreset(e.currentTarget.value)} data-testid="resource-create-preset">
                <option value="" disabled>Select a template</option>
                {#each r.presets as p (p.id)}<option value={p.id} title={p.description}>{p.name}</option>{/each}
              </Select>
            {/if}
            <label class="ml-auto flex items-center gap-1">
              <input type="checkbox" checked={r.raw} onchange={(e) => r.setRaw(e.currentTarget.checked)} data-testid="resource-create-raw" />
              Edit as JSON
            </label>
          </div>
          {#if r.preset}
            <p class="text-muted-foreground" data-testid="resource-create-preset-note">{r.presets.find((p) => p.id === r.preset)?.description} Every value below stays editable and is saved in full.</p>
          {/if}
          {#if r.raw}
            <textarea class="h-56 w-full rounded-md bg-field p-2 font-mono" bind:value={r.rawText} oninput={() => (r.preview = null)} data-testid="resource-create-json" aria-label="Options as JSON"></textarea>
          {:else}
            <div class="grid grid-cols-[10rem_minmax(0,1fr)] items-start gap-x-3 gap-y-1.5">
              {#each direct as field (field.key)}{@render option(field, 0)}{/each}
            </div>
            {#each grouped as group (group.key)}
              <details class="ov-part" data-testid="resource-group-{group.key}">
                <summary><span class="font-semibold">{words(group.key)}</span> <span class="text-muted-foreground">{filled(group.fields) > 0 ? `${filled(group.fields)} of ${group.fields.length} set` : 'as usual'}{group.description ? ` – ${group.description}` : ''}</span></summary>
                <div class="mt-3 grid grid-cols-[10rem_minmax(0,1fr)] items-start gap-x-3 gap-y-1.5">
                  {#each group.fields as field, i (field.key)}
                    {@const parent = field.path.slice(0, -1).join('.')}
                    {#if field.path.length > 2 && (i === 0 || group.fields[i - 1]!.path.slice(0, -1).join('.') !== parent)}
                      <div class="col-span-2 pt-2 font-medium" style="padding-left: {(field.path.length - 3) * 0.75}rem" title={r.groups.get(parent)?.description} data-testid="resource-group-{parent}">{words(field.path.at(-2)!)}</div>
                    {/if}
                    {@render option(field, field.path.length - 2)}
                  {/each}
                </div>
              </details>
            {/each}
          {/if}
          {#if r.optionsError}<p class="text-destructive" data-testid="resource-create-options-error">{r.optionsError}</p>{/if}
          <div class="flex flex-wrap items-center gap-2">
            <Button variant="outline" size="xs" disabled={r.source === null} onclick={() => r.runPreview()} data-testid="resource-create-preview">Preview</Button>
            <Button size="xs" disabled={r.source === null} onclick={() => r.create()} data-testid="resource-create-save">Save as…</Button>
            {#if r.created}
              <span class="min-w-0 truncate text-success" title={r.created.files[0]} data-testid="resource-created">created {r.created.files[0]}</span>
              <Button variant="outline" size="xs" onclick={() => r.useCreated()} data-testid="resource-created-use">Use in this workflow</Button>
              <Button variant="outline" size="xs" onclick={() => r.createStarter()} title="Creates a workflow for this resource, for a model with preprocessing, inference and decoder." data-testid="resource-created-starter">Test in new workflow…</Button>
            {/if}
          </div>
          {#if r.preview}
            <div class="ov-part">
              <p class="pb-2 text-muted-foreground">Preview. Nothing has been written yet.</p>
              <ResourceSummaryView summary={r.preview} testid="resource-preview" />
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </section>
</div>

{#if fetching}<PretrainedModels {model} close={() => (fetching = false)} />{/if}
