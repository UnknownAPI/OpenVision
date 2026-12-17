<script lang="ts">
  // The views of the panel that describe the workflow, all at once, for tests
  // that follow a declaration from one to the other.
  import InputsView from '$lib/panels/InputsView.svelte';
  import OutputsView from '$lib/panels/OutputsView.svelte';
  import VariablesView from '$lib/panels/VariablesView.svelte';
  import WorkflowPanel from '$lib/panels/WorkflowPanel.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
</script>

<WorkflowPanel {model} />
<InputsView {model} />
<VariablesView {model} />
<OutputsView {model} />
