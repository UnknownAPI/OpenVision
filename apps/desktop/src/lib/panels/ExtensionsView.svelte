<script lang="ts">
  // What is installed: every extension the catalog names, with its version,
  // licence and what it adds, and the optional capabilities (native libraries)
  // with whether they are there. Read from the catalog; nothing here is
  // special to one extension.
  import { Section } from '$lib/components/ui/section';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  // Before the catalog is there, nothing is installed yet as far as the window knows.
  const catalog = $derived(model.catalog ?? { extensions: [], nodes: [], capabilities: [] });
  const version = (v: { major: number; minor: number; patch: number }) => `${v.major}.${v.minor}.${v.patch}`;
  const of = $derived(
    catalog.extensions.map((extension) => {
      const nodes = catalog.nodes.filter((n) => n.extension === extension.id);
      const categories = [...new Set(nodes.map((n) => n.definition.category || 'Other'))].sort();
      return { extension, nodes, categories };
    }),
  );
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;
</script>

<section class="h-full min-h-0 overflow-y-auto bg-panel pb-3" use:scrolled={[model.memory, 'extensions']} aria-label="Extensions" data-testid="extensions-view">
  <p class="ov-text px-3 pt-3 text-muted-foreground">{plural(catalog.extensions.length, 'extension')}, {plural(catalog.nodes.length, 'node type')}.</p>
  {#each of as { extension, nodes, categories } (extension.id)}
    <Section title={extension.name} summary="{version(extension.version)} · {plural(nodes.length, 'node')}" folds open={false} testid="extension-{extension.id}">
      <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-2xs">
        <dt class="text-muted-foreground">Identifier</dt><dd class="truncate font-mono" title={extension.id}>{extension.id}</dd>
        <dt class="text-muted-foreground">Version</dt><dd>{version(extension.version)}</dd>
        <dt class="text-muted-foreground">Licence</dt><dd data-testid="extension-licence">{extension.license}</dd>
        {#if extension.description}<dt class="text-muted-foreground">About</dt><dd>{extension.description}</dd>{/if}
        {#if categories.length > 0}<dt class="text-muted-foreground">Nodes</dt><dd>{categories.join(', ')}</dd>{/if}
      </dl>
    </Section>
  {/each}
  {#if catalog.capabilities.length > 0}
    <div class="ov-section">Optional capabilities</div>
    <ul class="px-3 text-2xs" data-testid="extension-capabilities">
      {#each catalog.capabilities as capability (capability.id)}
        <li class="py-0.5" title={capability.detail}>
          <span class={capability.available ? 'text-success' : 'text-muted-foreground'}>{capability.available ? 'Available' : 'Not available'}</span>
          <span class="ml-1">{capability.name}</span>
          <span class="text-muted-foreground"> · {plural(capability.node_types.length, 'node type')}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>
