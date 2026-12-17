<script lang="ts">
  // What an input does when it is changed. No number is recommended: which
  // one is right depends on the images.
  import type { ParameterNote } from '$lib/bindings/ParameterNote';

  /** `brief`: the description of the input says what it controls already. */
  let { note, brief = false }: { note: ParameterNote; brief?: boolean } = $props();
</script>

<div class="note" data-testid="note-{note.port}">
  {#if note.controls && !brief}<p>{note.controls}</p>{/if}
  {#if note.more || note.less || note.mind}
    <dl>
      {#if note.more}<dt>Higher</dt><dd>{note.more}</dd>{/if}
      {#if note.less}<dt>Lower</dt><dd>{note.less}</dd>{/if}
      {#if note.mind}<dt>Note</dt><dd>{note.mind}</dd>{/if}
    </dl>
  {/if}
</div>

<style>
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0.125rem 0.625rem;
    margin-top: 0.25rem;
  }
  dt {
    color: var(--muted-foreground);
    font-weight: 600;
  }
</style>
