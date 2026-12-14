<!--
  The value that is changed in the picture: which one it is, the place of the
  handle that is chosen, through which placement it is seen, and what is wrong
  with it. It lies over the picture, beside the tools, and nothing moves for it.
-->
<script lang="ts">
  import type { Handle } from '$lib/bindings/Handle';
  import type { Placement } from '$lib/bindings/Placement';
  import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';

  let {
    label,
    size,
    error,
    hint,
    handle,
    placed,
    frame,
    placementKey = $bindable(),
    keyOf,
    describe,
    onmove,
    onremove,
    ondone,
  }: {
    label: string;
    /** Width and height, diameter, length and angle, as they are. */
    size: string | null;
    error: string | null;
    /** What the hand can do now. */
    hint: string | null;
    handle: Handle | null;
    placed: { frame: string; candidates: PlacementCandidate[]; used: PlacementCandidate | null } | null;
    frame: string;
    placementKey: string | null;
    keyOf: (candidate: PlacementCandidate) => string;
    describe: (placement: Placement) => string;
    onmove: (id: string, x: number, y: number) => void;
    /** Takes the chosen vertex out. */
    onremove: (id: string) => void;
    ondone: () => void;
  } = $props();

  const usable = $derived(placed?.candidates.filter((candidate) => !candidate.problem) ?? []);
  const stale = $derived(placed?.candidates.filter((candidate) => candidate.problem) ?? []);
</script>

{#snippet place(of: Handle, axis: 'x' | 'y')}
  <label class="flex items-center gap-1"
    >{axis}
    <input
      class="h-5 w-[4.75rem] rounded bg-field px-1 font-mono text-[11px]"
      type="number"
      step="any"
      aria-label="{of.name} {axis}"
      data-testid="handle-{axis}"
      value={Number(of[axis].toFixed(3))}
      onchange={(event) => {
        const to = event.currentTarget.valueAsNumber;
        onmove(of.id, axis === 'x' ? to : of.x, axis === 'y' ? to : of.y);
      }}
    /></label
  >
{/snippet}

<div class="ov-float pointer-events-auto flex max-w-full flex-wrap items-center gap-x-3 gap-y-0.5 px-2.5 py-1 text-[11px]" data-testid="edit-card">
  <span class="min-w-0 truncate" data-testid="overlay-editing"
    ><span class="text-muted-foreground">editing</span> <span class="font-medium">{label}</span>{#if error}: <span class="text-destructive" role="status">{error}</span>{/if}</span
  >
  {#if size && !handle}<span class="font-mono text-muted-foreground tabular-nums" data-testid="edit-size">{size}</span>{/if}
  {#if handle}
    <span class="flex items-center gap-1.5" data-testid="handle-entry" title="The arrow keys move it by one pixel, with Shift by ten; Escape lets it go">
      <span class="text-muted-foreground">{handle.name}</span>
      {@render place(handle, 'x')}
      {@render place(handle, 'y')}
      {#if handle.role === 'vertex'}
        <button class="rounded-md px-1 text-muted-foreground hover:bg-accent hover:text-foreground" title="Take this vertex out (Delete)" data-testid="handle-remove" onclick={() => onremove(handle.id)}>Remove</button>
      {/if}
    </span>
  {/if}
  {#if placed}
    {#if placed.used}
      <span class="min-w-0 truncate text-muted-foreground" data-testid="overlay-placement" title="The value stays in its own frame; the handles are mapped through this placement"
        >through {keyOf(placed.used)} ({describe(placed.used.placement)})</span
      >
    {:else}
      <span class="text-warning" data-testid="overlay-placement"
        >{usable.length > 1 ? 'choose a placement' : 'no placement'} of frame {placed.frame} in {frame}{#if stale.length > 0}; stale: {stale.map(keyOf).join(', ')}{/if}</span
      >
    {/if}
    {#if usable.length > 1}
      <select
        class="ov-select h-5 font-mono"
        aria-label="Placement"
        data-testid="placement-choice"
        value={placed.used ? keyOf(placed.used) : ''}
        onchange={(event) => (placementKey = event.currentTarget.value || null)}
      >
        <option value="">none</option>
        {#each usable as candidate (keyOf(candidate))}
          <option value={keyOf(candidate)}>{keyOf(candidate)}</option>
        {/each}
      </select>
    {/if}
  {/if}
  {#if hint}<span class="text-muted-foreground" data-testid="edit-hint">{hint}</span>{/if}
  <button class="ml-auto rounded-md px-1.5 font-medium text-primary hover:bg-accent" data-testid="edit-done" onclick={ondone}>Done</button>
</div>
