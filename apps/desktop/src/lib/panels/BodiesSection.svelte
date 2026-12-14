<script lang="ts">
  // Edits which subgraphs a structured operation runs: the subgraph of each
  // role, optional roles added or left empty, cases added and removed. What
  // a node allows comes from the backend (`body_choices`); this component
  // knows no kind of operation. Every change is one `set_body` command, or
  // a batch that also creates the subgraph it names.
  import { Select } from '$lib/components/ui/select';
  import Plus from '@lucide/svelte/icons/plus';
  import X from '@lucide/svelte/icons/x';
  import type { BodyRole } from '$lib/bindings/BodyRole';
  import type { EditCommand } from '$lib/bindings/EditCommand';
  import type { Literal } from '$lib/bindings/Literal';
  import type { OperationBody } from '$lib/bindings/OperationBody';
  import { Button } from '$lib/components/ui/button';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { formatLiteral } from '$lib/format';
  import type { NodeView } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';
  import { initialLiteral } from '$lib/types';

  let { model, view }: { model: AppModel; view: NodeView } = $props();

  const NEW = '\u0000new';
  const choices = $derived(view.bodyChoices);
  const subgraphs = $derived(Object.keys(model.doc?.workflow.subgraphs ?? {}).sort());

  // The value of a case that is being added; nothing is stored until the
  // case is added.
  let draft = $state<{ node: string; value: Literal | null } | null>(null);
  const caseValue = $derived(
    draft !== null && draft.node === view.nodeId
      ? draft.value
      : choices?.case_type
        ? (initialLiteral(choices.case_type, model.types) ?? null)
        : null,
  );

  function roleOf(body: OperationBody): BodyRole {
    return body.case !== undefined ? { case: body.case } : body.role;
  }

  function removable(body: OperationBody): boolean {
    return body.case !== undefined || (choices?.removable ?? []).includes(body.role);
  }

  /** A subgraph identifier that is not taken, derived from the node and `what`. */
  function freshSubgraph(what: string): string {
    const part = what
      .toLowerCase()
      .replace(/[^a-z0-9_.-]+/g, '_')
      .replace(/^_+|_+$/g, '');
    const cleaned = `${view.nodeId}_${part || 'case'}`.slice(0, 100);
    const base = /^[a-z0-9]/.test(cleaned) ? cleaned : `s_${cleaned}`;
    let candidate = base;
    let n = 2;
    while (subgraphs.includes(candidate)) candidate = `${base}_${n++}`;
    return candidate;
  }

  /** Runs `subgraph` in `role`; `NEW` first creates an empty subgraph for it. */
  function setBody(role: BodyRole, subgraph: string | null, label: string) {
    const commands: EditCommand[] = [];
    let target = subgraph;
    if (subgraph === NEW) {
      target = freshSubgraph(label);
      commands.push({ op: 'set_subgraph', id: target, name: '', description: '' });
    }
    commands.push({ op: 'set_body', node: view.nodeId, role, subgraph: target });
    void model.edit(commands);
  }

  function addCase() {
    if (caseValue === null) return;
    setBody({ case: caseValue }, NEW, formatLiteral(caseValue));
    draft = null;
  }
</script>

{#if choices}
  <div class="px-3 py-1.5" data-testid="inspector-bodies">
    <div class="pb-0.5 text-[11px] font-semibold text-muted-foreground">Subgraphs</div>
    {#each view.bodies as body, index (index)}
      <div class="flex items-center gap-1.5 py-0.5" data-testid="body-{index}">
        <span class="w-20 shrink-0 truncate font-mono text-[11px]" title={body.role}>{body.role}</span>
        <Select
          class="min-w-0 flex-1 font-mono"
          aria-label="Subgraph run as {body.role}"
          data-testid="body-select-{index}"
          value={body.subgraph}
          onchange={(event) => setBody(roleOf(body), event.currentTarget.value, body.role.replace(/^case /, ''))}
        >
          {#each subgraphs as id (id)}<option value={id}>{id}</option>{/each}
          {#if !subgraphs.includes(body.subgraph)}<option value={body.subgraph}>{body.subgraph} (missing)</option>{/if}
          <option value={NEW}>New subgraph…</option>
        </Select>
        {#if removable(body)}
          <button
            class="p-0.5 text-muted-foreground hover:text-destructive"
            title={body.case !== undefined ? 'Remove this case' : `No subgraph for ${body.role}`}
            aria-label="Remove {body.role}"
            data-testid="body-remove-{index}"
            onclick={() => model.edit({ op: 'set_body', node: view.nodeId, role: roleOf(body), subgraph: null })}
          >
            <X class="size-3" />
          </button>
        {/if}
      </div>
    {/each}
    {#each choices.unused as role (role)}
      <Button
        class="mt-1 mr-1"
        variant="outline"
        size="xs"
        title="Run a new, empty subgraph as {role}"
        data-testid="body-add-{role}"
        onclick={() => setBody(role, NEW, role)}
      >
        <Plus />Add {role}
      </Button>
    {/each}
    {#if choices.case_type}
      <div class="mt-1 flex items-center gap-1.5" data-testid="case-add">
        <div class="min-w-0 flex-1">
          <ValueField
            value={caseValue}
            type={choices.case_type}
            types={model.types}
            label="Value of the new case"
            onchange={(value) => (draft = { node: view.nodeId, value })}
          />
        </div>
        <Button variant="outline" size="xs" title="Add a case with a new, empty subgraph" data-testid="case-add-button" onclick={addCase}>
          <Plus />Case
        </Button>
      </div>
    {/if}
  </div>
{/if}
