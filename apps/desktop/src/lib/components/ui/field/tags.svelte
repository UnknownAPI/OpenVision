<script lang="ts">
  // Several short values: each a tag, a new one written after them.
  import X from '@lucide/svelte/icons/x';

  let { values, onchange, label, placeholder = 'Add value', disabled = false, least = 0, testid, class: more = '' }: { values: readonly string[]; onchange: (values: string[]) => void; label: string; placeholder?: string; disabled?: boolean; /** So many have to stay. */ least?: number; testid?: string; class?: string } = $props();
  let text = $state('');
  function add(): void {
    const made = text.split(',').map((v) => v.trim()).filter((v, i, all) => v !== '' && !values.includes(v) && all.indexOf(v) === i);
    text = '';
    if (made.length > 0) onchange([...values, ...made]);
  }
  const drop = (value: string) => onchange(values.filter((v) => v !== value));
  function key(event: KeyboardEvent): void {
    if ((event.key === 'Enter' || event.key === ',') && text.trim() !== '') {
      event.preventDefault();
      add();
    } else if (event.key === 'Backspace' && text === '' && values.length > least) {
      event.preventDefault();
      drop(values.at(-1)!);
    }
  }
</script>

<div class="tags {more}" role="group" aria-label={label}>
  {#each values as value (value)}
    <span class="tag"><span class="truncate">{value}</span>{#if !disabled && values.length > least}<button type="button" aria-label="Remove {value}" onclick={() => drop(value)}><X class="size-3" /></button>{/if}</span>
  {/each}
  <input bind:value={text} {placeholder} {disabled} aria-label="{label}: new value" onkeydown={key} onblur={add} spellcheck="false" autocomplete="off" data-testid={testid} />
</div>

<style>
  .tags {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: calc(var(--spacing) * 1);
    min-height: calc(var(--spacing) * 6.5);
    padding: calc(var(--spacing) * 0.75);
    border-radius: var(--radius-md);
    background: var(--field);
  }
  .tags:focus-within {
    outline: 2px solid var(--ring);
    outline-offset: -1px;
  }
  .tag {
    display: inline-flex;
    max-width: 100%;
    align-items: center;
    gap: calc(var(--spacing) * 0.5);
    height: calc(var(--spacing) * 5);
    padding: 0 calc(var(--spacing) * 1.5);
    border-radius: calc(var(--radius-md) - 2px);
    background: var(--chosen);
  }
  .tag button {
    margin-right: calc(var(--spacing) * -0.75);
    padding: calc(var(--spacing) * 0.25);
    border-radius: 4px;
    color: var(--muted-foreground);
  }
  .tag button:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .tag button:active {
    background: var(--pressed);
  }
  input {
    flex: 1;
    min-width: 5rem;
    height: calc(var(--spacing) * 5);
    padding: 0 calc(var(--spacing) * 1.25);
    border: 0;
    background: transparent;
    outline: none !important;
  }
</style>
