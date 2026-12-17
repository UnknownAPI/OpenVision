// The subjects of the panel on the left, in groups. One more is one more entry:
// a contribution to the area `left` stands beside the built-in ones.
import type { Component } from 'svelte';
import ArrowDownToLine from '@lucide/svelte/icons/arrow-down-to-line';
import ArrowUpFromLine from '@lucide/svelte/icons/arrow-up-from-line';
import Blocks from '@lucide/svelte/icons/blocks';
import Variable from '@lucide/svelte/icons/variable';
import FolderTree from '@lucide/svelte/icons/folder-tree';
import GitBranch from '@lucide/svelte/icons/git-branch';
import GraduationCap from '@lucide/svelte/icons/graduation-cap';
import Puzzle from '@lucide/svelte/icons/puzzle';
import Workflow from '@lucide/svelte/icons/workflow';
import { panels } from '$lib/extensibility/registry';
import VersionsView from '$lib/versions/VersionsView.svelte';
import LearnView from '$lib/learn/LearnView.svelte';
import NodeLibrary from '$lib/panels/NodeLibrary.svelte';
import ExtensionsView from '$lib/panels/ExtensionsView.svelte';
import InputsView from '$lib/panels/InputsView.svelte';
import OutputsView from '$lib/panels/OutputsView.svelte';
import VariablesView from '$lib/panels/VariablesView.svelte';
import WorkflowPanel from '$lib/panels/WorkflowPanel.svelte';
import ProjectExplorer from './ProjectExplorer.svelte';
import type { AppModel } from '$lib/state/app.svelte';

export interface View {
  id: string;
  name: string;
  icon: Component<{ size?: number; strokeWidth?: number }>;
  component: Component<{ model: AppModel }>;
  /** It belongs to the window and stays as it is when another document is shown. */
  shared?: boolean;
  /** Where it stands among the others. */
  group: string;
  /** What one does there, in one line. */
  hint?: string;
  /** How many there are of what it lists, for the document shown. */
  count?: (model: AppModel) => number | null;
}

const declared = (what: 'inputs' | 'outputs' | 'variables') => (model: AppModel) => {
  const of = model.current?.[what];
  return of ? Object.keys(of).length : null;
};

export function sideViews(): View[] {
  return [
    { id: 'workflow', name: 'Overview', icon: Workflow, component: WorkflowPanel, group: 'This workflow', hint: 'Name, description, nodes and changes' },
    { id: 'inputs', name: 'Inputs', icon: ArrowDownToLine, component: InputsView, group: 'This workflow', hint: 'What it is given when it runs', count: declared('inputs') },
    { id: 'variables', name: 'Variables', icon: Variable, component: VariablesView, group: 'This workflow', hint: 'Values several properties share', count: declared('variables') },
    { id: 'outputs', name: 'Outputs', icon: ArrowUpFromLine, component: OutputsView, group: 'This workflow', hint: 'What it gives back', count: declared('outputs') },
    { id: 'nodes', name: 'Node library', icon: Blocks, component: NodeLibrary, shared: true, group: 'Build', hint: 'Every node of this installation, to place' },
    { id: 'project', name: 'Project files', icon: FolderTree, component: ProjectExplorer, shared: true, group: 'Project', hint: 'Workflows, datasets, models and images of the folder' },
    { id: 'versions', name: 'Versions', icon: GitBranch, component: VersionsView, shared: true, group: 'Project', hint: 'Changes, commits and comparison by meaning' },
    { id: 'learn', name: 'Help', icon: GraduationCap, component: LearnView, shared: true, group: 'Help', hint: 'The chosen node explained, guides and problems' },
    { id: 'extensions', name: 'Extensions', icon: Puzzle, component: ExtensionsView, shared: true, group: 'Build', hint: 'What is installed: versions, licences, optional capabilities', count: (model) => model.catalog?.extensions.length ?? null },
    ...panels
      .entries()
      .filter(([, panel]) => panel.area === 'left')
      .map(([id, panel]): View => ({ id, name: panel.title, icon: panel.icon ?? Puzzle, component: panel.component as View['component'], group: 'Extensions' })),
  ];
}

/** As many of `kept` as fit into `room`; the one shown always stands there, in the last place when it has none of its own. */
export function rowOf(kept: readonly string[], side: string, room: number): string[] {
  const row = kept.slice(0, Math.max(1, room));
  return row.includes(side) ? row : [...row.slice(0, Math.max(0, room - 1)), side];
}
