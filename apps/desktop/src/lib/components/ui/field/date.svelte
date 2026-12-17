<script lang="ts">
  // A day, as `2026-12-14`: typed, or taken from a month.
  import CalendarDays from '@lucide/svelte/icons/calendar-days';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { Popup } from '../popup';

  let { value = $bindable(''), label = 'Date', class: more = '' }: { value?: string; label?: string; class?: string } = $props();
  let place = $state<HTMLElement>();
  let month = $state<{ y: number; m: number } | null>(null);
  const two = (n: number) => String(n).padStart(2, '0');
  const iso = (y: number, m: number, d: number) => `${y}-${two(m + 1)}-${two(d)}`;
  const today = new Date();
  const read = (text: string) => {
    const [, y, m, d] = (/^(\d{4})-(\d\d)-(\d\d)$/.exec(text) ?? []).map(Number);
    if (y === undefined || m === undefined || d === undefined) return null;
    const at = new Date(y, m - 1, d);
    return at.getMonth() === m - 1 && at.getDate() === d ? at : null;
  };
  const wrong = $derived(value !== '' && read(value) === null);
  function open(): void {
    const at = read(value) ?? today;
    month = { y: at.getFullYear(), m: at.getMonth() };
  }
  const turn = (by: number) => {
    const at = new Date(month!.y, month!.m + by, 1);
    month = { y: at.getFullYear(), m: at.getMonth() };
  };
  /** Monday first; what is before the first day stays empty. */
  const days = $derived.by(() => {
    if (!month) return [];
    const before = (new Date(month.y, month.m, 1).getDay() + 6) % 7;
    const many = new Date(month.y, month.m + 1, 0).getDate();
    return [...Array<null>(before).fill(null), ...Array.from({ length: many }, (_, i) => i + 1)];
  });
</script>

<span class="relative inline-flex {more}" bind:this={place}>
  <input class="ov-field w-full pr-7!" bind:value placeholder="YYYY-MM-DD" aria-label={label} aria-invalid={wrong} title={wrong ? 'A day as year-month-day, for example 2026-12-14' : undefined} spellcheck="false" autocomplete="off" />
  <button type="button" class="ov-quiet absolute! top-0 right-0 h-full" aria-label="Choose a day" aria-expanded={month !== null} title="Choose a day" onclick={() => (month ? (month = null) : open())}><CalendarDays class="size-3.5" /></button>
</span>
{#if month && place}
  <Popup anchor={place} align="end" role="dialog" {label} class="w-60 p-2" onclose={() => (month = null)}>
    <div class="flex items-center gap-1 pb-1">
      <button type="button" class="ov-quiet" aria-label="Month before" onclick={() => turn(-1)}><ChevronLeft class="size-3.5" /></button>
      <span class="flex-1 text-center font-semibold" aria-live="polite">{new Date(month.y, month.m, 1).toLocaleDateString('en', { month: 'long', year: 'numeric' })}</span>
      <button type="button" class="ov-quiet" aria-label="Month after" onclick={() => turn(1)}><ChevronRight class="size-3.5" /></button>
    </div>
    <div class="grid grid-cols-7 text-center text-2xs">
      {#each ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'] as d (d)}<span class="py-1 text-muted-foreground">{d}</span>{/each}
      {#each days as d, i (i)}
        {#if d === null}<span></span>{:else}
          {@const day = iso(month.y, month.m, d)}
          <button type="button" class="h-7 rounded-md hover:bg-accent active:bg-pressed {day === value ? 'bg-primary! text-primary-foreground' : ''} {day === iso(today.getFullYear(), today.getMonth(), today.getDate()) ? 'font-bold' : ''}" aria-pressed={day === value} onclick={() => ((value = day), (month = null))}>{d}</button>
        {/if}
      {/each}
    </div>
  </Popup>
{/if}
