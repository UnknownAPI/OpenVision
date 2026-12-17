<script lang="ts">
  // Samples as points, coloured by their label. Drawn on a canvas, so that
  // many points cost no elements.
  import type { MapPoint } from '$lib/bindings/data/MapPoint';

  let { points, look }: { points: MapPoint[]; look: (sample: string) => void } = $props();
  const COLORS = ['#0072b2', '#e69f00', '#009e73', '#cc79a7', '#56b4e9', '#d55e00', '#8c8c00'];
  const SIZE = 420;
  const EDGE = 12;

  const labels = $derived([...new Set(points.map((p) => p.label ?? 'no single label'))].sort());
  const color = (label: string) => COLORS[labels.indexOf(label) % COLORS.length]!;
  const places = $derived.by(() => {
    let [x0, x1, y0, y1] = [Infinity, -Infinity, Infinity, -Infinity];
    for (const p of points) [x0, x1, y0, y1] = [Math.min(x0, p.x), Math.max(x1, p.x), Math.min(y0, p.y), Math.max(y1, p.y)];
    const scale = (SIZE - 2 * EDGE) / Math.max(x1 - x0, y1 - y0, 1e-12);
    return points.map((p) => [EDGE + (p.x - x0) * scale, SIZE - EDGE - (p.y - y0) * scale] as const);
  });

  let canvas = $state<HTMLCanvasElement | null>(null);
  let at = $state<number | null>(null);
  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = SIZE * ratio;
    canvas.height = SIZE * ratio;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, SIZE, SIZE);
    places.forEach(([x, y], i) => {
      context.fillStyle = color(points[i]!.label ?? 'no single label');
      context.globalAlpha = i === at ? 1 : 0.7;
      context.beginPath();
      context.arc(x, y, i === at ? 6 : 3, 0, 2 * Math.PI);
      context.fill();
    });
  });
  function move(e: PointerEvent): void {
    const r = canvas!.getBoundingClientRect();
    let near = 8;
    let found: number | null = null;
    places.forEach(([x, y], i) => {
      const d = Math.hypot(x - (e.clientX - r.left), y - (e.clientY - r.top));
      if (d < near) [near, found] = [d, i];
    });
    at = found;
  }
</script>

<figure>
  <canvas
    bind:this={canvas}
    class="border rounded-md"
    style:width="{SIZE}px"
    style:height="{SIZE}px"
    onpointermove={move}
    onpointerleave={() => (at = null)}
    onclick={() => at !== null && look(points[at]!.sample)}
    aria-label="Map of {points.length} samples"
    data-testid="sample-map"
  ></canvas>
  <figcaption class="flex flex-wrap gap-x-3">
    {#each labels as l (l)}<span class="flex items-center gap-1"><span class="size-2 rounded-full" style:background={color(l)}></span>{l}</span>{/each}
    <span class="ml-auto font-mono">{at === null ? '' : points[at]!.sample}</span>
  </figcaption>
</figure>
