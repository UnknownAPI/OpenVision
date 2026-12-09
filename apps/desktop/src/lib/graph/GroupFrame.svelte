<script lang="ts">
  // The frame of a visual group, drawn behind the nodes (in Svelte Flow's
  // back viewport layer, in canvas coordinates). Only the label bar takes
  // the pointer: the rest lets clicks and drags through to the canvas.
  import X from '@lucide/svelte/icons/x';
  import type { GroupFrame } from './groups';

  let { frame, onselect, onremove }: { frame: GroupFrame; onselect: () => void; onremove: () => void } = $props();
</script>

<div
  class="pointer-events-none absolute rounded-md border border-dashed border-sky-500/60 bg-sky-500/5"
  style:left="{frame.x}px"
  style:top="{frame.y}px"
  style:width="{frame.width}px"
  style:height="{frame.height}px"
  data-testid="group-{frame.id}"
>
  <div class="pointer-events-auto flex h-[22px] items-center gap-1 rounded-t-md bg-sky-500/15 px-1.5 text-[11px] text-sky-700 dark:text-sky-300">
    <button
      class="min-w-0 flex-1 truncate text-left font-medium"
      title="Select the {frame.members.length} node(s) of this group"
      data-testid="group-select-{frame.id}"
      onclick={onselect}>{frame.label}</button
    >
    <button class="opacity-60 hover:opacity-100" title="Remove the group (its nodes stay)" aria-label="Ungroup {frame.label}" onclick={onremove}
      ><X class="size-3" /></button
    >
  </div>
</div>
