<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import CarryLayer from '$lib/graph/CarryLayer.svelte';
  import GraphEditor from '$lib/graph/GraphEditor.svelte';
  import BottomPanel from '$lib/panels/BottomPanel.svelte';
  import ImageViewer from '$lib/panels/ImageViewer.svelte';
  import Inspector from '$lib/panels/Inspector.svelte';
  import AssistantSheet from '$lib/assistant/AssistantSheet.svelte';
  import MessageCircleQuestion from '@lucide/svelte/icons/message-circle-question-mark';
  import DatasetStudio from '$lib/data/DatasetStudio.svelte';
  import CalibrationStudio from '$lib/studio/CalibrationStudio.svelte';
  import LearnView from '$lib/learn/LearnView.svelte';
  import LearningCenter from '$lib/learn/LearningCenter.svelte';
  import Toolbar from '$lib/panels/Toolbar.svelte';
  import Tasks from '$lib/panels/Tasks.svelte';
  import ArrangementList from '$lib/shell/ArrangementList.svelte';
  import CommandPalette from '$lib/shell/CommandPalette.svelte';
  import KeyList from '$lib/shell/KeyList.svelte';
  import ConfirmQuestion from '$lib/shell/ConfirmQuestion.svelte';
  import LeaveQuestion from '$lib/shell/LeaveQuestion.svelte';
  import NewProject from '$lib/shell/NewProject.svelte';
  import SaveQuestion from '$lib/shell/SaveQuestion.svelte';
  import Tips from '$lib/shell/Tips.svelte';
  import { quiet } from '$lib/shell/ambient';
  import { fadeScrolling } from '$lib/shell/fade';
  import { confirming } from '$lib/shell/confirm.svelte';
  import ShapeQuestion from '$lib/shell/ShapeQuestion.svelte';
  import { asking } from '$lib/graph/forms.svelte';
  import Grip from '$lib/shell/Grip.svelte';
  import TopBar from '$lib/shell/TopBar.svelte';
  import Sidebar from '$lib/shell/Sidebar.svelte';
  import { heard, withKeys } from '$lib/shell/commands';
  import { arrange, BAR, GAP, INSPECTOR, LINGER, LOWER, SIDE, VIEWER, type Box } from '$lib/shell/layout';
  import Pin from '@lucide/svelte/icons/pin';
  import { sheet } from '$lib/shell/motion';
  import { Button } from '$lib/components/ui/button';
  import type { AppModel } from '$lib/state/app.svelte';
  import { contributed } from '$lib/shell/places';
  import type { Component } from 'svelte';

  let { model: first }: { model: AppModel } = $props();

  const bench = $derived(first.bench);
  const shell = $derived(bench.shell);
  /** The document the panels show: the one of the place one works in. */
  const model = $derived(bench.active);
  /** A contributed place that is shown, if any. */
  const elsewhere = $derived(contributed(bench));

  let wide = $state(1440);
  let high = $state(900);
  let ratio = $state(1);
  // The properties are there while something is chosen, and give their room back when nothing
  // is. A choice taken back and made again at once (a click on the canvas, then on a node) keeps
  // them: they leave only when nothing has been chosen for a moment.
  let chosen = $state(false);
  $effect(() => {
    if (model.selection.length > 0) return void (chosen = true);
    const later = setTimeout(() => (chosen = false), LINGER);
    return () => clearTimeout(later);
  });
  const at = $derived(arrange(wide, high, { ...shell.wishes(bench.panes.length === 2), inspector: shell.properties(chosen) || bench.assistant.open }, ratio));
  const place = (box: Box) => `left:${box.x}px;top:${box.y}px;width:${box.w}px;height:${box.h}px`;

  $effect(() => {
    document.documentElement.classList.toggle('dark', bench.theme === 'dark');
    document.documentElement.dataset.density = shell.density;
  });

  $effect(() => quiet(document));
  $effect(() => fadeScrolling(document));

  function keydown(event: KeyboardEvent) {
    // Taken already where the focus is: the measurements of the viewer have an
    // undo of their own, which must not undo the workflow as well.
    if (event.defaultPrevented) return;
    // Wherever the focus is; the viewer takes its own Escapes first.
    if (event.key === 'Escape' && model.viewerMaximised) {
      event.preventDefault();
      model.viewerMaximised = false;
      return;
    }
    const command = heard(bench, event);
    if (!command) return;
    event.preventDefault();
    void command.run(bench);
  }
</script>

