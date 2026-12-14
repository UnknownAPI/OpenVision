<script lang="ts">
  // One property of a node, on one line: what it is called, its value, and
  // where the value comes from. What else there is to say about it (what it
  // means, its type, its range, its default) opens under its name. Everything
  // is read from the definition in the catalog.
  import Cable from '@lucide/svelte/icons/cable';
  import Equal from '@lucide/svelte/icons/equal';
  import LogIn from '@lucide/svelte/icons/log-in';
  import Minus from '@lucide/svelte/icons/minus';
  import Move from '@lucide/svelte/icons/move';
  import Pin from '@lucide/svelte/icons/pin';
  import PinOff from '@lucide/svelte/icons/pin-off';
  import SquareFunction from '@lucide/svelte/icons/square-function';
  import Unlink from '@lucide/svelte/icons/unlink';
  import Variable from '@lucide/svelte/icons/variable';
  import type { Binding } from '$lib/bindings/Binding';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { Literal } from '$lib/bindings/Literal';
  import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
  import ParameterNotes from '$lib/learn/ParameterNotes.svelte';
  import { Button } from '$lib/components/ui/button';
  import ExpressionEditor from '$lib/editors/ExpressionEditor.svelte';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { expressionFor } from '$lib/expression';
  import { formatLiteral, typeColor } from '$lib/format';
  import type { InputRow, NodeView } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';
  import { extent } from '$lib/state/trying.svelte';
  import { formatType, initialLiteral, isConcrete, isSerializable, shapeOf, typeIdText, typesEqual } from '$lib/types';
  import { carry, type At, type Place } from '$lib/graph/carry.svelte';
  import { aside } from '$lib/graph/forms.svelte';
  import { propertyPlace } from '$lib/graph/results';
  import { reads } from './files';
  import FileChoice from './FileChoice.svelte';
  import { freshInterfaceId } from './names';

  let {
    model,
    view,
    row,
    definition,
    trying,
    triable,
    pinned,
    onpin,
  }: {
    model: AppModel;
    view: NodeView;
    row: InputRow;
    definition: NodeDefinition | null;
    /** The node's values are tried; the workflow stays as it is. */
    trying: boolean;
    /** What a value does may be computed while it changes. */
    triable: boolean;
    pinned: boolean;
    onpin: () => void;
  } = $props();

  type Mode = 'default' | 'const' | 'input' | 'connection' | 'variable' | 'expression';

  /** An expression being written for a port that has none yet; nothing is stored until it is applied. */
  let seed = $state<string | null>(null);
  let said = $state(false);

  const instance = $derived(model.current?.nodes[view.nodeId] ?? null);
  const bound = $derived<Binding | undefined>(instance?.inputs?.[row.id]);
  const mode = $derived<Mode>(seed !== null ? 'expression' : row.kind === 'unbound' ? 'default' : (row.kind as Mode));
  const fallback = $derived(definition?.inputs.find((input) => input.id === row.id)?.default ?? null);
  const stored = $derived(bound && 'const' in bound ? bound.const : null);
  /** The value now: in the hand, tried, or the document's. */
  const now = $derived(model.trying.valueOf(view.nodeId, row.id, model.scope) ?? stored ?? (trying ? fallback : null));
  const editable = $derived(row.type !== null && isConcrete(row.type) && isSerializable(row.type, model.types));
  const asField = $derived(mode === 'const' || (trying && mode === 'default' && editable && now !== null));
  const wide = $derived(row.type !== null && asField && ['struct', 'list'].includes(shapeOf(row.type, model.types) ?? ''));
  const changed = $derived(fallback !== null && stored !== null && JSON.stringify(stored) !== JSON.stringify(fallback));

  const workflowInputs = $derived(Object.entries(model.current?.inputs ?? {}));
  const variables = $derived(Object.entries(model.current?.variables ?? {}));
  const fitting = $derived<InterfaceId[]>(row.type === null ? [] : workflowInputs.filter(([, input]) => input && typesEqual(input.type, row.type!)).map(([id]) => id));
  const optional = $derived(row.type !== null && shapeOf(row.type, model.types) === 'optional');

  const ICONS = { default: Minus, const: Equal, input: LogIn, connection: Cable, variable: Variable, expression: SquareFunction };
  const SOURCES = { default: 'its default', const: 'a constant', input: 'an input of the workflow', connection: 'another node', variable: 'a variable', expression: 'an expression' };
  const Source = $derived(ICONS[mode]);

  const bind = (binding: Binding | null) => void model.edit({ op: 'set_binding', node: view.nodeId, port: row.id, binding });
  const change = (value: Literal) => void model.trying.letGo(model.scope, view.nodeId, row.id, value);
  function live(value: Literal | null, by: 'hand' | 'typed') {
    if (value === null) model.trying.drop();
    else model.trying.hold(model.scope, view.nodeId, row.id, value, triable && by === 'hand' && !model.debug.active);
  }

  async function from(next: string) {
    if (!row.type) return;
    if (next === 'expression') {
      // Start from an expression that reads what the port reads now.
      seed = expressionFor(bound);
      return;
    }
    seed = null;
    if (next === 'default') bind(null);
    else if (next === 'const') {
      const value = stored ?? fallback ?? initialLiteral(row.type, model.types);
      if (value !== undefined) bind({ const: value });
    } else if (next === 'variable') {
      // The backend decides whether the variable's type fits the port.
      const first = variables[0]?.[0];
      if (first) bind({ variable: first });
    } else if (next === 'input') {
      const existing = fitting[0];
      if (existing) return bind({ input: existing });
      if (!isConcrete(row.type)) return;
      // No workflow input of this type yet: declare one, then bind to it.
      const id = freshInterfaceId(row.id, workflowInputs.map(([key]) => key));
      const declared = await model.edit({ op: 'set_workflow_input', id, input: { type: row.type, default: stored ?? fallback } });
      if (declared) bind({ input: id });
    }
  }

  /** Values of the type can be drawn over an image, or changed there by handles. */
  const creatable = $derived(typeof row.type === 'string' && model.types.get(row.type)?.creation !== undefined);
  const handled = $derived(typeof row.type === 'string' && model.types.get(row.type)?.overlay === 'editable');
  const inImage = $derived.by(() => {
    const target = model.editTarget;
    return target !== null && target.kind === 'input' && target.scope === model.scope && target.node === view.nodeId && target.port === row.id;
  });
  /** It names a file: there is a list of them, and one can be put here. */
  const names = $derived(model.filePorts.find((port) => port.port === row.id && port.definition.id === view.typeId) ?? null);
  /** What comes from elsewhere is not replaced by a file that is dropped. */
  const open = $derived(names !== null && (mode === 'const' || mode === 'default'));
  /** What can be put here: a file it reads, or what another node gave. */
  const place = $derived.by((): Place => {
    // While values are tried only a value can come; the workflow stays as it is.
    const held = (at: At): At => (trying ? { ...at, copy: true } : at);
    const value = propertyPlace(model, view.nodeId, row, async (command) => {
      if (!trying || command.op !== 'set_binding' || !command.binding || !('const' in command.binding)) return model.edit(command);
      return model.trying.letGo(model.scope, view.nodeId, row.id, command.binding.const!);
    });
    return {
      does: (item, at) => (item.kind === 'value' || item.kind === 'form' ? value.does(item, held(at)) : open && names !== null && reads(names, item) ? `${view.title} reads this file` : null),
      take: (item, at) => (item.kind === 'value' || item.kind === 'form' ? value.take(item, held(at)) : model.readFile(view.nodeId, names!, item.id)),
    };
  });
  const welcome = $derived(carry.item !== null && carry.fits(place));
  const here = $derived(welcome && carry.place === place);
  /** Asked for when a person wants to know more. */
  const note = $derived(said && view.known && view.bodies.length === 0 ? (model.bench.learn.node(view.typeId)?.parameters.find((p) => p.port === row.id) ?? null) : null);
  /** What was set aside fits here: the way without dragging. */
  const offered = $derived(aside.item && place.does(aside.item, { copy: false, x: 0.5 }));
  async function useIt() {
    const { item } = aside;
    if (item && (await place.take(item, { copy: false, x: 0.5 })) && aside.item === item) aside.item = null;
  }
  const toImage = () => (inImage ? model.editInImage(null) : model.editInImage(view.nodeId, row.id, row.type));
