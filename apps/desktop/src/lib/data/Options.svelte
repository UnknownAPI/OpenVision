<script lang="ts">
  // A group of options, folded beside what it belongs to. A row says what is
  // set; opened in place it holds its form, one row at a time. What differs
  // from how it starts is marked on the row, counted on the fold, and goes
  // back with one press.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { tick, untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import { classOf, EFFECTS, GROUPS, optionOf, optionsIn, type GroupId } from './options';
  import OptionForm from './OptionForm.svelte';

  let { data, types, groups }: { data: DataModel; types: TypeMap; /** One is a fold of its own; several stand in one line, and one of them shows at a time. */ groups: GroupId[] } = $props();
  const shown = $derived(groups.find((g) => optionOf(data.option ?? '')?.group === g) ?? groups.find((g) => data.unfolded.includes(g)) ?? null);
  const differing = (g: GroupId) => optionsIn(g).filter((o) => o.differs?.(data)).length;
  let root = $state<HTMLElement | null>(null);
  const row = (id: string) => root?.querySelector<HTMLElement>(`[data-testid="option-${id}"] > div > button`);

  function fold(g: GroupId): void {
    const rest = data.unfolded.filter((x) => !groups.includes(x as GroupId));
    data.unfolded = shown === g ? rest : [...rest, g];
    if (shown !== null) data.option = null;
  }
  function close(id: string): void {
    data.unfolded = [...data.unfolded, optionOf(id)!.group];
    data.option = null;
    row(id)?.focus();
  }
  function key(e: KeyboardEvent, id: string): void {
    if (e.key !== 'Escape' || e.defaultPrevented || data.option !== id) return;
    e.preventDefault();
    e.stopPropagation();
    close(id);
  }
  // Led to from elsewhere, it is seen and has the focus.
  $effect(() => {
    const id = data.reveal;
    if (id === null || !root || !groups.includes(optionOf(id)?.group as GroupId)) return;
    untrack(() => (data.reveal = null));
    void tick().then(() => {
      row(id)?.focus({ preventScroll: true });
      row(id)?.scrollIntoView?.({ block: 'start' });
    });
  });
</script>

<div bind:this={root} class="flex min-h-0 flex-col" data-options>
  <div class="flex shrink-0 flex-wrap gap-1">
    {#each groups as g (g)}
      {@const n = differing(g)}
      <button class="flex h-7 items-center gap-1.5 rounded-lg px-2 font-medium {shown === g && groups.length > 1 ? 'bg-chosen' : 'text-muted-foreground hover:bg-accent hover:text-foreground'}" aria-expanded={shown === g} onclick={() => fold(g)} data-testid="options-{g}">
        <ChevronRight class="size-3 transition-transform {shown === g ? 'rotate-90' : ''}" />{GROUPS[g].title}
        <span class="font-normal opacity-70">{optionsIn(g).length}</span>
        {#if n > 0}<span class="font-normal text-primary" data-testid="differs-{g}">{n} changed</span>{/if}
      </button>
    {/each}
  </div>
  {#if shown}
    {@const about = shown === 'class' ? classOf(data) : null}
    <div class="flex min-h-0 max-w-4xl flex-col gap-px overflow-y-auto py-1 pl-4" role="group" aria-label={GROUPS[shown].title}>
      {#if about}<p class="px-2 pb-1 text-muted-foreground">About <span class="mx-0.5 inline-block size-2 rounded-full" style:background={about.color ?? 'var(--muted)'}></span> <span class="text-foreground">{about.name}</span></p>{/if}
      {#each optionsIn(shown) as o (o.id)}
        {@const on = data.option === o.id}
        {@const changed = o.differs?.(data) ?? false}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div class={on ? 'my-1 rounded-xl bg-field/50 ring-1 ring-border' : ''} role="group" aria-label={o.name} onkeydown={(e) => key(e, o.id)} data-testid="option-{o.id}" data-code={o.code}>
          <div class="flex items-center gap-1 rounded-lg pr-2 {on ? '' : 'hover:bg-accent'}">
            <button class="flex h-7.5 min-w-0 flex-1 items-center gap-3 px-2 text-left" aria-expanded={on} onclick={() => (on ? close(o.id) : (data.option = o.id))}>
              <span class="w-72 shrink-0 truncate" class:font-medium={on}>{o.name}</span>
              <span class="min-w-0 flex-1 truncate {changed ? '' : 'text-muted-foreground'}" data-testid="set-{o.id}">{o.says(data)}</span>
            </button>
            {#if changed}<button class="ov-modified" title="Not as it started. Press to take it back" aria-label="{o.name}: as it started" onclick={() => o.reset?.(data)} data-testid="reset-{o.id}"></button>{/if}
          </div>
          {#if on}
            <div class="px-3 pt-1 pb-3">
              <OptionForm {data} {types} id={o.id} />
              <div class="mt-3 flex items-center gap-2 border-t pt-2 text-muted-foreground">
                <span class="min-w-0 flex-1">{EFFECTS[o.effect]}</span>
                {#if changed}<Button size="xs" variant="outline" onclick={() => o.reset?.(data)}>As it started</Button>{/if}
              </div>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