<!-- Another program may have changed the file while the window was in the background. -->
<!-- The two buttons at the side of a mouse go back and forth. -->
<svelte:window onkeydown={keydown} onmouseup={(event) => (event.button === 3 || event.button === 4) && (event.preventDefault(), bench.way.go(event.button === 3 ? -1 : 1))} onfocus={() => (void model.checkDisk(), bench.versions.again())} bind:devicePixelRatio={() => ratio, (now) => (ratio = now || 1)} />

<!-- Outside the workflow what the window has to say lies over the sheet and moves
     nothing; what only concerns the workflow file waits for the workflow. -->
{#snippet over(model: AppModel)}
  <div class="pointer-events-none absolute top-[52px] right-4 z-30 flex max-w-[min(36rem,calc(100%-2rem))] flex-col items-end gap-2">{@render notices(model, false)}</div>
{/snippet}

<!-- What the window has to say lies over the graph, at the top of it. -->
{#snippet notices(model: AppModel, file = true)}
  {#if model.error}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 items-start gap-2 px-3 py-2 text-xs text-destructive" role="alert" data-testid="error-banner">
      <div class="min-w-0 flex-1">
        <span class="font-semibold">{model.error.message}</span>
        {#each model.error.diagnostics as diagnostic, index (index)}
          <div>{diagnostic.message} <span class="font-mono text-2xs opacity-70">[{diagnostic.code}]</span></div>
        {/each}
      </div>
      <button title="Dismiss" aria-label="Dismiss" onclick={() => model.dismissError()}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if model.diskConflict}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 flex-wrap items-center gap-2 px-3 py-2 text-xs" role="alert" data-testid="disk-conflict">
      <span class="min-w-60 flex-1">
        <span class="font-semibold text-warning">The file was changed by another program.</span>
        This window has unsaved changes. Reload shows the file's version (undo brings yours back); Overwrite replaces the file with yours.
      </span>
      <Button variant="outline" size="xs" data-testid="disk-compare" onclick={() => (model.doc?.path && model.compareTo(model.doc.path), shell.show('workflow'))}>What differs</Button>
      <Button variant="outline" size="xs" data-testid="disk-reload" onclick={() => model.reloadFromDisk()}>Reload</Button>
      <Button variant="outline" size="xs" data-testid="disk-overwrite" onclick={() => model.overwriteDisk()}>Overwrite</Button>
      <Button variant="outline" size="xs" data-testid="disk-keep" onclick={() => model.dismissDiskConflict()}>Keep editing</Button>
    </div>
  {:else if model.notice}
    <div class="ov-float ov-text pointer-events-auto flex shrink-0 items-center gap-2 px-3 py-2 text-xs" role="status" data-testid="notice">
      <span class="min-w-0 flex-1">{model.notice}</span>
      <button title="Dismiss" aria-label="Dismiss notice" onclick={() => (model.notice = null)}><X class="size-3.5" /></button>
    </div>
  {/if}
  {#if file && model.doc && model.doc.migrated_from !== null}
    <div
      class="ov-float pointer-events-auto shrink-0 self-start px-3 py-1.5 text-xs text-warning"
      data-testid="migration-notice"
      title="The file on disk is unchanged. Saving writes the current format and keeps the original next to it as a .v{model.doc.migrated_from}.bak file."
    >
      Upgraded from format v{model.doc.migrated_from} (not yet saved)
    </div>
  {/if}
  {#if file && model.doc?.layout_warning}
    <div class="ov-float ov-text pointer-events-auto shrink-0 px-3 py-2 text-xs text-warning">Layout: {model.doc.layout_warning}</div>
  {/if}
{/snippet}

<!-- Every sheet has its place by itself. One that comes or goes slides over the
     graph, which has its new size at once and shows the same as before. -->
<div class="relative isolate h-full overflow-clip bg-background" bind:clientWidth={() => wide, (now) => (wide = now || 1440)} bind:clientHeight={() => high, (now) => (high = now || 900)}>
  <div class="absolute z-20" style={place(at.bar)}><TopBar {model} /></div>
  {#if bench.learn.center}
    <div class="flex h-full flex-col gap-2 px-2.5 pt-[44px] pb-2.5">
      <div class="min-h-0 flex-1"><LearningCenter {model} /></div>
    </div>
  {:else if !bench.studio.open && !bench.data.open && elsewhere}
    <!-- A place contributed through the registry: the whole window below the bar. -->
    {@const Place = elsewhere.component as Component<{ model: AppModel }>}
    <div class="flex h-full flex-col gap-2 px-2.5 pt-[44px] pb-2.5">
      {@render over(model)}
      <div class="ov-sheet flex min-h-0 flex-1 flex-col overflow-hidden" role="region" aria-label={elsewhere.name} data-testid="place-{elsewhere.id}"><Place {model} /></div>
    </div>
  {:else if bench.studio.open || bench.data.open}
    <div class="flex h-full flex-col gap-2 px-2.5 pt-[44px] pb-2.5">
      {@render over(model)}
      <div class="ov-sheet flex min-h-0 flex-1 flex-col overflow-hidden">
        {#if bench.studio.open}<CalibrationStudio {model} />{:else}<DatasetStudio {model} />{/if}
      </div>
      {#if bench.learn.beside}
        <div class="ov-float absolute top-14 right-2.5 bottom-2.5 z-40 flex w-80 max-w-[calc(100%-1.25rem)] flex-col pt-2" role="dialog" aria-label="Learn" data-testid="learn-beside"><LearnView {model} /></div>
      {:else if bench.assistant.open}
        <!-- In a studio the assistant floats beside it, as Learn does. -->
        <aside class="ov-float absolute top-14 right-2.5 bottom-2.5 z-40 flex w-96 max-w-[calc(100%-1.25rem)] flex-col overflow-hidden" aria-label="Assistant" data-testid="assistant-beside"><AssistantSheet assistant={bench.assistant} selection={[]} types={model.types} /></aside>
      {/if}
    </div>
  {:else}
    {#each bench.panes as shown, i (i)}
      <!-- What is touched is what one works on. -->
      <div class="absolute z-0 {bench.panes.length === 2 ? `ov-half-${i}` : ''} {i !== bench.focus ? 'ov-aside' : ''}" style="{place(i === 0 ? at.graph : at.beside)};clip-path:inset({BAR.y + BAR.h - at.graph.y}px {-GAP}px {-GAP}px {-GAP}px)" onpointerdowncapture={() => (bench.focus = i as 0 | 1)} onfocusin={() => (bench.focus = i as 0 | 1)} role="group" aria-label={i === 0 ? 'Workflow' : 'Secondary workflow'} data-testid="pane-{i}">
        {#key shown}<div class="ov-ground h-full"><GraphEditor model={shown} pane={i} {notices} /></div>{/key}
      </div>
    {/each}
    {#if at.shown.split}
      <Grip
        label="Width of the first workflow"
        axis="x"
        place="left:{at.beside.x - GAP}px;top:{at.graph.y}px;height:{at.graph.h}px"
        value={at.graph.w}
        min={160}
        max={at.graph.w + at.beside.w - 160}
        usual={(at.graph.w + at.beside.w) / 2}
        onchange={(w) => (shell.splitShare = Math.min(0.9, Math.max(0.1, w / (at.graph.w + at.beside.w))))}
      />
    {/if}

    {#if at.shown.side}
      <div class="absolute z-10" style={place(at.side)} transition:sheet={{ x: -28 }}><Sidebar {model} /></div>
      <Grip label="Width of the panel" axis="x" place="left:{at.side.x + at.side.w}px;top:{at.side.y}px;height:{at.side.h}px" value={at.side.w} min={SIDE.min} max={at.most.side} usual={SIDE.usual} onchange={(w) => (shell.sideWidth = w)} />
    {/if}

    {#key model}
      {#if at.shown.viewer}
        <!-- Maximised it lies over the rest, which stays as it is. -->
        <div class={model.viewerMaximised ? 'fixed inset-0 z-40 flex bg-panel' : 'ov-sheet absolute z-10 flex overflow-hidden'} style={model.viewerMaximised ? '' : place(at.viewer)} data-testid="viewer-panes" transition:sheet={at.stacked ? { y: 20 } : { x: 20 }}>
          <div class="min-w-0 flex-1"><ImageViewer {model} /></div>
          {#if model.comparing}
            <div class="min-w-0 flex-1 border-l" data-testid="compare-pane"><ImageViewer {model} pane="compare" /></div>
          {/if}
        </div>
      {/if}
      {#if at.shown.lower}
        <div class="ov-sheet absolute z-10 overflow-hidden" style={place(at.lower)} transition:sheet={{ y: 24 }}><BottomPanel {model} /></div>
      {/if}
      {#if at.shown.inspector}
        {#if bench.assistant.open}
        <!-- The assistant takes the place of the properties while it is open. -->
        <!-- Global: the outer block (the place of the properties) comes and goes too. -->
        <aside class="ov-sheet absolute z-10 flex flex-col overflow-hidden" style={place(at.inspector)} aria-label="Assistant" transition:sheet|global={{ x: 28 }}>
          <AssistantSheet assistant={bench.assistant} selection={model.selection} types={model.types} />
        </aside>
        {:else}
        <aside class="ov-sheet absolute z-10 flex flex-col overflow-hidden" style={place(at.inspector)} aria-label="Properties" transition:sheet|global={{ x: 28 }}>
          <div class="flex h-8 shrink-0 items-center gap-0.5 pr-1.5 pl-3 text-2xs text-muted-foreground">
            <span class="flex-1">Properties</span>
            {#if model.selection.length === 1}
              <Button variant="ghost" size="icon-xs" aria-label="Explain this node" title="Ask the assistant to explain this node" onclick={() => bench.assistant.show().then(() => bench.assistant.explainNode(model.selection[0]!))} data-testid="explain-node"><MessageCircleQuestion /></Button>
            {/if}
            <Button variant="ghost" size="icon-xs" class={shell.pinned ? 'text-primary' : ''} aria-pressed={shell.pinned} aria-label="Keep the properties open" title={shell.pinned ? 'Pinned: they stay while nothing is selected. Click to let them follow the selection' : 'Keep the properties open while nothing is selected'} onclick={() => (shell.pinned = !shell.pinned)} data-testid="pin-inspector"><Pin /></Button>
            <Button variant="ghost" size="icon-xs" aria-label="Put the properties away" title={withKeys(shell, 'view.inspector', 'Put the properties away until you call them back')} onclick={() => (shell.inspector = false)} data-testid="hide-inspector"><X /></Button>
          </div>
          <div class="min-h-0 flex-1"><Inspector {model} /></div>
        </aside>
        {/if}
      {/if}
    {/key}

    {#if at.shown.viewer && !at.stacked}
      {@const both = at.viewer.x + at.viewer.w - at.graph.x}
      <Grip label="Viewer width" axis="x" direction={-1} place="left:{at.viewer.x - GAP}px;top:{at.viewer.y}px;height:{at.viewer.h}px" value={at.viewer.w} min={VIEWER.min} max={both - GAP - 240} usual={both * VIEWER.usual} onchange={(w) => (shell.viewerShare = Math.min(0.9, Math.max(0.1, w / (both - GAP))))} />
    {:else if at.shown.viewer}
      {@const both = at.graph.h + at.viewer.h}
      <Grip label="Viewer height" axis="y" direction={-1} place="left:{at.viewer.x}px;top:{at.viewer.y - GAP}px;width:{at.viewer.w}px" value={at.viewer.h} min={100} max={both - 100} usual={both * VIEWER.usual} onchange={(h) => (shell.viewerShare = Math.min(0.9, Math.max(0.1, h / both)))} />
    {/if}
    {#if at.shown.lower}
      <Grip label="Height of the panel below" axis="y" direction={-1} place="left:{at.lower.x}px;top:{at.lower.y - GAP}px;width:{at.lower.w}px" value={at.lower.h} min={LOWER.min} max={at.most.lower} usual={LOWER.usual} onchange={(h) => (shell.lowerHeight = h)} />
    {/if}
    {#if at.shown.inspector}
      <Grip label="Width of the properties" axis="x" direction={-1} place="left:{at.inspector.x - GAP}px;top:{at.inspector.y}px;height:{at.inspector.h}px" value={at.inspector.w} min={INSPECTOR.min} max={at.most.inspector} usual={INSPECTOR.usual} onchange={(w) => (shell.inspectorWidth = w)} />
    {/if}
    <div class="pointer-events-none absolute z-10 flex justify-start @container" style={place(at.tools)}><Toolbar {model} side={at.shown.side} /></div>
  {/if}
  {#if shell.palette}<CommandPalette {bench} />{/if}
  {#if shell.keyList}<KeyList {bench} />{/if}
  {#if shell.arranging}<ArrangementList {shell} />{/if}
  <CarryLayer {model} />
  {#if bench.leaving}{#key bench.leaving}<LeaveQuestion question={bench.leaving} />{/key}{/if}
  {#if bench.project.starting}<NewProject project={bench.project} />{/if}
  {#if bench.unsaved}{#key bench.unsaved}<SaveQuestion question={bench.unsaved} />{/key}{/if}
  {#if confirming.now}{#key confirming.now}<ConfirmQuestion doubt={confirming.now} />{/key}{/if}
  <Tips />
  {#if asking.now}{#key asking.now}<ShapeQuestion question={asking.now} />{/key}{/if}
</div>