</script>

<div class="property" class:welcome class:here use:carry.takes={place} data-testid="inspector-input-{row.id}" data-source={mode}>
  <div class="line" class:wide>
    <button class="name" aria-expanded={said} title={row.description || 'More about this property'} onclick={() => (said = !said)} data-testid="about-{row.id}">
      <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(row.type, model.types)}"></span>
      <span class="truncate" class:text-destructive={row.hasError}>{row.name}</span>
    </button>
    {#if row.type}
      <!-- Before the value for the keyboard and for readers, after it for the eye. -->
      <label class="source" class:strong={mode !== 'const' && mode !== 'default'} title="Comes from {SOURCES[mode]}. Click to choose another source.">
        <Source class="size-3.5" />
        <select aria-label="Source of {row.name}" value={mode} onchange={(event) => from(event.currentTarget.value)}>
          <option value="default">{fallback === null && !optional ? 'Unbound' : 'Default'}</option>
          {#if editable || mode === 'const'}<option value="const">Constant</option>{/if}
          <option value="input">Workflow input</option>
          {#if variables.length > 0 || mode === 'variable'}<option value="variable">Variable</option>{/if}
          <option value="expression">Expression</option>
          {#if mode === 'connection'}<option value="connection">Connection</option>{/if}
        </select>
      </label>
      {#if changed}
        <button class="changed" aria-label="Back to the default" title="Set to {formatLiteral(stored)}. The default is {formatLiteral(fallback)}: click to go back to it." onclick={() => bind(null)} data-testid="reset-{row.id}"></button>
      {/if}
      <div class="value">
        {#if offered}
          <Button class="mb-1 max-w-full" size="xs" title={offered} onclick={useIt} data-testid="use-aside-{row.id}"><span class="truncate">Use {aside.item?.name}</span></Button>
        {/if}
        {#if asField}
          <div class="flex items-center"><div class="min-w-0 flex-1">
          <ValueField value={now} range={row.range} type={row.type} types={model.types} label={row.name} onchange={change} onlive={live} />
          </div>{#if names}<FileChoice {model} node={view.nodeId} {names} label={row.name} />{/if}</div>
          {#if trying && typeof now === 'number'}
            {@const [least, most] = extent(stored ?? fallback, row.range)}
            <input
              type="range"
              class="mt-1 w-full accent-primary"
              min={least}
              max={most}
              step={typeIdText(row.type) === 'core.int' ? 1 : (most - least) / 200}
              value={now}
              aria-label="Try {row.name}"
              data-testid="try-{row.id}"
              oninput={(event) => model.trying.set(row.id, event.currentTarget.valueAsNumber)}
            />
          {/if}
          {#if handled}
            <Button class="mt-1" variant={inImage ? 'secondary' : 'outline'} size="xs" aria-pressed={inImage} data-testid="edit-in-image-{row.id}" title="Drag its handles in the image viewer" onclick={toImage}>
              <Move />{inImage ? 'Editing in image' : 'Edit in image'}
            </Button>
          {/if}
        {:else if mode === 'input'}
          <select class="ov-select w-full font-mono" aria-label="Workflow input for {row.name}" value={row.detail} onchange={(event) => bind({ input: event.currentTarget.value })}>
            {#each fitting as id (id)}<option value={id}>{id}</option>{/each}
            {#if !fitting.includes(row.detail)}<option value={row.detail}>{row.detail} (incompatible)</option>{/if}
          </select>
        {:else if mode === 'variable'}
          <select class="ov-select w-full" aria-label="Variable for {row.name}" value={row.variable} onchange={(event) => bind({ variable: event.currentTarget.value })}>
            {#each variables as [id, variable] (id)}
              {#if variable}<option value={id}>{variable.name || id} · {formatType(variable.type, model.types)}</option>{/if}
            {/each}
            {#if row.variable !== null && !variables.some(([id]) => id === row.variable)}<option value={row.variable}>{row.variable} (not declared)</option>{/if}
          </select>
        {:else if mode === 'connection'}
          <div class="flex h-6 items-center gap-1">
            <button class="truncate rounded-md px-1 font-mono text-xs text-primary hover:bg-accent" title="Show {row.detail}" onclick={() => model.focusNode(row.detail.slice(0, row.detail.lastIndexOf('.')))}>{row.detail}</button>
            <button class="quiet ml-auto" title="Disconnect" aria-label="Disconnect {row.name}" onclick={() => model.edit({ op: 'disconnect', node: view.nodeId, port: row.id })}><Unlink class="size-3" /></button>
          </div>
        {:else if mode === 'expression'}
          <span class="block truncate leading-6 text-muted-foreground" title="Computed from variables, inputs and outputs of nodes">computed</span>
        {:else if row.kind === 'default'}
          <button class="block w-full truncate rounded-md px-1.5 text-left font-mono text-xs leading-6 text-muted-foreground italic hover:bg-accent" disabled={!editable} title={editable ? 'The default. Click to set another value.' : 'The default'} onclick={() => from('const')} data-testid="default-{row.id}">{row.detail}</button>
        {:else}
          <div class="flex items-center"><span class="min-w-0 flex-1 truncate leading-6 text-destructive" title="Required: connect it, or choose another source">required</span>{#if names}<FileChoice {model} node={view.nodeId} {names} label={row.name} />{/if}</div>
        {/if}
        {#if mode !== 'const' && mode !== 'expression' && creatable}
          <Button class="mb-1" variant={inImage ? 'secondary' : 'outline'} size="xs" aria-pressed={inImage} data-testid="draw-in-image-{row.id}" title="Draw a value in the image viewer; it replaces the binding as a constant" onclick={toImage}>
            <Move />{inImage ? 'Drawing in image' : 'Draw in image'}
          </Button>
        {/if}
      </div>
    {:else}
      <div class="value flex items-center gap-1.5 font-mono text-xs text-muted-foreground">
        <span class="truncate">{row.kind}: {row.detail}</span>
        <Button class="ml-auto" variant="outline" size="xs" onclick={() => bind(null)}>Clear</Button>
      </div>
    {/if}
  </div>
  {#if row.type && mode === 'expression'}
    <div class="pt-1">
      <ExpressionEditor
        {model}
        target={{ kind: 'input', node: view.nodeId, port: row.id }}
        text={bound && 'expression' in bound ? bound.expression : ''}
        seed={seed ?? ''}
        label="Expression for {row.name}"
        onapply={(text) => {
          seed = null;
          bind({ expression: text });
        }}
        oncancel={() => (seed = null)}
      />
    </div>
  {/if}
  <div class="about" hidden={!said}>
    {#if row.description}<p>{row.description}</p>{/if}
    {#if note}<div class="pt-1"><ParameterNotes {note} /></div>{/if}
    <p class="flex flex-wrap items-center gap-x-3">
      <span class:italic={!row.resolved} data-testid="port-type" title={typeIdText(row.type)}>{row.typeText}</span>
      {#if row.range}<span>{row.range.min ?? '−∞'} to {row.range.max ?? '∞'}</span>{/if}
      {#if fallback !== null}<span>default {formatLiteral(fallback)}</span>{/if}
      <button class="quiet ml-auto" onclick={onpin} data-testid="pin-{row.id}" title={pinned ? 'Among the others again' : 'Keep it at the top, for every node of this kind in the workflow'}>
        {#if pinned}<PinOff class="size-3" />Unpin{:else}<Pin class="size-3" />Pin{/if}
      </button>
    </p>
  </div>
</div>

<style>
  .property {
    position: relative;
    padding: 0.125rem 0.75rem;
  }
  /* What is in the hand can be put here. */
  .welcome::before {
    content: '';
    position: absolute;
    inset: 0 0.375rem;
    border-radius: var(--radius-md);
    box-shadow: inset 0 0 0 1.5px color-mix(in oklab, var(--primary) 45%, transparent);
    pointer-events: none;
  }
  .here::before {
    background: color-mix(in oklab, var(--primary) 12%, transparent);
    box-shadow: inset 0 0 0 2px var(--primary);
  }
  .line {
    display: grid;
    grid-template-columns: minmax(4.5rem, 36%) 0.5rem minmax(0, 1fr) 1.5rem;
    grid-template-areas: 'name changed value source';
    align-items: start;
    column-gap: 0.25rem;
  }
  /* A value of several fields takes the whole width, under its name. */
  .line.wide {
    grid-template-columns: minmax(0, auto) 0.5rem minmax(0, 1fr) 1.5rem;
    grid-template-areas: 'name changed . source' 'value value value value';
  }
  .name {
    grid-area: name;
    display: flex;
    align-items: center;
    gap: 0.375rem;
    min-width: 0;
    height: 1.5rem;
    margin-left: -0.25rem;
    padding: 0 0.25rem;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .name:hover,
  .name[aria-expanded='true'] {
    background: var(--accent);
  }
  .value {
    grid-area: value;
    min-width: 0;
  }
  .changed {
    grid-area: changed;
    position: relative;
    width: 0.5rem;
    height: 1.5rem;
  }
  .changed::before {
    content: '';
    position: absolute;
    inset: 0.5625rem 0.0625rem;
    border-radius: 999px;
    background: var(--primary);
  }
  .changed:hover::before {
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--primary) 30%, transparent);
  }
  .source {
    grid-area: source;
    position: relative;
    display: grid;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .source.strong {
    color: var(--primary);
  }
  .source:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .source:focus-within {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .source select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
    cursor: pointer;
  }
  .source option {
    background: var(--popover);
    color: var(--foreground);
  }
  .about {
    padding: 0.125rem 0 0.375rem 0.875rem;
    font-size: 11px;
    color: var(--muted-foreground);
  }
  .about[hidden] {
    display: none;
  }
  .quiet {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.125rem 0.25rem;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .quiet:hover {
    background: var(--accent);
    color: var(--foreground);
  }
</style>
