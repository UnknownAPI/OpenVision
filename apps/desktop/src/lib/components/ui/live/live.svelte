<script lang="ts">
  // Whether something follows every change by itself: the workflow that runs
  // again after an edit, the picture that shows the newest result. One switch
  // with a light in it: off it is a ring, on it glows, and while it works the
  // ring turns. When it cannot follow, it says why and lets nothing be pressed.
  import { still } from '$lib/shell/motion';

  let {
    on,
    onchange,
    busy = false,
    blocked = '',
    label = 'Live',
    title = '',
    testid,
  }: {
    on: boolean;
    onchange: (on: boolean) => void;
    /** It is working on the newest change now. */
    busy?: boolean;
    /** Why it cannot follow; empty when it can. */
    blocked?: string;
    label?: string;
    /** What it does, said when the pointer rests on it. */
    title?: string;
    testid?: string;
  } = $props();

  const calm = $derived(still());
</script>

<button
  type="button"
  role="switch"
  aria-checked={on}
  aria-label={label}
  class="live"
  class:on
  class:busy={on && busy}
  class:calm
  disabled={blocked !== ''}
  title={blocked ? `${label}: off — ${blocked}` : `${title || label}${on ? ' (on)' : ' (off)'}`}
  data-testid={testid}
  data-state={blocked ? 'blocked' : on ? (busy ? 'working' : 'on') : 'off'}
  onclick={() => onchange(!on)}
>
  <span class="light" aria-hidden="true"><span class="core"></span></span>
  <span class="word @max-[34rem]:sr-only">{label}</span>
</button>

<style>
  .live {
    display: inline-flex;
    height: 1.75rem;
    flex-shrink: 0;
    align-items: center;
    gap: 0.4375rem;
    border-radius: 999px;
    padding: 0 0.6875rem 0 0.5625rem;
    font-size: 0.75rem;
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
    background: color-mix(in oklab, var(--primary) 16%, transparent);
    color: var(--foreground);
  }
  .live.on:hover {
    background: color-mix(in oklab, var(--primary) 24%, transparent);
  }
  .live:disabled {
    opacity: 0.5;
  }
  .live:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  .light {
    position: relative;
    display: flex;
    height: 0.875rem;
    width: 0.875rem;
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
    height: 0.375rem;
    width: 0.375rem;
    border-radius: 50%;
    background: transparent;
    transform: scale(0.4);
    transition:
      transform var(--motion-press) var(--ease),
      background var(--motion-press) var(--ease);
  }
  .on .light {
    border-color: var(--primary);
    opacity: 1;
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--primary) 22%, transparent);
  }
  .on .core {
    background: var(--primary);
    transform: scale(1);
  }
  .on:not(.calm):not(.busy) .light {
    animation: glow 2.4s ease-in-out infinite;
  }
  /* Working: the ring turns, the light stays. */
  .busy .light {
    border-color: color-mix(in oklab, var(--primary) 30%, transparent);
    border-top-color: var(--primary);
  }
  .busy:not(.calm) .light {
    animation: turn 0.8s linear infinite;
  }
  @keyframes glow {
    0%,
    100% {
      box-shadow: 0 0 0 2px color-mix(in oklab, var(--primary) 18%, transparent);
    }
    50% {
      box-shadow: 0 0 0 4px color-mix(in oklab, var(--primary) 8%, transparent);
    }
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
