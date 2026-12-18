// What can be done, each thing once: the menu, the keys and the list of
// everything (`CommandPalette`) read it here. A contribution registers its own
// in the same registry and is then in all three.
import { tick } from 'svelte';
import { commands, type Command } from '$lib/extensibility/registry';
import { leaveAll, placeOf } from './places';
import { carry } from '$lib/graph/carry.svelte';
import { GIVEN } from './arrangements.svelte';
import { keysOf, shown } from './keys.svelte';
import { glide } from './motion';
import type { ShellModel } from './shell.svelte';
import type { Workbench } from './workbench.svelte';
import { sideViews } from './views';

/** The field that finds a node by name, in the bar below the graph. */
const findField = () => (typeof document === 'undefined' ? null : document.querySelector<HTMLInputElement>('[data-testid="find-node"]'));
const atWork = (bench: Workbench) => placeOf(bench.active) === 'workflow';
const doc = (bench: Workbench) => bench.active.doc;
const textSelected = () => (globalThis.getSelection?.()?.toString() ?? '') !== '';

/**
 * Closer or farther by a factor, about the middle of the graph. Not `zoomIn` of
 * `useSvelteFlow`: that one is taken from the store when the hook is called and
 * acts on a store the canvas no longer uses; `setZoom` reads the one it uses now.
 */
export function zoomGraph(model: Workbench['active'], factor: number): void {
  const flow = carry.surfaceOf(model)?.flow;
  if (flow) void flow.setZoom(flow.getZoom() * factor, { duration: glide(150) });
}

