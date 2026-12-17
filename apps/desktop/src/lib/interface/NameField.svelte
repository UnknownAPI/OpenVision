<script lang="ts">
  // The identifier of an input or output. Another one is taken over wherever
  // the workflow names it; a name that cannot be is said and not kept.
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, id, side, onrenamed }: { model: AppModel; id: string; side: 'input' | 'output'; onrenamed: (to: string) => void } = $props();

  async function rename(field: HTMLInputElement) {
    const to = field.value.trim().replace(/\s+/g, '_');
    if (to === id || to === '') return void (field.value = id);
    const done = await model.edit({ op: side === 'input' ? 'rename_workflow_input' : 'rename_workflow_output', id, to });
    if (done) onrenamed(to);
    else field.value = id;
  }
</script>

<label class="ov-row" title="Bindings, expressions and the nodes that run this graph follow. Tests, studies and programs that use the old name do not.">
  <span>Name</span>
  <input class="ov-field min-w-0 font-mono" value={id} spellcheck="false" aria-label="Name of {side} {id}" onchange={(event) => rename(event.currentTarget)} onkeydown={(event) => event.key === 'Enter' && event.currentTarget.blur()} data-testid="{side}-name-{id}" />
</label>
