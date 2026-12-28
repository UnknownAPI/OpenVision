<script lang="ts">
  // The default node renderer. Draws any node purely from its NodeView,
  // which the projection derives from the backend's node definition.
  import { Handle, Position } from '@xyflow/svelte';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleMinus from '@lucide/svelte/icons/circle-minus';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import Fold from '@lucide/svelte/icons/chevrons-down-up';
  import Unfold from '@lucide/svelte/icons/chevrons-up-down';
  import ImageIcon from '@lucide/svelte/icons/image';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Play from '@lucide/svelte/icons/fast-forward';
  import StepInto from '@lucide/svelte/icons/arrow-down-to-line';
  import StepOut from '@lucide/svelte/icons/arrow-up-from-line';
  import StepOver from '@lucide/svelte/icons/step-forward';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import { carry } from '$lib/graph/carry.svelte';
  import { apart, ownerOf, portFeedback } from '$lib/graph/connection.svelte';
  import { MARK_TITLES, MARK_WORDS } from '$lib/graph/marks';
  import type { NodeView } from '$lib/graph/projection';
  import type { Type } from '$lib/bindings/Type';
  import { formatDuration, typeColor } from '$lib/format';

  let { data, selected, held = false }: { data: NodeView; selected: boolean; /** In the hand, on no canvas: its ports are only drawn. */ held?: boolean } = $props();
  const owner = ownerOf();
  const STEPS = [
    ['continue', 'Continue to the next breakpoint (F8)', Play],
    ['step_over', 'Step over (F10)', StepOver],
    ['step_into', 'Step into (F11)', StepInto],
    ['step_out', 'Step out (Shift+F11)', StepOut],
  ] as const;

  const invalid = $derived(data.errors.length > 0 || !data.known);
  /** Still drawn by the hand that put it here. */
  const arriving = $derived(!held && carry.arriving?.node === data.nodeId && carry.arriving.model === owner?.());
  const handleStyle = (type: Type | null) => `background:${typeColor(type)};width:9px;height:9px;`;
</script>

