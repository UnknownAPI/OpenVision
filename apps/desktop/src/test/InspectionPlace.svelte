<script lang="ts">
  // A place an extension contributes, for the tests: it says which document it was given.
  import type { AppModel } from '$lib/state/app.svelte';
  let { model }: { model: AppModel } = $props();
</script>

<p data-testid="contributed-body">Inspections of {model.doc?.path ?? 'an unsaved workflow'}</p>
