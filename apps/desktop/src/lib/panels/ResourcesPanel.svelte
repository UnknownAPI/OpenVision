<script lang="ts">
  // Resource files (ADR 0042, ADR 0057), the Model Manager among them: the
  // files the document's loader nodes read, checked now (missing, changed,
  // another version than the one pinned); a file read and shown; and a new
  // resource created from a source file (a model file and its description)
  // with a form built from the format's options schema, or the options as
  // JSON. Generic: no format is named here.
  import { Button } from '$lib/components/ui/button';
  import type { ResourceUse } from '$lib/bindings/ResourceUse';
  import type { AppModel } from '$lib/state/app.svelte';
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
    if (use.path === null) return { text: 'no fixed path', cls: 'text-muted-foreground', title: 'The path is not a constant; it is known when the workflow runs.' };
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
</script>

<div class="flex h-full min-h-0 text-xs" data-testid="resources-panel">
  <section class="flex min-w-0 flex-1 flex-col border-r" aria-label="Resources of the workflow">
    <div class="flex items-center gap-1 border-b px-2 py-1">
      <span class="font-semibold">In this workflow</span>
      <span class="text-muted-foreground">{r.uses.length} referenced</span>
      <Button variant="ghost" size="xs" onclick={() => r.refresh()} data-testid="resources-refresh">Check again</Button>
      <Button variant="ghost" size="xs" onclick={() => model.useResourceFile().then(() => r.refresh())} data-testid="resources-use">Use a saved file…</Button>
      <Button variant="ghost" size="xs" onclick={() => r.inspect()} data-testid="resources-inspect">Inspect a file…</Button>
      {#if stale}<span class="text-muted-foreground" data-testid="resources-stale">checking…</span>{/if}
    </div>
    <div class="min-h-0 flex-1 overflow-auto">
      <table class="w-full border-collapse" data-testid="resource-uses">
        <thead>
          <tr class="border-b text-left text-muted-foreground">
            <th class="px-2 font-normal">node</th>
            <th class="pr-2 font-normal">file</th>
            <th class="pr-2 font-normal">name</th>
            <th class="pr-2 font-normal">version</th>
            <th class="pr-2 font-normal">status</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each r.uses as use (`${use.subgraph ?? ''}/${use.node}`)}
            {@const s = status(use)}
            <tr class="border-b" data-testid="resource-use-{use.node}">
              <td class="px-2">
                <button class="underline-offset-2 hover:underline" onclick={() => model.revealNode(use.subgraph ?? null, use.node)}>
                  {use.subgraph ? `${use.subgraph} › ` : ''}{use.node}
                </button>
              </td>
              <td class="pr-2 break-all">{use.path ?? '—'}</td>
              <td class="pr-2">{use.info?.summary.name ?? ''}</td>
              <td class="pr-2" data-testid="resource-use-{use.node}-version">{pinned(use, 'version') ?? use.info?.summary.details.version ?? ''}</td>
              <td class="pr-2 {s.cls}" title={s.title} data-testid="resource-use-{use.node}-status">{s.text}</td>
              <td class="pr-2 whitespace-nowrap">
                {#if use.info}<Button variant="ghost" size="xs" onclick={() => r.show(use)} data-testid="resource-use-{use.node}-details">Details</Button>{/if}
                <Button variant="ghost" size="xs" onclick={() => r.replace(use)} data-testid="resource-use-{use.node}-replace">Replace…</Button>
              </td>
            </tr>
          {:else}
            <tr><td colspan="6" class="px-2 py-1 text-muted-foreground">No node of this workflow reads a resource file.</td></tr>
          {/each}
        </tbody>
      </table>
      {#if r.shown}
        <div class="border-t p-2" data-testid="resource-shown">
          <div class="mb-1 flex items-center gap-2">
            <span class="font-semibold">{r.shown.format.format} v{r.shown.version}</span>
            <span class="text-muted-foreground">{r.shown.ty}, {r.shown.bytes} bytes, {r.shown.files.length} files</span>
            <Button variant="ghost" size="xs" onclick={() => r.createStarter(r.shown?.files[0])} data-testid="resource-shown-starter">Test in a new workflow…</Button>
            <Button variant="ghost" size="xs" onclick={() => (r.shown = null)}>Close</Button>
          </div>
          <ResourceSummaryView summary={r.shown.summary} testid="resource-shown-summary" />
        </div>
      {/if}
    </div>
  </section>

  <section class="flex min-w-0 flex-1 flex-col" aria-label="Create a resource">
    <div class="flex flex-wrap items-center gap-1 border-b px-2 py-1">
      <span class="font-semibold">Create from a file</span>
      {#if r.creatable.length === 0}
        <span class="text-muted-foreground">No resource format can be created from another file.</span>
      {:else}
        <select
          class="rounded border bg-background px-1"
          value={r.chosen?.format ?? ''}
          onchange={(e) => r.choose(e.currentTarget.value)}
          data-testid="resource-create-format"
          aria-label="Resource format"
        >
          {#each r.creatable as f (f.format)}<option value={f.format}>{f.format} ({f.suffix})</option>{/each}
        </select>
        <Button variant="ghost" size="xs" onclick={() => r.pickSource()} data-testid="resource-create-source">Choose source file…</Button>
        <span class="break-all text-muted-foreground" data-testid="resource-create-source-path">{r.source ?? 'no file chosen'}</span>
      {/if}
    </div>
    {#if r.chosen?.source}
      <div class="min-h-0 flex-1 overflow-auto p-2">
        <p class="mb-2 text-muted-foreground">{r.chosen.source.description}</p>
        {#if r.presets.length > 0}
          <div class="mb-2 flex flex-wrap items-center gap-1">
            <label for="resource-create-preset">Preset</label>
            <select
              id="resource-create-preset"
              class="rounded border bg-background px-1"
              value={r.preset ?? ''}
              onchange={(e) => r.applyPreset(e.currentTarget.value)}
              data-testid="resource-create-preset"
            >
              <option value="" disabled>choose to fill the form…</option>
              {#each r.presets as p (p.id)}<option value={p.id} title={p.description}>{p.name}</option>{/each}
            </select>
            {#if r.preset}
              <span class="text-muted-foreground" data-testid="resource-create-preset-note">
                {r.presets.find((p) => p.id === r.preset)?.description} Every value below stays editable and is saved in full.
              </span>
            {/if}
          </div>
        {/if}
        <label class="mb-2 flex items-center gap-1">
          <input type="checkbox" checked={r.raw} onchange={(e) => r.setRaw(e.currentTarget.checked)} data-testid="resource-create-raw" />
          Edit the options as JSON
        </label>
        {#if r.raw}
          <textarea
            class="h-40 w-full rounded border bg-background p-1 font-mono"
            bind:value={r.rawText}
            oninput={() => (r.preview = null)}
            data-testid="resource-create-json"
            aria-label="Options as JSON"
          ></textarea>
        {:else}
          <div class="grid grid-cols-[auto_1fr] items-start gap-x-2 gap-y-1">
            {#each r.fields as field, i (field.key)}
              {@const parent = field.path.slice(0, -1).join('.')}
              {#if parent !== '' && (i === 0 || r.fields[i - 1]!.path.slice(0, -1).join('.') !== parent)}
                {@const group = r.groups.get(parent)}
                <div class="col-span-2 mt-1 border-b font-semibold" style="padding-left: {(field.path.length - 2) * 0.75}rem" title={group?.description} data-testid="resource-group-{parent}">
                  {parent}
                  {#if group?.description}<span class="font-normal text-muted-foreground"> — {group.description}</span>{/if}
                </div>
              {/if}
              <label
                for="resource-option-{field.key}"
                class="pt-0.5 whitespace-nowrap"
                style="padding-left: {(field.path.length - 1) * 0.75}rem"
                title={field.description}
              >
                {field.label}{#if field.required}<span class={field.path.length === 1 ? 'text-destructive' : 'text-muted-foreground'} title={field.path.length === 1 ? 'required' : 'required when this object is given'}>*</span>{/if}
              </label>
              {#if field.kind === 'choice'}
                <select
                  id="resource-option-{field.key}"
                  class="rounded border bg-background px-1"
                  value={r.text[field.key] ?? ''}
                  onchange={(e) => r.setField(field.key, e.currentTarget.value)}
                  data-testid="resource-option-{field.key}"
                >
                  <option value="">—</option>
                  {#each field.choices as choice (choice)}<option value={choice}>{choice}</option>{/each}
                </select>
              {:else if field.kind === 'lines' || field.kind === 'json'}
                <textarea
                  id="resource-option-{field.key}"
                  class="h-16 rounded border bg-background p-1 {field.kind === 'json' ? 'font-mono' : ''}"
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
                  class="rounded border bg-background px-1"
                  type={field.kind === 'number' ? 'number' : 'text'}
                  step={field.kind === 'number' ? 'any' : undefined}
                  placeholder={field.kind === 'numbers' ? 'numbers, separated by commas' : field.placeholder}
                  title={field.description}
                  value={r.text[field.key] ?? ''}
                  oninput={(e) => r.setField(field.key, e.currentTarget.value)}
                  data-testid="resource-option-{field.key}"
                />
              {/if}
            {/each}
          </div>
        {/if}
        {#if r.optionsError}<p class="mt-1 text-destructive" data-testid="resource-create-options-error">{r.optionsError}</p>{/if}
        <div class="mt-2 flex items-center gap-1">
          <Button variant="outline" size="xs" disabled={r.source === null} onclick={() => r.runPreview()} data-testid="resource-create-preview">Preview</Button>
          <Button variant="outline" size="xs" disabled={r.source === null} onclick={() => r.create()} data-testid="resource-create-save">Save as…</Button>
          {#if r.created}
            <span class="text-success" data-testid="resource-created">created {r.created.files[0]}</span>
            <Button variant="ghost" size="xs" onclick={() => r.useCreated()} data-testid="resource-created-use">Use in workflow</Button>
            <Button
              variant="ghost"
              size="xs"
              onclick={() => r.createStarter()}
              title="Writes and opens a workflow that tries this resource on its own: for a model, its preprocessing, inference and decoder. Run it, look at its outputs and tensors, try it on a dataset."
              data-testid="resource-created-starter">Test in a new workflow…</Button
            >
          {/if}
        </div>
        {#if r.preview}
          <div class="mt-2 border-t pt-2">
            <div class="mb-1 text-muted-foreground">Preview: nothing is written yet.</div>
            <ResourceSummaryView summary={r.preview} testid="resource-preview" />
          </div>
        {/if}
      </div>
    {/if}
  </section>
</div>
