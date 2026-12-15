<script lang="ts">
  // A text with suggestions: what is known is offered, anything else may be typed.
  import { Popup } from '../popup';

  let { value = $bindable(''), offers, label, placeholder = '', class: more = '', testid, onchange, onquery }: { value?: string; offers: readonly { value: string; text: string }[]; label: string; placeholder?: string; class?: string; testid?: string; onchange?: (value: string) => void; /** Who finds the offers; they are then shown as they come. */ onquery?: (words: string) => void } = $props();

  let input = $state<HTMLInputElement>();
  let open = $state(false);
  let narrowed = $state(false);
  let at = $state(-1);
  const id = $props.id();
  const shown = $derived.by(() => {
    const words = narrowed && !onquery ? value.trim().toLowerCase().split(/\s+/).filter(Boolean) : [];
    return offers.filter((o) => words.every((w) => `${o.value} ${o.text}`.toLowerCase().includes(w)));
  });
  // What a known value is called covers it until a person goes into the field.
  const known = $derived(offers.find((o) => o.value === value)?.text ?? '');
  const named = $derived(known !== '' && known !== value);
  function show(): void {
    if (open) return;
    [open, narrowed] = [true, false];
    at = offers.findIndex((o) => o.value === value);
    onquery?.('');
  }
  function take(next: string): void {
    value = next;
    open = false;
    onchange?.(next);
    input?.focus();
  }
  function key(event: KeyboardEvent): void {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (!open) return show();
      at = Math.max(0, Math.min(shown.length - 1, at + (event.key === 'ArrowDown' ? 1 : -1)));
      document.getElementById(`${id}-${at}`)?.scrollIntoView?.({ block: 'nearest' });
    } else if (event.key === 'Enter' && open && shown[at]) {
      event.preventDefault();
      take(shown[at]!.value);
    } else if (event.key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
    } else if (event.key === 'Tab') open = false;
  }
</script>

<span class="ov-suggest {more}">
<input
  class="ov-field ov-choice w-full"
  class:named
  bind:this={input}
  bind:value
  role="combobox"
  aria-label={label}
  aria-expanded={open}
  aria-controls="{id}-list"
  aria-autocomplete="list"
  aria-activedescendant={open && shown[at] ? `${id}-${at}` : undefined}
  {placeholder}
  autocomplete="off"
  spellcheck="false"
  data-testid={testid}
  onpointerdown={show}
  oninput={() => {
    [open, narrowed, at] = [true, true, 0];
    onquery?.(value);
  }}
  onchange={() => onchange?.(value)}
  onkeydown={key}
/>
{#if named}<span class="name" aria-hidden="true">{known}</span>{/if}
</span>
{#if open && input && shown.length > 0}
  <Popup anchor={input} fit role="presentation" class="ov-options" onclose={() => (open = false)}>
    <div class="ov-list" role="listbox" id="{id}-list" aria-label={label}>
      {#each shown as offer, i (offer.value)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div id="{id}-{i}" role="option" tabindex="-1" aria-selected={offer.value === value} data-here={i === at || undefined} onpointermove={() => (at = i)} onpointerdown={(e) => e.preventDefault()} onclick={() => take(offer.value)}>
          <span class="min-w-0 flex-1"><span class="block">{offer.text}</span>{#if offer.text !== offer.value}<small class="font-mono">{offer.value}</small>{/if}</span>
        </div>
      {/each}
    </div>
  </Popup>
{/if}

<style>
  .ov-suggest {
    position: relative;
    display: inline-block;
  }
  .name {
    position: absolute;
    inset: 0 calc(var(--spacing) * 6) 0 calc(var(--spacing) * 2);
    overflow: hidden;
    align-content: center;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
  .named:not(:focus) {
    color: transparent;
  }
  .named:focus + .name {
    display: none;
  }
</style>
