<script lang="ts" module>
  /** Where the value of a setting comes from. */
  export type SettingSource = 'set' | 'default' | 'unset';
</script>

<script lang="ts">
  // One setting of a studio form, shown as a property of a node is
  // (docs/ux/design-system.md#properties): its name, its value, and where that
  // value comes from. A value set here differs from the default and has the
  // blue point that goes back to it; a value that is not set is the default,
  // said in muted words beside it. Meaning, range and default are in the title.
  // The control is the caller's, from components/ui.
  import type { Snippet } from 'svelte';

  let {
    name,
    source,
    description = '',
    range = '',
    fallback = null,
    required = false,
    disabled = false,
    onreset = null,
    testid = undefined,
    resetTestid = undefined,
    children,
  }: {
    name: string;
    /** `set`: given here; `default`: the default holds; `unset`: nothing is given and there is no default. */
    source: SettingSource;
    description?: string;
    /** What a value may be, in words ("0 to 10 mm"). */
    range?: string;
    /** The default, in words, or null when there is none. */
    fallback?: string | null;
    required?: boolean;
    disabled?: boolean;
    /** Goes back to the default (or clears a value without one); without it the point says only that the value differs. */
    onreset?: (() => void) | null;
    testid?: string;
    resetTestid?: string;
    children: Snippet;
  } = $props();

  const says = $derived(
    [description, range && `Range: ${range}`, fallback !== null && `Default: ${fallback}`, source === 'set' ? 'Set here.' : source === 'default' ? 'The default holds.' : ''].filter(Boolean).join('\n'),
  );
</script>

<div class="ov-row" role="group" aria-label={name} title={says} data-testid={testid} data-source={source}>
  <span class="flex min-w-0 items-center gap-1.5">
    <span class="truncate" class:text-foreground={source === 'set'}>{name}{required ? ' *' : ''}</span>
    {#if source === 'set' && (fallback !== null || onreset)}
      {#if onreset && !disabled}
        <button
          type="button"
          class="ov-modified"
          aria-label="Reset {name}"
          title={fallback === null ? 'Set here. Click to clear it.' : `Differs from the default (${fallback}). Click to go back to it.`}
          onclick={(e) => {
            e.preventDefault();
            onreset();
          }}
          data-testid={resetTestid}
        ></button>
      {:else if fallback !== null}
        <span class="ov-modified" aria-label="Differs from the default" role="img"></span>
      {/if}
    {/if}
  </span>
  <div class="flex min-w-0 items-center gap-1.5">
    <div class="min-w-0 flex-1">{@render children()}</div>
    {#if source === 'default'}<span class="shrink-0 text-2xs text-muted-foreground" data-role="default">default</span>{/if}
  </div>
</div>