const builtin: Command[] = [
  { id: 'go.anything', name: 'Command palette', group: 'Go', keys: ['Ctrl+K', 'Ctrl+P'], typing: true, anywhere: true, run: (b) => (b.shell.palette = !b.shell.palette) },
  { id: 'file.new', name: 'New workflow', group: 'File', keys: ['Ctrl+N'], typing: true, run: (b) => b.newDocument() },
  { id: 'file.open', name: 'Open…', group: 'File', keys: ['Ctrl+O'], typing: true, run: (b) => b.open() },
  { id: 'file.open-folder', name: 'Open folder…', group: 'File', also: 'project explorer', run: (b) => b.project.choose().then(() => b.shell.show('project')) },
  { id: 'file.template', name: 'New from template…', group: 'File', run: (b) => b.newFromTemplate() },
  { id: 'file.new-project', name: 'New project…', group: 'File', also: 'project template example folder', run: (b) => b.project.startNew() },
  { id: 'project.describe', name: 'Rename project…', group: 'File', also: 'project name description', ready: (b) => b.project.folder !== null, run: (b) => b.project.showAbout() },
  { id: 'file.save', name: 'Save', group: 'File', keys: ['Ctrl+S'], typing: true, ready: (b) => doc(b) !== null, run: (b) => b.active.save() },
  { id: 'file.save-as', name: 'Save as…', group: 'File', keys: ['Ctrl+Shift+S'], typing: true, ready: (b) => doc(b) !== null, run: (b) => b.active.saveAs() },
  { id: 'file.close', name: 'Close this workflow', group: 'File', keys: ['Ctrl+W'], typing: true, ready: (b) => !b.active.blank || b.documents.length > 1, run: (b) => b.close() },
  { id: 'file.show', name: 'Show in the project', group: 'File', also: 'explorer folder reveal', ready: (b) => b.project.inside(doc(b)?.path ?? null) !== null, run: (b) => b.project.reveal(b.project.inside(doc(b)!.path)!) },
  { id: 'file.compare', name: 'Compare with another workflow…', group: 'File', also: 'difference changes version', ready: (b) => doc(b) !== null, run: (b) => b.active.compareWith().then((chosen) => chosen && b.shell.show('workflow')) },
  { id: 'file.history', name: 'Workflow history', group: 'File', also: 'git history commits compare', ready: (b) => b.project.inside(doc(b)?.path ?? null) !== null, run: (b) => b.versions.historyOf(doc(b)?.path ?? null) },
  { id: 'file.set-aside', name: 'Move changes to an experiment…', group: 'File', also: 'try copy compare', ready: (b) => doc(b)?.dirty === true && doc(b)?.path !== null, run: (b) => b.active.experiment.setAside() },
  { id: 'file.experiment', name: 'Edit the experiment in a tab', group: 'File', also: 'scratch try copy graph', ready: (b) => b.active.experiment.file !== null, run: (b) => b.active.experiment.edit() },
  { id: 'file.experiments', name: 'Clean up experiments…', group: 'File', also: 'delete old experiments size date', run: (b) => b.active.experiment.listOlder() },
  { id: 'file.resource', name: 'Add resource from file…', group: 'File', also: 'model pattern calibration', ready: (b) => doc(b) !== null && b.active.resourceSuffixes.length > 0, run: (b) => b.active.useResourceFile() },

  { id: 'edit.undo', name: 'Undo', group: 'Edit', keys: ['Ctrl+Z'], ready: (b) => doc(b)?.can_undo === true, run: (b) => b.active.undo() },
  { id: 'edit.redo', name: 'Redo', group: 'Edit', keys: ['Ctrl+Y', 'Ctrl+Shift+Z'], ready: (b) => doc(b)?.can_redo === true, run: (b) => b.active.redo() },
  { id: 'edit.copy', name: 'Copy the selected nodes', group: 'Edit', keys: ['Ctrl+C'], ready: (b) => b.active.selection.length > 0 && !textSelected(), run: (b) => b.active.copySelection() },
  { id: 'edit.group', name: 'Group the selected nodes', group: 'Edit', also: 'frame label', keys: ['Ctrl+G'], ready: (b) => b.active.selection.length > 0, run: (b) => b.active.groupSelection('') },
  { id: 'edit.select-all', name: 'Select all nodes', group: 'Edit', keys: ['Ctrl+A'], ready: (b) => (b.active.graph.nodes.length ?? 0) > 0 && !textSelected(), run: (b) => b.active.select(b.active.graph.nodes.map((n) => n.id)) },
  {
    id: 'edit.rename-node',
    name: 'Rename the selected node',
    group: 'Edit',
    also: 'identifier id name',
    keys: ['F2'],
    // Also from the field that found the node; no other text field gives F2 up.
    typing: true,
    // The files of the project rename their own row with F2.
    ready: (b) => {
      if (b.active.selection.length !== 1 || typeof document === 'undefined') return b.active.selection.length === 1;
      const at = document.activeElement;
      if (at?.closest('[data-testid="project-explorer"]')) return false;
      return !isTextField(at) || (at as HTMLElement).dataset.testid === 'find-node';
    },
    run: (b) => {
      b.shell.inspector = true;
      void tick().then(() => document.querySelector<HTMLButtonElement>('[data-testid="rename-node"]')?.click());
    },
  },
  { id: 'edit.paste', name: 'Paste nodes', group: 'Edit', keys: ['Ctrl+V'], ready: (b) => b.clipboard !== null, run: (b) => b.active.paste() },

  {
    id: 'graph.find',
    name: 'Find a node',
    group: 'Graph',
    also: 'search name node',
    keys: ['Ctrl+F'],
    ready: (b) => atWork(b),
    run: () => {
      const field = findField();
      field?.focus();
      field?.select();
    },
  },
  {
    id: 'graph.comment',
    name: 'Add a comment',
    group: 'Graph',
    also: 'note text layout',
    ready: (b) => atWork(b) && carry.surfaceOf(b.active) !== null,
    run: (b) => {
      // A note in the middle of the visible part of the canvas.
      const here = carry.surfaceOf(b.active);
      if (!here) return;
      const bounds = here.element.getBoundingClientRect();
      void b.active.addComment(here.flow.screenToFlowPosition({ x: bounds.left + bounds.width / 2 - 110, y: bounds.top + bounds.height / 2 - 40 }));
    },
  },
  { id: 'graph.follow', name: 'Highlight nodes connected to the selection', group: 'Graph', also: 'focus dependencies upstream downstream impact highlight', keys: ['Shift+F'], on: (b) => b.active.following, ready: (b) => b.active.following || b.active.selectedNode !== null, run: (b) => (b.active.following = !b.active.following) },
  { id: 'graph.tidy', name: 'Auto-layout graph', group: 'Graph', also: 'automatic layout arrange tidy', ready: (b) => b.active.graph.nodes.length > 1 && carry.surfaceOf(b.active)?.tidy !== undefined, run: (b) => carry.surfaceOf(b.active)?.tidy?.() },

  { id: 'run.run', name: 'Run', group: 'Run', keys: ['F5'], typing: true, run: (b) => b.active.runWorkflow() },
  { id: 'run.stop', name: 'Stop the run', group: 'Run', keys: ['Shift+F5'], typing: true, ready: (b) => b.active.running, run: (b) => b.active.cancelRun() },
  { id: 'run.validate', name: 'Validate', group: 'Run', also: 'check problems', keys: ['F7'], typing: true, ready: (b) => doc(b) !== null, run: (b) => b.active.validate() },
  { id: 'run.auto', name: 'Run on change', group: 'Run', also: 'automatic', ready: (b) => b.active.autoRunBlockers.length === 0, on: (b) => b.active.autoRun, run: (b) => (b.active.autoRun = !b.active.autoRun) },
  { id: 'debug.start', name: 'Debug', group: 'Run', also: 'breakpoints', keys: ['Ctrl+F5'], typing: true, run: (b) => b.active.debug.start(false) },
  { id: 'debug.paused', name: 'Debug from the first node', group: 'Run', keys: ['Ctrl+Shift+F5'], typing: true, run: (b) => b.active.debug.start(true) },
  {
    id: 'debug.expression',
    name: 'Evaluate an expression…',
    group: 'Run',
    also: 'playground expression type value scratch',
    ready: (b) => b.active.debug.paused === null && !b.active.debug.active,
    run: (b) => {
      b.active.bottomTab = 'debug';
      requestAnimationFrame(() => document.querySelector<HTMLInputElement>('[data-testid="expression-input"]')?.focus());
    },
  },
  { id: 'debug.mark', name: 'Breakpoint at the selected nodes', group: 'Run', also: 'pause debug', keys: ['F9'], ready: (b) => b.active.selection.length > 0, run: (b) => b.active.debug.mark(b.active.selection) },
  { id: 'debug.continue', name: 'Continue to the next breakpoint', group: 'Run', keys: ['F8'], typing: true, ready: (b) => b.active.debug.paused !== null, run: (b) => b.active.debug.command('continue') },
  { id: 'debug.over', name: 'Step over', group: 'Run', keys: ['F10'], typing: true, ready: (b) => b.active.debug.paused !== null, run: (b) => b.active.debug.command('step_over') },
  { id: 'debug.into', name: 'Step into', group: 'Run', keys: ['F11'], typing: true, ready: (b) => b.active.debug.paused !== null, run: (b) => b.active.debug.command('step_into') },
  { id: 'debug.out', name: 'Step out', group: 'Run', keys: ['Shift+F11'], typing: true, ready: (b) => b.active.debug.paused !== null, run: (b) => b.active.debug.command('step_out') },

  { id: 'view.side', name: 'Toggle side panel', group: 'View', keys: ['Ctrl+B'], typing: true, on: (b) => b.shell.side !== null, run: (b) => (b.shell.side === null ? b.shell.callSide() : b.shell.hideSide()) },
  { id: 'assist.ask', name: 'Ask the assistant…', group: 'Assistant', also: 'ai help chat question explain', keys: ['Ctrl+Shift+A'], typing: true, on: (b) => b.assistant.open, run: (b) => (b.assistant.open ? b.assistant.hide() : b.assistant.show()) },
  { id: 'assist.explain-node', name: 'Explain this node', group: 'Assistant', also: 'ai what does help', ready: (b) => b.active.selection.length === 1, run: (b) => b.assistant.show().then(() => b.assistant.explainNode(b.active.selection[0]!)) },
  { id: 'assist.improve-node', name: 'Improve this node…', group: 'Assistant', also: 'ai better tune parameters settings', ready: (b) => b.active.selection.length === 1, run: (b) => b.assistant.show().then(() => b.assistant.improveNode(b.active.selection[0]!)) },
  { id: 'assist.image', name: 'Ask about the image in view', group: 'Assistant', also: 'ai picture region look see what', ready: (b) => b.active.viewing !== null, run: (b) => b.assistant.attachViewed() },
  { id: 'assist.diagnose', name: 'Diagnose', group: 'Assistant', also: 'ai error problem failed why', ready: (b) => (b.active.doc?.diagnostics.length ?? 0) > 0 || b.active.run?.report.status === 'failed', run: (b) => b.assistant.show().then(() => b.assistant.diagnose()) },
  { id: 'view.inspector', name: 'Properties', group: 'View', also: 'inspector hide show', keys: ['Ctrl+Shift+B'], typing: true, on: (b) => b.shell.inspector, run: (b) => (b.shell.inspector = !b.shell.inspector) },
  { id: 'view.pin-inspector', name: 'Keep the properties open', group: 'View', also: 'pin inspector', on: (b) => b.shell.pinned, run: (b) => (b.shell.pinned = !b.shell.pinned) },
  { id: 'view.viewer', name: 'Picture', group: 'View', also: 'image viewer', keys: ['Ctrl+I'], typing: true, on: (b) => b.shell.viewer, run: (b) => (b.shell.viewer = !b.shell.viewer) },
  { id: 'view.lower', name: 'Toggle bottom panel', group: 'View', also: 'timings dataset resources debug', keys: ['Ctrl+J'], typing: true, on: (b) => b.shell.lower, run: (b) => (b.shell.lower = !b.shell.lower) },
  { id: 'view.split', name: 'Split view', group: 'View', also: 'split', keys: ['Ctrl+\\'], typing: true, ready: (b) => b.documents.length > 1, on: (b) => b.panes.length === 2, run: (b) => b.split() },
  { id: 'view.zoom-in', name: 'Zoom in', group: 'View', also: 'closer magnify graph', keys: ['Ctrl+=', 'Ctrl+Shift++'], ready: (b) => atWork(b), run: (b) => zoomGraph(b.active, 1.2) },
  { id: 'view.zoom-out', name: 'Zoom out', group: 'View', also: 'farther graph', keys: ['Ctrl+-'], ready: (b) => atWork(b), run: (b) => zoomGraph(b.active, 1 / 1.2) },
  { id: 'view.fit', name: 'Show the whole graph', group: 'View', also: 'fit zoom all', keys: ['Ctrl+0'], ready: (b) => atWork(b), run: (b) => void carry.surfaceOf(b.active)?.flow.fitView({ duration: glide(200), padding: '8%' }) },
  { id: 'view.minimap', name: 'Overview map of the graph', group: 'View', also: 'minimap navigator', ready: (b) => atWork(b), on: (b) => b.shell.minimap, run: (b) => (b.shell.minimap = !b.shell.minimap) },
  { id: 'view.sizes', name: 'Reset panel sizes', group: 'View', also: 'reset layout', run: (b) => b.shell.usualSizes() },
  { id: 'view.arrangements', name: 'Window layouts…', group: 'View', also: 'layout named save restore workspace panels', run: (b) => (b.shell.arranging = true) },
  { id: 'view.arrangement-before', name: 'Restore previous layout', group: 'View', also: 'layout restore arrangement', ready: (b) => b.shell.arrangements.before !== null, run: (b) => b.shell.arrangements.back() },
  { id: 'view.keys', name: 'Keys…', group: 'View', also: 'shortcuts keyboard customize hotkeys', anywhere: true, run: (b) => (b.shell.keyList = true) },
  { id: 'view.theme', name: 'Toggle light and dark theme', group: 'View', also: 'theme appearance', anywhere: true, run: (b) => b.setTheme(b.theme === 'dark' ? 'light' : 'dark') },
  { id: 'view.density', name: 'Comfortable density', group: 'View', also: 'density comfortable compact spacing touch', anywhere: true, on: (b) => b.shell.density === 'comfortable', run: (b) => (b.shell.density = b.shell.density === 'compact' ? 'comfortable' : 'compact') },
  { id: 'view.theme-system', name: 'Use system theme', group: 'View', also: 'theme appearance', anywhere: true, ready: (b) => b.shell.appearance !== 'system', run: (b) => b.setTheme('system') },

  { id: 'go.next', name: 'Next workflow', group: 'Go', keys: ['Ctrl+Tab', 'Ctrl+PageDown'], typing: true, ready: (b) => b.documents.length > 1, run: (b) => b.turn(1) },
  { id: 'go.previous', name: 'Previous workflow', group: 'Go', keys: ['Ctrl+Shift+Tab', 'Ctrl+PageUp'], typing: true, ready: (b) => b.documents.length > 1, run: (b) => b.turn(-1) },
  { id: 'go.back', name: 'Go back', group: 'Go', also: 'history navigate previous place', keys: ['Alt+ArrowLeft'], typing: true, anywhere: true, ready: (b) => b.way.canBack, run: (b) => b.way.go(-1) },
  { id: 'go.forth', name: 'Go forward', group: 'Go', also: 'history navigate next place', keys: ['Alt+ArrowRight'], typing: true, anywhere: true, ready: (b) => b.way.canForth, run: (b) => b.way.go(1) },
  { id: 'go.problem', name: 'Next problem', group: 'Go', also: 'error warning diagnostic', keys: ['F4'], typing: true, ready: (b) => b.active.problems.length > 0, run: (b) => b.active.nextProblem(1) },
  { id: 'go.problem-before', name: 'Previous problem', group: 'Go', also: 'error warning diagnostic', keys: ['Shift+F4'], typing: true, ready: (b) => b.active.problems.length > 0, run: (b) => b.active.nextProblem(-1) },
  { id: 'go.tasks', name: 'Background tasks', group: 'Go', also: 'task center progress jobs running', anywhere: true, run: (b) => b.tasks.show() },
  { id: 'go.explain', name: 'Explain the selected node', group: 'Go', also: 'help documentation learn', keys: ['F1'], typing: true, anywhere: true, run: (b) => b.learn.here() },
  { id: 'go.learn', name: 'Learning Center', group: 'Go', also: 'help documentation guides examples tutorial algorithms learn', keys: ['Alt+4'], anywhere: true, ready: (b) => !b.learn.center, run: (b) => ((b.elsewhere = null), b.learn.enter()) },
  { id: 'go.workflow', name: 'Return to the workflow', group: 'Go', keys: ['Alt+1'], anywhere: true, ready: (b) => !atWork(b), run: (b) => leaveAll(b) },
  { id: 'go.datasets', name: 'Datasets', group: 'Go', also: 'studio annotate evaluate train optimize', keys: ['Alt+2'], anywhere: true, ready: (b) => !b.data.open || b.learn.center, run: (b) => (leaveAll(b), b.data.enter()) },
  { id: 'go.calibrate', name: 'Calibration', group: 'Go', also: 'studio camera', keys: ['Alt+3'], anywhere: true, ready: (b) => !b.studio.open || b.learn.center, run: (b) => (leaveAll(b), b.studio.enter()) },
];
for (const command of builtin) commands.register(command.id, command);

