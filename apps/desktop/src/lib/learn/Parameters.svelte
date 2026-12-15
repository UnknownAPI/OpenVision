<script lang="ts">
  // The inputs of a node as a reference: what each one is, its type, unit,
  // default and range, and what changing it does. Advanced settings stand
  // after the others, as in the properties.
  import type { InputDefinition } from '$lib/bindings/InputDefinition';
  import type { ParameterNote } from '$lib/bindings/ParameterNote';
  import { formatConstant } from '$lib/format';
  import type { TypeMap } from '$lib/types';
  import { formatType, typeHead } from '$lib/types';
  import ParameterNotes from './ParameterNotes.svelte';

  let { inputs, notes, types }: { inputs: InputDefinition[]; notes: ParameterNote[]; types: TypeMap } = $props();

  const ordered = $derived([...inputs.filter((i) => !i.advanced), ...inputs.filter((i) => i.advanced)]);
  const number = (n: number) => (Number.isInteger(n) ? String(n) : String(n));
  function range(input: InputDefinition): string {
    const r = input.range;
    if (!r || (r.min === null && r.max === null)) return '';
    if (r.min !== null && r.max !== null) return `${number(r.min)} to ${number(r.max)}`;
    return r.min !== null ? `at least ${number(r.min)}` : `at most ${number(r.max!)}`;
  }
  function options(input: InputDefinition): string {
    const type = typeof input.type === 'string' ? types.get(input.type) : undefined;
    return type?.kind === 'enum' ? type.variants.map((v) => v.display_name).join(', ') : '';
  }
</script>

<div class="params" data-testid="learn-parameters">
  {#each ordered as input, i (input.id)}
    {@const note = notes.find((n) => n.port === input.id)}
    {@const limits = range(input)}
    {@const choices = options(input)}
    {#if input.advanced && !ordered[i - 1]?.advanced}<p class="advanced">Advanced</p>{/if}
    <div class="param" data-testid="param-{input.id}">
      <div class="facts">
        <span class="font-medium text-foreground">{input.display_name}</span>
        <span>{formatType(input.type, types)}</span>
        {#if input.default !== null}<span>Default {formatConstant(input.default, input.type, types)}</span>{:else}<span>{typeHead(input.type) === 'core.optional' ? 'Optional' : 'Required'}</span>{/if}
        {#if limits}<span>{limits}</span>{/if}
        {#if input.files?.length}<span>{input.files.join(', ')} files</span>{/if}
      </div>
      <div class="about">
        <p>{input.description}</p>
        {#if choices}<p class="text-muted-foreground">Options: {choices}</p>{/if}
        {#if note}<ParameterNotes {note} brief={input.description !== ''} />{/if}
      </div>
    </div>
  {/each}
</div>

<style>
  .params {
    container-type: inline-size;
  }
  .param {
    display: grid;
    gap: 0.25rem 1rem;
    padding: 0.5rem 0;
    border-top: 1px solid var(--border);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.75rem;
    color: var(--muted-foreground);
  }
  .about > :global(* + *) {
    margin-top: 0.25rem;
  }
  .advanced {
    padding: 0.75rem 0 0.25rem;
    font-weight: 600;
  }
  @container (min-width: 560px) {
    .param {
      grid-template-columns: 11rem minmax(0, 1fr);
    }
    .facts {
      flex-direction: column;
    }
  }
</style>
