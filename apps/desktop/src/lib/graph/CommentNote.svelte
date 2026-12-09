<script lang="ts">
  // A note on the canvas (`CanvasComment` in the layout sidecar), drawn in
  // canvas coordinates over the nodes. Dragged by its bar, edited in
  // place; every change is one layout update (and one undo step) when the
  // drag or the edit ends. It never reaches the workflow.
  import X from '@lucide/svelte/icons/x';
  import type { CanvasComment } from '$lib/bindings/CanvasComment';

  let {
    id,
    comment,
    zoom,
    onchange,
    onremove,
  }: { id: string; comment: CanvasComment; zoom: number; onchange: (comment: CanvasComment) => void; onremove: () => void } = $props();

  const COLOURS = ['#fde68a', '#bbf7d0', '#bfdbfe', '#fecaca', '#e9d5ff'];
  let text = $state('');
  let offset = $state<{ x: number; y: number } | null>(null);
  $effect(() => {
    text = comment.text;
  });

  let start: { x: number; y: number } | null = null;
  function down(event: PointerEvent) {
    if ((event.target as Element).closest('button')) return;
    event.preventDefault();
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    start = { x: event.clientX, y: event.clientY };
    offset = { x: 0, y: 0 };
  }
  function move(event: PointerEvent) {
    if (!start) return;
    offset = { x: (event.clientX - start.x) / zoom, y: (event.clientY - start.y) / zoom };
  }
  function up() {
    if (!start || !offset) return;
    const moved = Math.round(offset.x) !== 0 || Math.round(offset.y) !== 0;
    const next = { ...comment, x: Math.round(comment.x + offset.x), y: Math.round(comment.y + offset.y) };
    start = null;
    offset = null;
    if (moved) onchange(next);
  }
  function recolour() {
    const index = COLOURS.indexOf(comment.color ?? COLOURS[0]!);
    onchange({ ...comment, color: COLOURS[(index + 1) % COLOURS.length] });
  }
</script>

<div
  class="nodrag nopan nowheel pointer-events-auto absolute flex flex-col rounded-md border border-black/10 text-xs text-neutral-900 shadow-sm"
  style:left="{comment.x + (offset?.x ?? 0)}px"
  style:top="{comment.y + (offset?.y ?? 0)}px"
  style:width="{comment.width ?? 220}px"
  style:background={comment.color ?? COLOURS[0]}
  data-testid="comment-{id}"
>
  <div
    class="flex h-5 cursor-move items-center gap-1 rounded-t-md bg-black/5 px-1.5 text-[10px] text-neutral-600"
    role="button"
    tabindex="-1"
    aria-label="Move the comment"
    data-testid="comment-bar-{id}"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
  >
    <span class="flex-1">Comment</span>
    <button class="size-3 rounded-full border border-black/20" style:background={comment.color ?? COLOURS[0]} title="Change the colour" aria-label="Change the colour of the comment" onclick={recolour}></button>
    <button class="opacity-60 hover:opacity-100" title="Remove the comment" aria-label="Remove the comment" onclick={onremove}><X class="size-3" /></button>
  </div>
  <textarea
    class="min-h-12 resize-y bg-transparent px-1.5 py-1 outline-none"
    aria-label="Comment text"
    data-testid="comment-text-{id}"
    bind:value={text}
    onblur={() => {
      if (text !== comment.text) onchange({ ...comment, text });
    }}
  ></textarea>
</div>