{#snippet dot(side: 'in' | 'out', port: string, type: Type | null, folded = false)}
  {#if held}
    <span class="ov-held-port" class:right={side === 'out'} class:folded style={handleStyle(type)} data-held-port={side} data-port={port}></span>
  {:else}
    <Handle
      type={side === 'in' ? 'target' : 'source'}
      position={side === 'in' ? Position.Left : Position.Right}
      id={port}
      style={handleStyle(type)}
      class="ov-port-{portFeedback(data.nodeId, port, side === 'in' ? 'input' : 'output', owner?.())}{folded ? ' folded' : ''}"
    />
  {/if}
{/snippet}

<div
  class="ov-node relative w-56 rounded-lg border border-transparent bg-card bg-clip-padding text-card-foreground shadow-[var(--shadow-small)]"
  class:border-primary={selected && !invalid}
  class:border-destructive={invalid}
  class:ring-1={selected}
  class:ring-primary={selected}
  class:invisible={arriving}
  class:ov-apart={!held && apart(owner?.(), data.nodeId)}
  data-name={data.title}
  data-testid={held ? undefined : `node-${data.nodeId}`}
  data-status={data.status ?? 'none'}
  data-invalid={invalid}
  data-paused={data.paused ?? 'none'}
  data-collapsed={data.collapsed}
  data-differs={data.differs?.how ?? 'none'}
  data-result={data.differs ? 'none' : (data.mark?.how ?? 'none')}
  class:ring-2={!!data.paused}
  class:ring-warning={!!data.paused}
>
  {#if !held}
    <!-- Folded, a node is its name, its state and the ports that are connected; one change of the layout, undone as one. -->
    <button
      class="fold nodrag"
      class:set={data.collapsed}
      title={data.collapsed ? 'Show all ports' : 'Fold to the name and the connected ports'}
      aria-label={data.collapsed ? `Unfold ${data.nodeId}` : `Fold ${data.nodeId}`}
      aria-expanded={!data.collapsed}
      data-fold={data.nodeId}
      data-testid="fold-{data.nodeId}"
    >{#if data.collapsed}<Unfold class="size-3" />{:else}<Fold class="size-3" />{/if}</button>
  {/if}
  {#if !held}
    {@const set = (data.breakpoints?.length ?? 0) > 0}
    <!-- At the corner, so that nothing in the node moves when it comes. -->
    <button
      class="break nodrag"
      class:set
      title={set ? `Pauses a debug run ${data.breakpoints!.join(' and ')} this node; click: no longer (F9)` : 'Pause a debug run before this node (F9)'}
      aria-label={set ? `Remove the breakpoint of ${data.nodeId}` : `Pause before ${data.nodeId}`}
      aria-pressed={set}
      data-break={data.nodeId}
    ><span data-testid={set ? 'breakpoint-marker' : undefined}></span></button>
  {/if}
  {#if data.paused && !held}
    <div class="ov-float nodrag nopan absolute -top-8 left-0 flex gap-0.5 p-0.5" role="group" aria-label="Continue from {data.nodeId}" data-testid="step-here">
      {#each STEPS as [command, title, Icon] (command)}
        <button class="rounded-md p-1 hover:bg-accent" {title} aria-label={title} data-debug={command}><Icon class="size-3.5" /></button>
      {/each}
    </div>
  {/if}
  <div class="relative flex items-center gap-1.5 px-3 pt-2 pb-0.5">
    {#if data.paused}
      <span class="shrink-0 text-2xs text-warning" title="The debug run waits {data.paused} this node" data-testid="paused-marker">
        waits {data.paused}
      </span>
    {/if}
    <div class="min-w-0 flex-1">
      <div class="truncate text-xs font-semibold" title={data.description}>{data.title}</div>
      <div class="truncate font-mono text-2xs text-muted-foreground">{data.nodeId}</div>
    </div>
    {#each data.bodies.length === 1 ? data.bodies : [] as body (body.subgraph)}
      <button
        class="nodrag p-0.5 text-muted-foreground hover:text-foreground"
        title="Open subgraph {body.subgraph}"
        aria-label="Open subgraph {body.subgraph}"
        data-open-subgraph={body.subgraph}
      >
        <FolderOpen class="size-3.5" />
      </button>
    {/each}
    {#if !data.known}
      <span title={data.bodies.length > 0 ? 'A subgraph this node runs does not exist' : (data.missingText ?? `Node type ${data.typeId} is not registered`)} data-testid="unavailable-node"><CircleAlert class="size-3.5 text-destructive" /></span>
    {:else if data.errors.length > 0}
      <span title={data.errors.map((d) => d.message).join('\n')}><CircleAlert class="size-3.5 text-destructive" /></span>
    {:else if data.warnings.length > 0}
      <span title={data.warnings.map((d) => d.message).join('\n')}><TriangleAlert class="size-3.5 text-warning" /></span>
    {/if}
    {#if data.differs}<span class="shrink-0 text-2xs text-primary" title="Differs from the compared workflow" data-testid="differs">{data.differs.how}</span>{/if}
    {#if data.mark}<span class="shrink-0 text-2xs {data.mark.how === 'waiting' ? 'text-muted-foreground' : 'text-warning'}" title={MARK_TITLES[data.mark.how]} data-testid="result-mark">{MARK_WORDS[data.mark.how]}</span>{/if}
    {#if data.iterations !== null}
      <span class="font-mono text-2xs text-muted-foreground" title="{data.iterations} iterations in the last run" data-testid="iterations">×{data.iterations}</span>
    {/if}
    {#if data.mark && data.mark.how !== 'changed' && data.status === 'ok'}
      <!-- Not the result of a run of the workflow as it is: no check, no time. -->
    {:else if data.status === 'ok'}
      <span class="flex items-center gap-1 font-mono text-2xs text-success" title="Executed successfully{data.mark && data.durationNs !== null ? ` in ${formatDuration(data.durationNs)}` : ''}">
        <CircleCheck class="size-3.5" />{data.durationNs === null || data.mark ? '' : formatDuration(data.durationNs)}
      </span>
    {:else if data.status === 'failed'}
      <span class="flex items-center gap-1 font-mono text-2xs text-destructive" title={data.runError?.message ?? 'Failed'}>
        <CircleX class="size-3.5" />failed
      </span>
    {:else if data.status === 'skipped'}
      <span class="flex items-center gap-1 font-mono text-2xs text-muted-foreground" title="Not run: {data.notRun}" data-testid="not-run">
        <CircleMinus class="size-3.5" />not run
      </span>
    {/if}
    {#if data.collapsed}
      <!-- Every port keeps its handle, so that connections still end at the node; only the connected ones are seen. -->
      {#each data.inputs as port (port.id)}
        {@render dot('in', port.id, port.type, port.kind !== 'connection')}
      {/each}
      {#each data.outputs as port (port.id)}
        {@render dot('out', port.id, port.type, !port.connected)}
      {/each}
    {/if}
  </div>
  {#if data.collapsed}
    {@const ins = data.inputs.filter((port) => port.kind === 'connection')}
    {@const outs = data.outputs.filter((port) => port.connected)}
    {#if ins.length + outs.length > 0}
      <div class="flex gap-2 px-3 pb-1.5 text-2xs text-muted-foreground" data-testid="folded-ports">
        <span class="min-w-0 flex-1 truncate" title={ins.map((port) => port.name).join(', ')}>{ins.map((port) => port.name).join(', ')}</span>
        <span class="min-w-0 flex-1 truncate text-right" title={outs.map((port) => port.name).join(', ')}>{outs.map((port) => port.name).join(', ')}</span>
      </div>
    {:else}
      <div class="pb-1.5"></div>
    {/if}
  {/if}

  {#if !data.collapsed}
    <div class="pb-2">
      {#each data.inputs as port (port.id)}
        <div
          class="relative flex h-5 items-center gap-1.5 px-3"
          title="{port.name}: {port.typeText}{port.description ? ' — ' + port.description : ''}"
          data-testid="input-{port.id}"
        >
          {@render dot('in', port.id, port.type)}
          <span class="truncate" class:text-destructive={port.hasError} class:text-primary={!port.hasError && data.differs?.at.includes(port.id)}>{port.name}</span>
          <span class="ml-auto max-w-28 truncate font-mono text-2xs text-muted-foreground">
            {#if port.kind === 'const' || port.kind === 'default'}
              <span class:italic={port.kind === 'default'}>{port.detail}</span>
            {:else if port.kind === 'input'}
              <span class="text-primary">⇠ {port.detail}</span>
            {:else if port.kind === 'variable'}
              <span class="text-primary" title="Variable {port.variable}">◆ {port.detail}</span>
            {:else if port.kind === 'expression'}
              <span class="text-primary" title={port.detail}>ƒ {port.detail}</span>
            {:else if port.kind === 'unbound'}
              <span class="text-destructive">unbound</span>
            {:else if port.type}
              {port.typeText}
            {/if}
          </span>
        </div>
      {/each}
      {#each data.outputs as port (port.id)}
        {@const mark = data.mark?.at[port.id]}
        <div
          class="relative flex h-5 items-center justify-end gap-1.5 px-3"
          title="{port.name}: {port.typeText}{port.description ? ' — ' + port.description : ''}"
          data-testid="output-{port.id}"
        >
          <span class="value mr-auto max-w-28 truncate font-mono text-2xs text-muted-foreground" title={mark?.title} data-testid={mark ? 'value-change' : undefined}>
            {#if port.hasImage}<ImageIcon class="inline size-3" />{#if mark}<span class="ml-1 text-warning">changed</span>{/if}{:else if mark?.was && mark.now}{mark.was} <span class="text-foreground">→ {mark.now}</span>{:else}{port.valueText}{#if mark}<span class="text-warning"> changed</span>{/if}{/if}
          </span>
          {#if port.published}<span class="text-2xs text-primary" title="Published workflow output">⇢</span>{/if}
          <span class="truncate">{port.name}</span>
          {@render dot('out', port.id, port.type)}
        </div>
      {/each}
    </div>
    {#if data.bodies.length > 1}
      <!-- A node that chooses between subgraphs lists them: what runs when. -->
      <div class="border-t py-0.5" data-testid="bodies">
        {#each data.bodies as body, index (index)}
          <button
            class="nodrag flex h-5 w-full items-center gap-1.5 px-2.5 text-left text-2xs hover:bg-accent"
            title="Open subgraph {body.subgraph}"
            aria-label="Open subgraph {body.subgraph} ({body.role})"
            data-open-subgraph={body.subgraph}
            data-ran={data.ran.includes(body.role)}
          >
            <span class:text-muted-foreground={!data.ran.includes(body.role)} class:text-success={data.ran.includes(body.role)}>
              {data.ran.includes(body.role) ? '▸ ' : ''}{body.role}
            </span>
            <span class="ml-auto truncate font-mono">{body.subgraph}</span>
            <FolderOpen class="size-3 shrink-0 text-muted-foreground" />
          </button>
        {/each}
      </div>
    {/if}
    {#if data.runError}
      <div class="ov-text rounded-b-lg bg-destructive/10 px-3 py-1.5 text-2xs text-destructive">
        {data.runError.message}
      </div>
    {/if}
  {/if}
</div>

<style>
  .break {
    position: absolute;
    z-index: 1;
    top: -9px;
    left: -9px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    opacity: 0;
  }
  .break span {
    width: 9px;
    height: 9px;
    border: 1.5px solid var(--destructive);
    border-radius: 50%;
    background: var(--card);
  }
  .ov-node:hover > .break,
  .break:focus-visible,
  .break.set {
    opacity: 1;
  }
  .break.set span,
  .break:hover span {
    background: var(--destructive);
  }
  .fold {
    position: absolute;
    z-index: 1;
    top: -9px;
    right: -9px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--card);
    color: var(--muted-foreground);
    box-shadow: var(--shadow-small);
    opacity: 0;
  }
  .fold:hover {
    color: var(--foreground);
  }
  .ov-node:hover > .fold,
  .fold:focus-visible {
    opacity: 1;
  }
  /* A port of a folded node that nothing is connected to: there, not seen. */
  .ov-node :global(.svelte-flow__handle.folded),
  .ov-node :global(.ov-held-port.folded) {
    opacity: 0;
  }
  /* What differs from the version the graph is compared with. */
  .ov-node[data-differs='new'] {
    outline: 2px solid var(--success);
    outline-offset: 2px;
  }
  .ov-node[data-differs='changed'],
  .ov-node[data-result='changed'] {
    outline: 2px solid var(--warning);
    outline-offset: 2px;
  }
  /* Looked at, not kept: the workflow is as it was. */
  .ov-node[data-result='preview'],
  .ov-node[data-result='approximate'] {
    outline: 2px dashed var(--warning);
    outline-offset: 2px;
  }
  /* From before the change: what it is stays readable, what it gave steps back. */
  .ov-node[data-result='waiting'] .value {
    opacity: 0.5;
  }
  /* From far away nobody reads the word: the whole node steps back. */
  :global([data-far='true']) .ov-node[data-result='waiting'] {
    opacity: 0.6;
  }
</style>
