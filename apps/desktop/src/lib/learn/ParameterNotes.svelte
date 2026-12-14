<script lang="ts">
  // What an input does when it is changed. No number is recommended: which
  // one is right depends on the pictures.
  import type { ParameterNote } from '$lib/bindings/ParameterNote';

  let { note }: { note: ParameterNote } = $props();
</script>

<span class="block" data-testid="note-{note.port}">
  {note.controls}
  {#if note.more}<span class="block"><b>More:</b> {note.more}</span>{/if}
  {#if note.less}<span class="block"><b>Less:</b> {note.less}</span>{/if}
  {#if note.mind}<span class="block"><b>Mind:</b> {note.mind}</span>{/if}
</span>

<style>
  b {
    font-weight: 600;
  }
</style>
