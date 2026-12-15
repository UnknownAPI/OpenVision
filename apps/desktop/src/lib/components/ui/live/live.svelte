<script lang="ts" module>
  /** What a switch that follows every change is doing, as its owner knows it. */
  export type LiveState = 'idle' | 'pending' | 'running' | 'cancelling' | 'failed';
</script>

<script lang="ts">
  // Whether something follows every change by itself: the workflow that runs
  // again after an edit. One switch with a light in it. Its look is what the
  // owner says happens, never an animation of its own: off it is a ring; on and
  // waiting, a steady light; a change waiting to run, a light half lit; running
  // or stopping, the ring turns (in the warning colour while it stops); after a
  // run that failed, the light is red. When it cannot follow, it says why and
  // cannot be pressed. Without movement where a person wants none.
  import { still } from '$lib/shell/motion';

  let {
    on,
    onchange,
    state = 'idle',
    blocked = '',
    label = 'Live',
    title = '',
    testid,
  }: {
    on: boolean;
    onchange: (on: boolean) => void;
    /** What it is doing while on. */
    state?: LiveState;
    /** Why it cannot follow; empty when it can. */
    blocked?: string;
    label?: string;
    /** What it does, said when the pointer rests on it. */
    title?: string;
    testid?: string;
  } = $props();

  const calm = $derived(still());
  const SAYS: Record<LiveState, string> = {
    idle: 'on, runs after the next change',
    pending: 'on, a run is about to start',
    running: 'on, running',
    cancelling: 'on, stopping the run',
    failed: 'on, the last run failed',
  };
  const now = $derived(blocked ? 'unavailable' : on ? state : 'off');
  const says = $derived(blocked ? `unavailable: ${blocked}` : on ? SAYS[state] : 'off');
</script>

<button
  type="button"
  role="switch"
  aria-checked={on}
  class="live"
  class:on={on && !blocked}
  class:calm
  disabled={blocked !== ''}
  title="{title || label}: {says}"
  data-testid={testid}
  data-state={now}
  onclick={() => onchange(!on)}
>
  <span class="light" aria-hidden="true"><span class="core"></span></span>
  <span class="word @max-[34rem]:sr-only">{label}</span><span class="sr-only">, {says}</span>
</button>

<style>
  .live {
    display: inline-flex;
    height: calc(var(--spacing) * 7);
    flex-shrink: 0;
    align-items: center;
    gap: calc(var(--spacing) * 1.75);
    border-radius: 999px;
    padding: 0 calc(var(--spacing) * 2.75) 0 calc(var(--spacing) * 2.25);
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--muted-foreground);
    background: transparent;
    transition:
      background var(--motion-press) var(--ease),
      color var(--motion-press) var(--ease);
  }
  .live:hover:not(:disabled) {
    background: var(--accent);
    color: var(--foreground);
  }
  .live.on {
    background: color-mix(in oklab, var(--primary) 14%, transparent);
    color: var(--foreground);
  }
  .live.on:hover {
    background: color-mix(in oklab, var(--primary) 22%, transparent);
  }
  .live:active:not(:disabled) {
    background: var(--pressed);
  }
  .live.on:active:not(:disabled) {
    background: color-mix(in oklab, var(--primary) 28%, transparent);
  }
  .live:disabled {
    opacity: 0.5;
  }
  .live:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  .light {
    --tone: var(--primary);
    position: relative;
    display: flex;
    height: calc(var(--spacing) * 3.5);
    width: calc(var(--spacing) * 3.5);
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    border: 1.5px solid currentColor;
    opacity: 0.8;
    transition:
      border-color var(--motion-press) var(--ease),
      opacity var(--motion-press) var(--ease);
  }
  .core {
    height: calc(var(--spacing) * 1.5);
    width: calc(var(--spacing) * 1.5);
    border-radius: 50%;
    background: transparent;
    transform: scale(0.4);
    transition:
      transform var(--motion-press) var(--ease),
      background var(--motion-press) var(--ease),
      opacity var(--motion-press) var(--ease);
  }
  .on .light {
    border-color: var(--tone);
    opacity: 1;
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--tone) 20%, transparent);
  }
  .on .core {
    background: var(--tone);
    transform: scale(1);
  }
  /* A change is waiting for its run: half lit. */
  [data-state='pending'] .core {
    opacity: 0.45;
    transform: scale(0.7);
  }
  /* Working: the ring turns while the run does, and only then. */
  [data-state='running'] .light,
  [data-state='cancelling'] .light {
    border-color: color-mix(in oklab, var(--tone) 30%, transparent);
    border-top-color: var(--tone);
  }
  [data-state='cancelling'] .light,
  [data-state='cancelling'] .core {
    --tone: var(--warning);
  }
  [data-state='failed'] .light {
    --tone: var(--destructive);
  }
  .live:not(.calm)[data-state='running'] .light,
  .live:not(.calm)[data-state='cancelling'] .light {
    animation: turn 0.9s linear infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .light {
      animation: none !important;
    }
  }
</style>
