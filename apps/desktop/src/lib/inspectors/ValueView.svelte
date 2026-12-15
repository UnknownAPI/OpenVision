<script lang="ts">
  // Read-only, recursive display of a run-time value.
  //
  // Driven by the value summary the backend sends: scalars, enum variants
  // (shown with the label from the type definition), quantities (with the
  // symbol of their unit), lists, optionals, structures, images (metadata only) and opaque values with the named
  // parts they expose. A specialised inspector registered for the value's
  // type identifier takes precedence at any depth.
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { listInspectors, typeInspectors } from '$lib/extensibility/registry';
  import { formatTensor, formatValue } from '$lib/format';
  import { formatType, typeArgs, typeHead, type TypeMap } from '$lib/types';
  import { emphasis, emphasize } from '$lib/state/emphasis.svelte';
  import ValueView from './ValueView.svelte';

  let {
    value,
    types,
    image = null,
    depth = 0,
    source = null,
  }: {
    value: ValueSummary;
    types: TypeMap;
    image?: ImageInfo | null;
    depth?: number;
    /** The run value shown (node path and port), for linking to overlays. */
    source?: string | null;
  } = $props();

  const structured = $derived(typeof value === 'object' && value !== null);
  const head = $derived(
    typeof value === 'object' && value !== null && 'type' in value ? typeHead(value.type) : null,
  );
  const Custom = $derived(head === null ? undefined : typeInspectors.get(head));
  /** A list inspector registered for the type of the list's items. */
  const ListCustom = $derived.by(() => {
    if (typeof value !== 'object' || value === null || !('kind' in value) || value.kind !== 'list') return undefined;
    const item = typeArgs(value.type)[0];
    const itemHead = item === undefined ? null : typeHead(item);
    return itemHead === null ? undefined : listInspectors.get(itemHead);
  });
  /** The items of a list drawn in the viewer are linked to their overlays (ADR 0059): which one is emphasised. */
  const linked = $derived(depth === 0 ? source : null);
  const emphasised = $derived(linked !== null && emphasis.current?.key === linked ? emphasis.current.item : null);
  /** Brings the emphasised row into view, when it was chosen in the image. */
  function shown(node: HTMLElement, on: boolean) {
    const look = (now: boolean) => now && node.scrollIntoView?.({ block: 'nearest' });
    look(on);
    return { update: look };
  }
  // Deep values start collapsed below the second level.
  let open = $state(true);
  $effect.pre(() => {
    open = depth < 2;
  });
</script>

{#if Custom}
  <Custom {value} {image} {types} />
{:else if ListCustom && typeof value === 'object' && value !== null && 'kind' in value && value.kind === 'list'}
  <ListCustom items={value.items} len={value.len} {types} source={depth === 0 ? source : null} />
{:else if !structured}
  <span class="ov-value text-xs" data-testid="value-scalar">{formatValue(value, types)}</span>
{:else if typeof value === 'object' && 'kind' in value}
  {#if value.kind === 'enum'}
    <span class="font-mono text-xs" data-testid="value-enum" title="{formatType(value.type, types)} · {value.variant}">
      {formatValue(value, types)}
    </span>
  {:else if value.kind === 'quantity'}
    <span class="ov-value text-xs" data-testid="value-quantity" title="{formatType(value.type, types)} · {value.unit}">
      {formatValue(value, types)}
    </span>
  {:else if value.kind === 'optional'}
    {#if value.value === null}
      <span class="ov-missing font-mono text-xs" data-testid="value-none">none</span>
    {:else}
      <ValueView value={value.value} {types} {depth} />
    {/if}
  {:else if value.kind === 'list'}
    <div data-testid="value-list">
      <button class="font-mono text-2xs text-muted-foreground hover:text-foreground" onclick={() => (open = !open)}>
        {open ? '▾' : '▸'} {formatType(value.type, types)} · {value.len} item{value.len === 1 ? '' : 's'}
      </button>
      {#if open}
        <div class="ml-1 border-l pl-1.5" role={linked !== null ? 'listbox' : undefined} aria-label={linked !== null ? 'Items, linked to the image viewer' : undefined}>
          {#each value.items as item, index (index)}
            {#if linked !== null}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                class="flex cursor-pointer items-start gap-1.5 rounded-sm hover:bg-accent {emphasised === index ? 'bg-amber-400/25' : ''}"
                role="option"
                tabindex="-1"
                aria-selected={emphasised === index}
                title="Emphasise this item in the image viewer"
                data-testid="value-item-{index}"
                use:shown={emphasised === index}
                onclick={() => emphasize(linked, index)}
              >
                <span class="w-4 shrink-0 text-right font-mono text-2xs leading-5 text-muted-foreground">{index}</span>
                <div class="min-w-0 flex-1"><ValueView value={item} {types} depth={depth + 1} /></div>
              </div>
            {:else}
              <div class="flex items-start gap-1.5">
                <span class="w-4 shrink-0 text-right font-mono text-2xs leading-5 text-muted-foreground">{index}</span>
                <div class="min-w-0 flex-1"><ValueView value={item} {types} depth={depth + 1} /></div>
              </div>
            {/if}
          {/each}
          {#if value.len > value.items.length}
            <div class="font-mono text-2xs text-muted-foreground">… {value.len - value.items.length} more not shown</div>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <div data-testid="value-struct">
      <button class="font-mono text-2xs text-muted-foreground hover:text-foreground" onclick={() => (open = !open)}>
        {open ? '▾' : '▸'} {formatType(value.type, types)}
      </button>
      {#if open}
        <div class="ml-1 border-l pl-1.5">
          {#each value.fields as field (field.name)}
            <div class="flex items-start gap-1.5">
              <span class="w-20 shrink-0 truncate text-2xs leading-5 text-muted-foreground">{field.name}</span>
              <div class="min-w-0 flex-1"><ValueView value={field.value} {types} depth={depth + 1} /></div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
{:else if typeof value === 'object' && 'width' in value}
  <span class="block truncate font-mono text-xs" title={formatValue(value, types)} data-testid="value-image">{formatValue(value, types)}</span>
{:else if typeof value === 'object' && 'element' in value}
  <!-- The shape is what is asked for; the first elements take one line. -->
  <span class="block font-mono text-xs" title={formatValue(value, types)} data-testid="value-tensor">
    {formatTensor({ ...value, preview: [] })}{#if value.preview.length > 0}<span class="block truncate text-2xs text-muted-foreground">{value.preview.map((v) => (v === null ? 'NaN' : formatValue(v, types))).join(', ')}, …</span>{/if}
  </span>
{:else if typeof value === 'object'}
  <div data-testid="value-opaque">
    <span class="font-mono text-xs">{value.display}</span>
    {#if value.fields && value.fields.length > 0}
      <div class="ml-1 border-l pl-1.5">
        {#each value.fields as field (field.name)}
          <div class="flex items-start gap-1.5">
            <span class="w-20 shrink-0 truncate text-2xs leading-5 text-muted-foreground">{field.name}</span>
            <div class="min-w-0 flex-1"><ValueView value={field.value} {types} depth={depth + 1} /></div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}