/** The subjects of the panel are commands too, the first nine with a key. */
function views(): Command[] {
  return sideViews().map((view, i) => ({
    id: `view.side.${view.id}`,
    name: view.name,
    group: 'View',
    also: 'panel',
    typing: true,
    ...(i < 9 ? { keys: [`Ctrl+${i + 1}`] } : {}),
    run: (b) => b.shell.show(view.id),
  }));
}

/** Each arrangement by its name. */
const arrangements = (own: readonly string[]): Command[] =>
  [...GIVEN.map((g) => g.name), ...own].map((name) => ({ id: `view.arrangement.${name}`, name: `Arrangement: ${name}`, group: 'View', also: 'layout window panels', run: (b) => b.shell.arrangements.take(name) }));

export const allCommands = (bench?: Workbench): Command[] => [...commands.entries().map(([, command]) => command), ...views(), ...arrangements(bench?.shell.arrangements.names ?? [])];

/** Whether it can be done now. */
export const can = (bench: Workbench, command: Command): boolean => (command.anywhere === true || atWork(bench)) && (command.ready?.(bench) ?? true);

export function command(id: string): Command {
  const found = commands.get(id);
  if (!found) throw new Error(`no command ${id}`);
  return found;
}

const isTextField = (target: EventTarget | null) => target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement || (target instanceof HTMLElement && target.isContentEditable);

/** The command a key means here, if one does. Inside a text field undo, copy and paste are the field's. */
export function heard(bench: Workbench, event: KeyboardEvent): Command | null {
  const keys = keysOf(event);
  const found = allCommands(bench).find((command) => bench.shell.keys.of(command).includes(keys));
  if (!found || (!found.typing && isTextField(event.target))) return null;
  return can(bench, found) ? found : null;
}

/** As it stands in a menu: `Ctrl ⇧ S`. */
export const shownKeys = (shell: ShellModel, command: Command): string => shown(shell.keys.of(command)[0] ?? '');

/** What a button does, with the keys that do the same: `Run the workflow (F5)`. */
export const withKeys = (shell: ShellModel, id: string, says: string): string => {
  const keys = shell.keys.of(command(id))[0];
  return keys ? `${says} (${keys})` : says;
};
