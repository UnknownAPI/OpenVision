<script lang="ts">
  // Chooses a method and edits its settings. The methods are nodes of the
  // catalog (a target, a detector, an estimator, a validator), those of
  // extensions included, and every field comes from the node's definition:
  // no method is named here. Only settings that differ from their default
  // are kept.
  import { Select } from '$lib/components/ui/select';
  import { Button } from '$lib/components/ui/button';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Method } from '$lib/bindings/Method';
  import type { MethodChoice } from '$lib/bindings/MethodChoice';
  import type { MethodInput } from '$lib/bindings/MethodInput';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { initialLiteral, type TypeMap } from '$lib/types';

  let {
    methods,
    choice,
    types,
    onchange,
    pickFile,
    testid,
    disabled = false,
  }: {
    methods: Method[];
    choice: MethodChoice;
    types: TypeMap;
    onchange: (choice: MethodChoice) => void;
    pickFile: (suffix: string) => Promise<string | null>;
    testid: string;
    disabled?: boolean;
  } = $props();

  const method = $derived(methods.find((m) => m.node === choice.node) ?? null);

  function set(input: MethodInput, value: Literal): void {
    const inputs = { ...choice.inputs };
    if (JSON.stringify(value) === JSON.stringify(input.definition.default)) delete inputs[input.definition.id];
    else inputs[input.definition.id] = value;
    onchange({ ...choice, inputs });
  }
  function setFile(id: string, path: string | null): void {
    const files = { ...choice.files };
    if (path === null) delete files[id];
    else files[id] = path;
    onchange({ ...choice, files });
  }
  const valueOf = (i: MethodInput): Literal | null => choice.inputs[i.definition.id] ?? i.definition.default ?? initialLiteral(i.definition.type, types) ?? null;
</script>

<div class="flex flex-col gap-1.5" data-testid={testid}>
  <Select
    class="w-full"
    aria-label="Method"
    data-testid="{testid}-method"
    value={choice.node}
    {disabled}
    onchange={(e) => onchange({ node: e.currentTarget.value, inputs: {}, files: {} })}
  >
    {#if !method}<option value={choice.node}>{choice.node || 'Select a method'}</option>{/if}
    {#each methods as m (m.node)}<option value={m.node}>{m.name}</option>{/each}
  </Select>
  {#if method}
    <p class="ov-text line-clamp-2 text-muted-foreground" title={method.description}>{method.description}</p>
    {#each method.inputs as input (input.definition.id)}
      {@const d = input.definition}
      {@const changed = d.id in choice.inputs || d.id in choice.files}
      <div class="ov-row" title={d.description} data-testid="{testid}-{d.id}">
        <span class="flex min-w-0 items-center gap-1.5 self-start pt-1"><span class="truncate" class:text-foreground={changed}>{d.display_name}</span>
          {#if d.id in choice.inputs && !disabled && d.default !== null}<button type="button" class="ov-modified" aria-label="Reset {d.display_name}" title="Modified. Click to reset to the default value." onclick={() => set(input, d.default!)}></button>{/if}
        </span>
        <div class="min-w-0">
          {#if input.file}
            <div class="flex items-center gap-1">
              <Button variant="outline" size="xs" {disabled} onclick={async () => { const p = await pickFile(input.file!); if (p !== null) setFile(d.id, p); }}>Choose file…</Button>
              {#if choice.files[d.id]}
                <span class="min-w-0 truncate" title={choice.files[d.id]}>{choice.files[d.id]}</span>
                <Button variant="ghost" size="xs" {disabled} onclick={() => setFile(d.id, null)}>Clear</Button>
              {:else}<span class="text-muted-foreground">No file selected</span>{/if}
            </div>
          {:else}
            <ValueField value={valueOf(input)} type={d.type} {types} label={d.display_name} range={d.range ?? null} {disabled} onchange={(v) => set(input, v)} />
          {/if}
        </div>
      </div>
    {/each}
  {/if}
</div>
