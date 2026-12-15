<script lang="ts">
  // A drawing that comes as data: shapes in the colours of the theme. Nothing
  // in it is interpreted; text is text.
  import type { Figure } from '$lib/bindings/Figure';
  import type { FigureShape } from '$lib/bindings/FigureShape';
  import type { FigureTone } from '$lib/bindings/FigureTone';

  let { figure }: { figure: Figure } = $props();

  const TONES: Record<FigureTone, string> = {
    line: 'var(--foreground)',
    faint: 'var(--muted-foreground)',
    part: 'var(--input)',
    accent: 'var(--primary)',
    second: 'var(--plot-2)',
    good: 'var(--success)',
    bad: 'var(--destructive)',
  };
  const id = `figure-${Math.random().toString(36).slice(2, 8)}`;
  const points = (all: [number, number][]) => all.map(([x, y]) => `${x},${y}`).join(' ');
  const gray = (v: number) => `rgb(${v} ${v} ${v})`;
  const ANCHOR = { start: 'start', middle: 'middle', end: 'end' } as const;
  type Measure = Extract<FigureShape, { draw: 'measure' }>;
  /** The two end marks of a dimension line, across it. */
  function ends(m: Measure): string {
    const [dx, dy] = [m.to[0] - m.from[0], m.to[1] - m.from[1]];
    const long = Math.hypot(dx, dy) || 1;
    const [nx, ny] = [(-dy / long) * 5, (dx / long) * 5];
    return [m.from, m.to].map(([x, y]) => `M${x + nx},${y + ny}L${x - nx},${y - ny}`).join('');
  }
</script>

<figure class="figure" data-testid="learn-figure">
  <svg viewBox="0 0 {figure.width} {figure.height}" role="img" aria-labelledby="{id}-d" style="max-width:{figure.width * 1.3}px">
    <desc id="{id}-d">{figure.describes}</desc>
    <defs>
      {#each Object.entries(TONES) as [tone, colour] (tone)}
        <marker id="{id}-{tone}" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0L8,4L0,8z" fill={colour} /></marker>
      {/each}
    </defs>
    {#each figure.shapes as shape, i (i)}
      {#if shape.draw === 'line'}
        {#if shape.filled}
          <polygon points={points(shape.points)} fill={TONES[shape.tone]} fill-opacity={shape.tone === 'part' ? 1 : 0.28} />
        {:else}
          <polyline points={points(shape.points)} fill="none" stroke={TONES[shape.tone]} stroke-width="1.5" stroke-linejoin="round" stroke-linecap="round" stroke-dasharray={shape.dashed ? '4 3' : undefined} marker-end={shape.arrow ? `url(#${id}-${shape.tone})` : undefined} />
        {/if}
      {:else if shape.draw === 'box'}
        <rect x={shape.at[0] - shape.size[0] / 2} y={shape.at[1] - shape.size[1] / 2} width={shape.size[0]} height={shape.size[1]} rx="1.5" transform="rotate({shape.angle} {shape.at[0]} {shape.at[1]})" fill={shape.filled ? TONES[shape.tone] : 'none'} fill-opacity={shape.filled && shape.tone !== 'part' ? 0.28 : 1} stroke={shape.filled ? 'none' : TONES[shape.tone]} stroke-width="1.5" stroke-dasharray={shape.dashed ? '4 3' : undefined} />
      {:else if shape.draw === 'disc'}
        <circle cx={shape.at[0]} cy={shape.at[1]} r={shape.radius} fill={shape.filled ? TONES[shape.tone] : 'none'} stroke={shape.filled ? 'none' : TONES[shape.tone]} stroke-width="1.5" stroke-dasharray={shape.dashed ? '4 3' : undefined} />
      {:else if shape.draw === 'measure'}
        <g stroke={TONES[shape.tone]} stroke-width="1.2">
          <line x1={shape.from[0]} y1={shape.from[1]} x2={shape.to[0]} y2={shape.to[1]} marker-start="url(#{id}-{shape.tone})" marker-end="url(#{id}-{shape.tone})" />
          <path d={ends(shape)} />
        </g>
        <text x={(shape.from[0] + shape.to[0]) / 2} y={(shape.from[1] + shape.to[1]) / 2 - 5} text-anchor="middle" fill={TONES[shape.tone]}>{shape.text}</text>
      {:else if shape.draw === 'text'}
        <text x={shape.at[0]} y={shape.at[1]} text-anchor={ANCHOR[shape.align]} fill={TONES[shape.tone]}>{shape.text}</text>
      {:else if shape.draw === 'pixels'}
        {#each shape.rows as row, y (y)}
          {#each row as value, x (x)}
            <rect x={shape.at[0] + x * shape.cell} y={shape.at[1] + y * shape.cell} width={shape.cell} height={shape.cell} fill={gray(value)} stroke="var(--panel)" stroke-width={shape.cell > 6 ? 0.6 : 0} />
          {/each}
        {/each}
      {/if}
    {/each}
  </svg>
  <figcaption>{figure.caption}</figcaption>
</figure>

<style>
  .figure {
    margin: 0.75rem 0;
    padding: 0.75rem;
    border-radius: var(--radius-lg);
    background: var(--field);
  }
  svg {
    display: block;
    width: 100%;
    height: auto;
    margin: 0 auto;
    overflow: visible;
    font-size: var(--text-2xs);
    font-family: var(--font-sans);
  }
  figcaption {
    margin-top: 0.5rem;
    color: var(--muted-foreground);
  }
</style>
