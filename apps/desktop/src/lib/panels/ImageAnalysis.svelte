<script lang="ts">
  // Charts of what the backend computed from an image's source pixels: the
  // histogram of the visible area and the intensity profile along the line
  // drawn with the profile tool. Nothing here reads pixels from the
  // display: both come from `imageHistogram` and `imageProfile`.
  import type { Histogram } from '$lib/bindings/Histogram';
  import type { Profile } from '$lib/bindings/Profile';

  let {
    histogram,
    profile,
    frame,
    origin,
    error,
  }: {
    histogram: Histogram | null;
    profile: Profile | null;
    /** The image's frame and the position of its pixel (0, 0) in it. */
    frame: string;
    origin: { x: number; y: number };
    error: string | null;
  } = $props();

  const WIDTH = 256;
  const HEIGHT = 64;
  const colours: Record<string, string> = { I: 'currentColor', R: '#ef4444', G: '#22c55e', B: '#3b82f6', A: '#a1a1aa' };
  const round = (value: number, digits = 2) => Number(value.toFixed(digits));

  /** Each histogram channel as a polyline, scaled to the fullest bin of any channel. */
  const histogramLines = $derived.by(() => {
    if (!histogram) return [];
    const top = Math.max(1, ...histogram.channels.flatMap((c) => c.bins));
    return histogram.channels.map((channel) => ({
      name: channel.name,
      points: channel.bins.map((n, v) => `${v + 0.5},${HEIGHT - (n / top) * HEIGHT}`).join(' '),
    }));
  });

  /** Each profile channel as a polyline over the profile's length, 0–255 vertically. */
  const profileLines = $derived.by(() => {
    if (!profile || profile.samples.length === 0) return [];
    const span = Math.max(1, profile.length);
    return profile.channels.map((name, index) => ({
      name,
      points: profile.samples.map((s) => `${(s.distance / span) * WIDTH},${HEIGHT - ((s.values[index] ?? 0) / 255) * HEIGHT}`).join(' '),
    }));
  });

  const inFrame = (x: number, y: number) => `(${round(x + origin.x)}, ${round(y + origin.y)})`;
</script>

<div class="flex shrink-0 gap-4 overflow-x-auto border-t px-2 py-1 font-mono text-[10px] text-muted-foreground" data-testid="image-analysis">
  {#if error}
    <span class="text-destructive" data-testid="analysis-error">{error}</span>
  {/if}
  {#if histogram}
    <figure class="m-0 flex flex-col gap-0.5" data-testid="histogram">
      <svg width={WIDTH} height={HEIGHT} viewBox="0 0 {WIDTH} {HEIGHT}" class="rounded-sm bg-background" role="img" aria-label="Histogram">
        {#each histogramLines as line (line.name)}
          <polyline points={line.points} fill="none" stroke={colours[line.name] ?? 'currentColor'} stroke-width="1" />
        {/each}
      </svg>
      <figcaption>
        histogram of {histogram.region.width}×{histogram.region.height} px at ({histogram.region.x}, {histogram.region.y})
        {#each histogram.channels as channel (channel.name)}
          <div data-testid="histogram-{channel.name}">
            {channel.name}: min {channel.min} max {channel.max} mean {round(channel.mean)} σ {round(channel.std_dev)}
          </div>
        {/each}
      </figcaption>
    </figure>
  {/if}
  {#if profile}
    <figure class="m-0 flex flex-col gap-0.5" data-testid="profile">
      <svg width={WIDTH} height={HEIGHT} viewBox="0 0 {WIDTH} {HEIGHT}" class="rounded-sm bg-background" role="img" aria-label="Intensity profile">
        {#each profileLines as line (line.name)}
          <polyline points={line.points} fill="none" stroke={colours[line.name] ?? 'currentColor'} stroke-width="1" />
        {/each}
      </svg>
      <figcaption data-testid="profile-caption">
        profile {inFrame(profile.from[0], profile.from[1])} → {inFrame(profile.to[0], profile.to[1])} in frame {frame}: length
        {round(profile.length)} px, angle <span data-testid="profile-angle">{round(profile.angle)}°</span>, {profile.samples.length} samples
        <span class="block text-muted-foreground">Exploratory measurement in pixels of the image frame (uncalibrated); published measurements come from the workflow.</span>
      </figcaption>
    </figure>
  {/if}
</div>
