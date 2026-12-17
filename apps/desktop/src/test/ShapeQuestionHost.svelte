<script lang="ts">
  // The question as the window shows it.
  import { asking } from '$lib/graph/forms.svelte';
  import ShapeQuestion from '$lib/shell/ShapeQuestion.svelte';
</script>

{#if asking.now}{#key asking.now}<ShapeQuestion question={asking.now} />{/key}{/if}
