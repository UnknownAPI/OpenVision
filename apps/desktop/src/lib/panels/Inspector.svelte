<script lang="ts">
  // Inspector for the selected node. Every field is derived from the node's
  // definition in the backend catalog: there is no per-node-type code.
  import Eye from '@lucide/svelte/icons/eye';
  import File from '@lucide/svelte/icons/file';
  import FileDown from '@lucide/svelte/icons/file-down';
  import Move from '@lucide/svelte/icons/move';
  import ChartLine from '@lucide/svelte/icons/chart-line';
  import Shapes from '@lucide/svelte/icons/shapes';
  import Unlink from '@lucide/svelte/icons/unlink';
  import Grid3x3 from '@lucide/svelte/icons/grid-3x3';
  import type { TensorSummary } from '$lib/bindings/TensorSummary';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import TensorWindowView from '$lib/inspectors/TensorWindowView.svelte';
  import type { Binding } from '$lib/bindings/Binding';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Plot } from '$lib/bindings/Plot';
  import type { PortId } from '$lib/bindings/PortId';
  import type { Type } from '$lib/bindings/Type';
  import { Button } from '$lib/components/ui/button';
  import ExpressionEditor from '$lib/editors/ExpressionEditor.svelte';
  import TypePicker from '$lib/editors/TypePicker.svelte';
  import { extent } from '$lib/state/trying.svelte';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { expressionFor } from '$lib/expression';
  import { fileName, formatDuration, typeColor } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import { formatType, initialLiteral, isConcrete, isSerializable, shapeOf, typeIdText, typesEqual } from '$lib/types';
  import type { InputRow, OutputRow } from '$lib/graph/projection';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import { focusOverlay } from '$lib/viewer/plot';
  import BodiesSection from './BodiesSection.svelte';
  import PlotView from './PlotView.svelte';
  import OrderSection from './OrderSection.svelte';

  let { model }: { model: AppModel } = $props();

  const view = $derived(model.graph.nodes.find((node) => node.id === model.selectedNode)?.data ?? null);
  // A registered node is described by the catalog, a structured operation
  // by the definition the backend derived for it.
  const definition = $derived(
    view
      ? (model.definitions.get(view.typeId)?.definition ?? model.current?.definitions[view.nodeId] ?? null)
      : null,
  );
  const instance = $derived(view ? (model.current?.nodes[view.nodeId] ?? null) : null);
  const workflowInputs = $derived(Object.entries(model.current?.inputs ?? {}));
  const workflowOutputs = $derived(Object.entries(model.current?.outputs ?? {}));
  const variables = $derived(Object.entries(model.current?.variables ?? {}));
  // At the top level and inside the subgraph run the canvas shows.
  const results = $derived(view ? model.outputsOf(view.nodeId) : []);
  const files = $derived(view ? model.bench.project.filesOf(model.doc?.path ?? null, model.scope, view.nodeId) : []);
  const resultsPath = $derived(view ? model.pathOf(view.nodeId) : null);

  type Mode = 'default' | 'const' | 'input' | 'connection' | 'variable' | 'expression';

  // An expression that is being written for a port that has none yet. It
  // becomes a binding when it is applied; until then nothing is stored.
  // The diagnostic plot shown under an output (ADR 0043): which one, and
  // what the backend computed for it from the last run.
  let plotOpen = $state<{ node: string; port: PortId } | null>(null);
  let plotIndex = $state(0);
  /** The tensor output whose window is shown (ADR 0056). */
  let tensorOpen = $state<{ node: string; port: PortId } | null>(null);

  function tensorOf(value: ValueSummary | null): TensorSummary | null {
    return value !== null && typeof value === 'object' && 'element' in value && 'shape' in value ? (value as TensorSummary) : null;
  }
  let plotData = $state.raw<Plot | null>(null);
  let plotError = $state<string | null>(null);

  function plotsOf(port: PortId) {
    return results.find((result) => result.port === port)?.plots ?? [];
  }

  /**
   * Plots, tensors and saving reach the last finished run's values by the
   * node's path: its id, or inside subgraph runs `call/0/node` (D2).
   */
  const plottable = $derived(view !== null && resultsPath !== null && !view.stale && !model.debug.paused);

  function togglePlot(port: PortId) {
    if (!view) return;
    const open = plotOpen?.node === view.nodeId && plotOpen.port === port;
    plotOpen = open ? null : { node: view.nodeId, port };
    plotIndex = 0;
    if (open) model.plotFocus = null;
  }

  // Fetches the open plot again whenever it, its index or the run changes.
  $effect(() => {
    const open = plotOpen;
    const index = plotIndex;
    void model.run;
    plotData = null;
    plotError = null;
    const path = resultsPath;
    if (!open || !plottable || path === null || view?.nodeId !== open.node) {
      model.plotFocus = null;
      return;
    }
    let current = true;
    model.backend.outputPlot(path, open.port, index).then(
      (plot) => {
        if (current) plotData = plot;
      },
      (error: unknown) => {
        if (current) plotError = error instanceof Error ? error.message : String(error);
      },
    );
    return () => {
      current = false;
    };
  });

  let drafting = $state<{ node: string; port: PortId; seed: string } | null>(null);

  function draftFor(row: InputRow): string | null {
    return drafting !== null && view !== null && drafting.node === view.nodeId && drafting.port === row.id
      ? drafting.seed
      : null;
  }

  function modeOf(row: InputRow): Mode {
    if (draftFor(row) !== null) return 'expression';
    return row.kind === 'unbound' ? 'default' : row.kind;
  }

  function expressionOf(row: InputRow): string {
    const current = binding(row.id);
    return current && 'expression' in current ? current.expression : '';
  }

  function binding(port: PortId): Binding | undefined {
    return instance?.inputs?.[port];
  }

  function constValue(port: PortId): Literal | null {
    const current = binding(port);
    return current && 'const' in current ? current.const : null;
  }

  function defaultOf(port: PortId): Literal | null {
    return definition?.inputs.find((input) => input.id === port)?.default ?? null;
  }

  /** Workflow inputs declared with exactly the port's type. */
  function compatibleInputs(type: Type | null): InterfaceId[] {
    if (type === null) return [];
    return workflowInputs.filter(([, input]) => input && typesEqual(input.type, type)).map(([id]) => id);
  }

  /** A constant can be written when the port's type is known and has a literal form. */
  function editable(row: InputRow): boolean {
    return row.type !== null && isConcrete(row.type) && isSerializable(row.type, model.types);
  }

  /** The node's values are tried; nothing of the workflow changes meanwhile. */
  const trying = $derived(view !== null && model.scope === null && model.trying.node === view.nodeId);
  /** Only a node that can simply be computed again is tried. */
  const triable = $derived(view !== null && model.scope === null && view.known && definition !== null && !definition.capabilities.side_effects && !definition.capabilities.stateful && view.bodies.length === 0);

  function changeConst(port: PortId, value: Literal) {
    if (trying) model.trying.set(port, value);
    else setBinding(port, { const: value });
  }
  /** What the row's value is now: the one tried, or the document's. */
  function shownConst(port: PortId): Literal | null {
    return (view ? model.trying.valueOf(view.nodeId, port) : undefined) ?? constValue(port) ?? (trying ? defaultOf(port) : null);
  }

  function setBinding(port: PortId, next: Binding | null) {
    if (!view) return;
    void model.edit({ op: 'set_binding', node: view.nodeId, port, binding: next });
  }

  function freshInterfaceId(base: string, taken: string[]): string {
    if (!taken.includes(base)) return base;
    let n = 2;
    while (taken.includes(`${base}_${n}`)) n += 1;
    return `${base}_${n}`;
  }

  async function setMode(row: InputRow, mode: string) {
    if (!view || !row.type) return;
    if (mode === 'expression') {
      // Start from an expression that reads what the port reads now.
      drafting = { node: view.nodeId, port: row.id, seed: expressionFor(binding(row.id)) };
      return;
    }
    drafting = null;
    if (mode === 'default') {
      setBinding(row.id, null);
    } else if (mode === 'const') {
      const value = constValue(row.id) ?? defaultOf(row.id) ?? initialLiteral(row.type, model.types);
      if (value !== undefined) setBinding(row.id, { const: value });
    } else if (mode === 'variable') {
      // The backend decides whether the variable's type fits the port.
      const first = variables[0]?.[0];
      if (first) setBinding(row.id, { variable: first });
    } else if (mode === 'input') {
      const existing = compatibleInputs(row.type)[0];
      if (existing) {
        setBinding(row.id, { input: existing });
        return;
      }
      if (!isConcrete(row.type)) return;
      // No workflow input of this type yet: declare one, then bind to it.
      const id = freshInterfaceId(
        row.id,
        workflowInputs.map(([key]) => key),
      );
      const declared = await model.edit({
        op: 'set_workflow_input',
        id,
        input: { type: row.type, default: constValue(row.id) ?? defaultOf(row.id) },
      });
      if (declared) setBinding(row.id, { input: id });
    }
  }

  function publishedAs(port: PortId): InterfaceId | null {
    if (!view) return null;
    const found = workflowOutputs.find(
      ([, output]) => output?.source.node === view.nodeId && output.source.port === port,
    );
    return found ? found[0] : null;
  }

  function togglePublish(row: OutputRow) {
    if (!view || !row.type) return;
    const current = publishedAs(row.id);
    if (current) {
      void model.edit({ op: 'remove_workflow_output', id: current });
      return;
    }
    if (!isConcrete(row.type)) return;
    const id = freshInterfaceId(
      `${view.nodeId}_${row.id}`,
      workflowOutputs.map(([key]) => key),
    );
    void model.edit({
      op: 'set_workflow_output',
      id,
      output: { type: row.type, source: { node: view.nodeId, port: row.id } },
    });
  }

  function imageOf(port: PortId) {
    return results.find((result) => result.port === port)?.image ?? null;
  }

  /** The file suffix of the resource format of an output's value, if it can be saved (ADR 0042). */
  function resourceSuffix(port: PortId): string | null {
    const format = results.find((result) => result.port === port)?.resource;
    if (!format) return null;
    for (const type of model.types.values()) if (type.resource?.format === format) return type.resource.suffix;
    return null;
  }

  function overlaysOf(port: PortId) {
    return results.find((result) => result.port === port)?.overlays ?? [];
  }

  /** Whether constants of the port's type are edited by dragging handles over an image. */
  function handlesFor(type: Type | null): boolean {
    return typeof type === 'string' && model.types.get(type)?.overlay === 'editable';
  }

  /** Values of the type can be drawn over an image (a creation gesture). */
  function creatable(type: Type | null): boolean {
    return typeof type === 'string' && model.types.get(type)?.creation !== undefined;
  }

  function editingInImage(port: PortId): boolean {
    const target = model.editTarget;
    return (
      target !== null &&
      target.kind === 'input' &&
      view !== null &&
      target.scope === model.scope &&
      target.node === view.nodeId &&
      target.port === port
    );
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="inspector">
  <div class="ov-text min-h-0 flex-1 overflow-y-auto" use:scrolled={[model.memory, 'inspector']}>
    {#if view}
      <div class="px-3 py-2">
        <div class="text-sm font-semibold">{view.title}</div>
        <div class="font-mono text-[11px] text-muted-foreground">
          {view.nodeId} · {view.typeId}{definition ? ` v${definition.version}` : ''}
        </div>
        {#each view.bodies as body, index (index)}
          <button
            class="mt-1 mr-1 border px-1.5 py-0.5 font-mono text-[11px] hover:bg-accent rounded-md"
            title="Show the graph of this subgraph"
            data-testid="open-subgraph-{body.subgraph}"
            onclick={() => model.enterSubgraph(body.subgraph, view.nodeId)}
          >
            {view.bodies.length > 1 ? `${body.role}: ` : 'open '}{body.subgraph}
          </button>
        {/each}
        {#if !view.known && view.bodies.length > 0}
          <div class="mt-1 text-xs text-destructive">
            A subgraph this node runs does not exist. Create it, or remove the node.
          </div>
        {:else if !view.known}
          <div class="mt-1 text-xs text-destructive" data-testid="unavailable-reason">
            {#if view.missing?.capability}
              Needs {view.missing.capability} from extension {view.missing.extension}, which is
              unavailable here: {view.missing.reason}.
            {:else if view.missing?.extension && view.errors.some((d) => d.code === 'extension-missing')}
              Needs extension {view.missing.extension}{view.missing.recorded_version
                ? ` (version ${view.missing.recorded_version} when saved)`
                : ''}, which is not installed.
            {:else}
              This node type is not registered.
            {/if}
            Everything the workflow says about the node is kept and saved as it is.
          </div>
        {:else}
          <div class="mt-1 text-xs text-muted-foreground">{view.description}</div>
          <div class="mt-1 flex flex-wrap gap-1 text-[11px] text-muted-foreground">
            <span class="border px-1 rounded-md">{view.category}</span>
            {#if view.extension}<span class="border px-1 rounded-md" title="Extension that registered this node">{view.extension}</span>{/if}
            {#if definition?.capabilities.stateful}<span class="border px-1 rounded-md">stateful</span>{/if}
            {#if definition && !definition.capabilities.deterministic}<span class="border px-1 rounded-md">non-deterministic</span>{/if}
            {#if definition?.capabilities.side_effects}<span class="border border-warning px-1 text-warning rounded-md">side effects</span>{/if}
          </div>
        {/if}
        {#each files as file (file.path)}
          <button
            class="mt-1 flex max-w-full items-center gap-1.5 rounded-md px-1 py-0.5 text-[11px] {file.missing ? 'text-destructive' : 'text-muted-foreground'} hover:bg-accent hover:text-foreground"
            title={file.missing ? `${file.path} is not there` : `Show ${file.path} in the project`}
            disabled={file.missing || !model.bench.project.all.some((entry) => entry.path === file.path)}
            data-testid="node-file"
            onclick={() => model.bench.project.reveal(file.path)}
          >
            <File class="size-3 shrink-0" /><span class="truncate">{file.path}</span>
          </button>
        {/each}
        <label class="mt-2 flex items-center gap-2 text-[11px] text-muted-foreground">
          <input
            type="checkbox"
            class="size-3.5 accent-primary"
            checked={view.collapsed}
            onchange={(event) =>
              model.updateLayout({ op: 'set_collapsed', node: view.nodeId, collapsed: event.currentTarget.checked })}
          />
          Collapsed on canvas
        </label>
        <div class="mt-1 flex items-center gap-3 text-[11px] text-muted-foreground" title="Pause a debug run (Ctrl+F5) at this node">
          Break
          {#each ['before', 'after'] as const as when (when)}
            <label class="flex items-center gap-1">
              <input
                type="checkbox"
                class="size-3.5 accent-destructive"
                checked={view.breakpoints?.includes(when) ?? false}
                onchange={() => model.debug.toggle(view.nodeId, when)}
                data-testid="breakpoint-{when}"
              />
              {when}
            </label>
          {/each}
          <button
            class="ml-auto underline hover:text-foreground disabled:no-underline disabled:opacity-50"
            title="Debug: go on to this node and pause before it, once (starts a debug run if none is in progress)"
            disabled={model.debug.active && !model.debug.paused}
            onclick={() => model.debug.runTo(view.nodeId)}
            data-testid="run-to-node">run to here</button
          >
          {#if triable && !trying}
            <button
              class="underline hover:text-foreground"
              title="Change values and see what they do before they become part of the workflow"
              disabled={model.debug.active}
              onclick={() => model.trying.begin(view.nodeId)}
              data-testid="try-values">try values</button
            >
          {/if}
        </div>
      </div>

      {#if trying}
        <div class="sticky top-0 z-10 flex flex-wrap items-center gap-2 bg-muted px-2 py-1 text-[11px]" data-testid="trying">
          <span class="min-w-0 flex-1">Trying values: the workflow stays as it is.{model.trying.pending ? ' …' : ''}</span>
          <Button size="xs" disabled={!model.trying.changed} onclick={() => model.trying.keep()} data-testid="try-keep">Keep</Button>
          <Button size="xs" variant="outline" onclick={() => model.trying.discard()} data-testid="try-discard">Discard</Button>
          <label class="flex w-full items-center gap-1 text-[11px] text-muted-foreground"><input type="checkbox" class="size-3.5 accent-primary" bind:checked={model.trying.further} onchange={() => model.trying.look()} data-testid="try-further" />also what comes after it</label>
          {#if model.trying.problem}<span class="w-full text-destructive" data-testid="try-problem">{model.trying.problem}</span>{/if}
        </div>
      {/if}
      <BodiesSection {model} {view} />
      <OrderSection {model} node={view.nodeId} />

      {#if view.errors.length + view.warnings.length > 0}
        <div class="px-3 py-2" data-testid="inspector-diagnostics">
          {#each [...view.errors, ...view.warnings] as diagnostic, index (index)}
            <div class="text-xs" class:text-destructive={diagnostic.severity === 'error'} class:text-warning={diagnostic.severity === 'warning'}>
              {diagnostic.message} <span class="font-mono text-[11px] opacity-70">[{diagnostic.code}]</span>
            </div>
          {/each}
        </div>
      {/if}

      {#if view.typeParams.length > 0}
        <div class="px-3 pt-3 pb-1 text-xs font-semibold">Type parameters</div>
        {#each view.typeParams as param (param.id)}
          <div class="px-3 py-1.5" data-testid="inspector-type-param-{param.id}">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-xs font-medium">{param.name}</span>
              {#if param.constraints.length > 0}
                <span class="text-[11px] text-muted-foreground" title="The type must have these capabilities">{param.constraints.join(', ')}</span>
              {/if}
              <span class="ml-auto font-mono text-[11px]" class:text-destructive={param.resolved === null} data-testid="type-param-resolved">
                {param.resolvedText}
              </span>
            </div>
            {#if param.description}<div class="text-[11px] text-muted-foreground">{param.description}</div>{/if}
            <div class="mt-1">
              <TypePicker
                value={param.explicit}
                types={model.types}
                allowNone="inferred"
                label="Type for {param.name}"
                onchange={(type) => model.edit({ op: 'set_type_argument', node: view.nodeId, param: param.id, type })}
              />
            </div>
          </div>
        {/each}
      {/if}

      {#if view.inputs.length > 0}
        <div class="px-3 pt-3 pb-1 text-xs font-semibold">Inputs</div>
      {/if}
      {#snippet inputRow(row: InputRow)}
        {@const mode = modeOf(row)}
        {@const canEdit = editable(row)}
        <div class="px-3 py-1.5" data-testid="inspector-input-{row.id}">
          <div class="flex items-center gap-1.5">
            <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(row.type, model.types)}"></span>
            <span class="truncate text-xs font-medium" class:text-destructive={row.hasError}>{row.name}</span>
            <span class="ml-auto font-mono text-[11px] text-muted-foreground" class:italic={!row.resolved} data-testid="port-type" title={typeIdText(row.type)}>{row.typeText}</span>
          </div>
          {#if row.description}<div class="text-[11px] text-muted-foreground">{row.description}</div>{/if}
          {#if row.type}
            <div class="mt-1 flex items-center gap-1.5">
              <select
                class="ov-select w-28 shrink-0"
                aria-label="Source of {row.name}"
                value={mode}
                onchange={(event) => setMode(row, event.currentTarget.value)}
              >
                <option value="default">{defaultOf(row.id) === null && shapeOf(row.type, model.types) !== 'optional' ? 'Unbound' : 'Default'}</option>
                {#if canEdit || mode === 'const'}<option value="const">Constant</option>{/if}
                <option value="input">Workflow input</option>
                {#if variables.length > 0 || mode === 'variable'}<option value="variable">Variable</option>{/if}
                <option value="expression">Expression</option>
                {#if mode === 'connection'}<option value="connection">Connection</option>{/if}
              </select>
              <div class="min-w-0 flex-1">
                {#if mode !== 'const' && mode !== 'expression' && creatable(row.type)}
                  {@const active = editingInImage(row.id)}
                  <Button
                    class="mb-1"
                    variant={active ? 'secondary' : 'outline'}
                    size="xs"
                    aria-pressed={active}
                    data-testid="draw-in-image-{row.id}"
                    title="Draw a value in the image viewer; it replaces the binding as a constant"
                    onclick={() => (active ? model.editInImage(null) : model.editInImage(view.nodeId, row.id, row.type))}
                  >
                    <Move />{active ? 'Drawing in image' : 'Draw in image'}
                  </Button>
                {/if}
                {#if mode === 'const' || (trying && mode === 'default' && canEdit && shownConst(row.id) !== null)}
                  {@const now = shownConst(row.id)}
                  <ValueField
                    value={now}
                    range={row.range}
                    type={row.type}
                    types={model.types}
                    label={row.name}
                    onchange={(value) => changeConst(row.id, value)}
                  />
                  {#if trying && typeof now === 'number'}
                    {@const whole = typeIdText(row.type) === 'core.int'}
                    {@const [least, most] = extent(constValue(row.id) ?? defaultOf(row.id), row.range)}
                    <input
                      type="range"
                      class="mt-1 w-full accent-primary"
                      min={least}
                      max={most}
                      step={whole ? 1 : (most - least) / 200}
                      value={now}
                      aria-label="Try {row.name}"
                      data-testid="try-{row.id}"
                      oninput={(event) => model.trying.set(row.id, event.currentTarget.valueAsNumber)}
                    />
                  {/if}
                  {#if handlesFor(row.type)}
                    {@const active = editingInImage(row.id)}
                    <Button
                      class="mt-1"
                      variant={active ? 'secondary' : 'outline'}
                      size="xs"
                      aria-pressed={active}
                      data-testid="edit-in-image-{row.id}"
                      title="Drag its handles in the image viewer"
                      onclick={() => (active ? model.editInImage(null) : model.editInImage(view.nodeId, row.id, row.type))}
                    >
                      <Move />{active ? 'Editing in image' : 'Edit in image'}
                    </Button>
                  {/if}
                {:else if mode === 'input'}
                  <select
                    class="ov-select w-full font-mono"
                    aria-label="Workflow input for {row.name}"
                    value={row.detail}
                    onchange={(event) => setBinding(row.id, { input: event.currentTarget.value })}
                  >
                    {#each compatibleInputs(row.type) as id (id)}
                      <option value={id}>{id}</option>
                    {/each}
                    {#if !compatibleInputs(row.type).includes(row.detail)}
                      <option value={row.detail}>{row.detail} (incompatible)</option>
                    {/if}
                  </select>
                {:else if mode === 'variable'}
                  <select
                    class="ov-select w-full"
                    aria-label="Variable for {row.name}"
                    value={row.variable}
                    onchange={(event) => setBinding(row.id, { variable: event.currentTarget.value })}
                  >
                    {#each variables as [id, variable] (id)}
                      {#if variable}
                        <option value={id}>{variable.name || id} · {formatType(variable.type, model.types)}</option>
                      {/if}
                    {/each}
                    {#if row.variable !== null && !variables.some(([id]) => id === row.variable)}
                      <option value={row.variable}>{row.variable} (not declared)</option>
                    {/if}
                  </select>
                {:else if mode === 'connection'}
                  <div class="flex items-center gap-1">
                    <button
                      class="truncate font-mono text-xs text-primary hover:underline"
                      title="Select the source node"
                      onclick={() => model.focusNode(row.detail.slice(0, row.detail.lastIndexOf('.')))}
                    >
                      {row.detail}
                    </button>
                    <button
                      class="ml-auto p-0.5 text-muted-foreground hover:text-destructive"
                      title="Disconnect"
                      aria-label="Disconnect {row.name}"
                      onclick={() => model.edit({ op: 'disconnect', node: view.nodeId, port: row.id })}
                    >
                      <Unlink class="size-3" />
                    </button>
                  </div>
                {:else if mode === 'expression'}
                  <span class="text-[11px] text-muted-foreground">computed from variables, inputs and node outputs</span>
                {:else if row.kind === 'default'}
                  <span class="font-mono text-xs text-muted-foreground italic">{row.detail}</span>
                {:else}
                  <span class="text-xs text-destructive">required — connect it or choose a source</span>
                {/if}
              </div>
            </div>
            {#if mode === 'expression'}
              {@const seed = draftFor(row)}
              <div class="mt-1">
                <ExpressionEditor
                  {model}
                  target={{ kind: 'input', node: view.nodeId, port: row.id }}
                  text={expressionOf(row)}
                  seed={seed ?? ''}
                  label="Expression for {row.name}"
                  onapply={(text) => {
                    drafting = null;
                    setBinding(row.id, { expression: text });
                  }}
                  oncancel={() => (drafting = null)}
                />
              </div>
            {/if}
          {:else}
            <div class="mt-1 flex items-center gap-1.5 font-mono text-xs text-muted-foreground">
              {row.kind}: {row.detail}
              <Button class="ml-auto" variant="outline" size="xs" onclick={() => setBinding(row.id, null)}>Clear</Button>
            </div>
          {/if}
        </div>
      {/snippet}
      {#each view.inputs.filter((r) => !r.advanced) as row (row.id)}
        {@render inputRow(row)}
      {/each}
      {#if view.inputs.some((r) => r.advanced)}
        {@const advanced = view.inputs.filter((r) => r.advanced)}
        <details
          class=""
          data-testid="advanced-inputs"
          open={model.memory.get('advanced', false) || advanced.some((r) => r.hasError || (r.kind !== 'default' && r.kind !== 'unbound'))}
        >
          <!-- What a person opens or closes holds for the next node as well. -->
          <summary
            class="cursor-pointer px-2 py-1 text-[11px] font-semibold text-muted-foreground"
            onclick={(event) => model.memory.set('advanced', !(event.currentTarget.parentElement as HTMLDetailsElement).open)}
          >
            Advanced ({advanced.length})
          </summary>
          {#each advanced as row (row.id)}
            {@render inputRow(row)}
          {/each}
        </details>
      {/if}

      {#if view.outputs.length > 0}
        <div class="px-3 pt-3 pb-1 text-xs font-semibold">Outputs</div>
      {/if}
      {#each view.outputs as row (row.id)}
        {@const image = imageOf(row.id)}
        {@const published = publishedAs(row.id)}
        <div class="px-3 py-1.5" data-testid="inspector-output-{row.id}">
          <div class="flex items-center gap-1.5">
            <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(row.type, model.types)}"></span>
            <span class="truncate text-xs font-medium">{row.name}</span>
            {#if row.diagnostic}
              <span class="rounded border px-1 text-[9px] text-muted-foreground" data-testid="diagnostic-tag" title="A diagnostic output: filled only when a run asks for {row.diagnostic} diagnostics; results do not depend on it.">diagnostic</span>
            {/if}
            {#if row.omitted}
              <span class="rounded border border-dashed px-1 text-[9px] text-muted-foreground" data-testid="omitted-tag" title="The last run asked for fewer diagnostics: this output was not computed.">not computed</span>
            {/if}
            <span class="ml-auto font-mono text-[11px] text-muted-foreground" class:italic={!row.resolved} data-testid="port-type" title={typeIdText(row.type)}>{row.typeText}</span>
          </div>
          {#if row.description}<div class="text-[11px] text-muted-foreground">{row.description}</div>{/if}
          <div class="mt-1 flex items-start gap-1.5">
            <div class="min-w-0 flex-1 overflow-hidden" class:opacity-60={view.stale} title={view.stale ? 'From a run of an earlier revision' : ''}>
              {#if row.value === null && row.valueText}
                <span class="font-mono text-xs" data-testid="inspector-value-text">{row.valueText}</span>
              {:else if row.value === null}
                <span class="font-mono text-xs text-muted-foreground">no value yet</span>
              {:else}
                <ValueView value={row.value} types={model.types} {image} source={resultsPath === null ? null : `${resultsPath}:${row.id}`} />
              {/if}
            </div>
            {#if image && resultsPath !== null}
              <Button variant="outline" size="xs" title="Show in the image viewer" onclick={() => model.showImage({ node: resultsPath, port: row.id })}>
                <Eye />View
              </Button>
            {/if}
            {#if plotsOf(row.id).length > 0 && plottable}
              {@const open = plotOpen?.node === view.nodeId && plotOpen.port === row.id}
              <Button
                variant={open ? 'secondary' : 'outline'}
                size="xs"
                aria-pressed={open}
                data-testid="plot-toggle-{row.id}"
                title="Show the diagnostic plot of this value"
                onclick={() => togglePlot(row.id)}
              >
                <ChartLine />Plot
              </Button>
            {/if}
            {#if tensorOf(row.value) && plottable}
              {@const open = tensorOpen?.node === view.nodeId && tensorOpen.port === row.id}
              <Button
                variant={open ? 'secondary' : 'outline'}
                size="xs"
                aria-pressed={open}
                data-testid="tensor-toggle-{row.id}"
                title="Statistics and a bounded window of this tensor's elements"
                onclick={() => (tensorOpen = open ? null : { node: view.nodeId, port: row.id })}
              >
                <Grid3x3 />Elements
              </Button>
            {/if}
            {#if overlaysOf(row.id).length > 0 && resultsPath !== null}
              {@const shown = model.shownOverlays.includes(`${resultsPath}:${row.id}`)}
              <Button
                variant={shown ? 'secondary' : 'outline'}
                size="xs"
                aria-pressed={shown}
                data-testid="overlay-toggle-{row.id}"
                title="Draw over the image also when the node is not selected"
                onclick={() => model.toggleOverlay(resultsPath, row.id)}
              >
                <Shapes />Overlay
              </Button>
            {/if}
            {#if resourceSuffix(row.id) !== null && plottable && resultsPath !== null}
              <Button
                variant="outline"
                size="xs"
                data-testid="export-{row.id}"
                title="Save this value of the last run as files that a workflow can load again ({resourceSuffix(row.id)})"
                onclick={() => resultsPath !== null && model.exportOutput(resultsPath, row.id, resourceSuffix(row.id) ?? '')}
              >
                <FileDown />Save as file
              </Button>
            {/if}
            <Button
              variant={published ? 'secondary' : 'outline'}
              size="xs"
              title={published ? `Published as ${published}` : 'Publish as a workflow output'}
              onclick={() => togglePublish(row)}
            >
              {published ? 'Unpublish' : 'Publish'}
            </Button>
          </div>
          {#if published}<div class="mt-0.5 font-mono text-[11px] text-primary">⇢ {published}</div>{/if}
          {#if plotOpen?.node === view.nodeId && plotOpen.port === row.id && plottable}
            {@const entries = plotsOf(row.id)}
            <div class="mt-1 flex flex-col gap-1" data-testid="plot-panel-{row.id}">
              {#if entries.length > 1}
                <label class="flex items-center gap-1 text-[11px] text-muted-foreground">
                  Plot of
                  <select
                    class="rounded bg-field px-1 text-xs text-foreground"
                    data-testid="plot-select"
                    value={plotIndex}
                    onchange={(event) => (plotIndex = Number((event.currentTarget as HTMLSelectElement).value))}
                  >
                    {#each entries as entry (entry.index)}
                      <option value={entry.index}>{entry.label || 'the value'}</option>
                    {/each}
                  </select>
                  of {entries.length}
                </label>
              {/if}
              {#if plotError}
                <div class="text-[11px] text-destructive" data-testid="plot-error">{plotError}</div>
              {:else if plotData}
                {@const plot = plotData}
                <PlotView {plot} onfocus={(x, marker) => (model.plotFocus = x === null ? null : focusOverlay(plot, x, marker))} />
              {:else}
                <div class="text-[11px] text-muted-foreground">Computing the plot…</div>
              {/if}
            </div>
          {/if}
          {#if tensorOpen?.node === view.nodeId && tensorOpen.port === row.id && plottable}
            {@const summary = tensorOf(row.value)}
            {@const node = resultsPath ?? view.nodeId}
            {@const port = row.id}
            {#if summary}
              <TensorWindowView
                {summary}
                run={model.run}
                fetch={(index, offset, limit) => model.backend.tensorWindow(node, port, index, offset, limit)}
                fetchMap={(index, maxSide) => model.backend.tensorFeatureMap(node, port, index, maxSide)}
              />
            {/if}
          {/if}
          {#if model.resource?.action === 'saved' && model.resource.node === resultsPath && model.resource.port === row.id}
            {@const saved = model.resource.info}
            <div class="mt-0.5 text-[11px] text-muted-foreground" data-testid="resource-saved">
              Saved {fileName(saved.files[0] ?? '')} ({saved.format.format} v{saved.version}{saved.summary.checksum ? `, checksum ${saved.summary.checksum}` : ''}, {saved.files.length} files)
            </div>
          {/if}
        </div>
      {/each}

      {#if view.status}
        <div class="px-3 pt-3 pb-1 text-xs font-semibold">{model.debug.paused ? 'Paused run (so far)' : 'Last run'}{view.stale && !model.debug.paused ? ' (out of date)' : ''}</div>
        <div class="px-2 pb-2 text-xs" data-testid="inspector-run">
          <span class:text-success={view.status === 'ok'} class:text-destructive={view.status === 'failed'}>{view.status}</span>
          {#if view.durationNs !== null}<span class="text-muted-foreground"> · {formatDuration(view.durationNs)}</span>{/if}
          {#if view.runError}
            <div class="mt-1 text-destructive">{view.runError.message} <span class="font-mono text-[11px] opacity-70">[{view.runError.code ?? view.runError.kind}]</span></div>
          {/if}
        </div>
      {/if}
    {:else if model.selection.length > 1}
      <div class="p-3 text-xs text-muted-foreground">{model.selection.length} nodes selected. Press Delete to remove them.</div>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">Select a node to see its inputs, outputs, documentation and results.</div>
    {/if}
  </div>
</section>
