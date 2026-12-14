// The subjects of the panel on the left. One more is one more entry: a
// contribution to the area `left` stands beside the built-in ones.
import type { Component } from 'svelte';
import Blocks from '@lucide/svelte/icons/blocks';
import FolderTree from '@lucide/svelte/icons/folder-tree';
import GitBranch from '@lucide/svelte/icons/git-branch';
import GraduationCap from '@lucide/svelte/icons/graduation-cap';
import Puzzle from '@lucide/svelte/icons/puzzle';
import Workflow from '@lucide/svelte/icons/workflow';
import { panels } from '$lib/extensibility/registry';
import VersionsView from '$lib/versions/VersionsView.svelte';
import LearnView from '$lib/learn/LearnView.svelte';
import NodeLibrary from '$lib/panels/NodeLibrary.svelte';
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
}

export function sideViews(): View[] {
  return [
    { id: 'workflow', name: 'Workflow', icon: Workflow, component: WorkflowPanel },
    { id: 'nodes', name: 'Nodes', icon: Blocks, component: NodeLibrary, shared: true },
    { id: 'project', name: 'Project', icon: FolderTree, component: ProjectExplorer, shared: true },
    { id: 'versions', name: 'Versions', icon: GitBranch, component: VersionsView, shared: true },
    { id: 'learn', name: 'Learn', icon: GraduationCap, component: LearnView, shared: true },
    ...panels
      .entries()
      .filter(([, panel]) => panel.area === 'left')
      .map(([id, panel]): View => ({ id, name: panel.title, icon: panel.icon ?? Puzzle, component: panel.component as View['component'] })),
  ];
}

/** As many of `kept` as fit into `room`; the one shown always stands there, in the last place when it has none of its own. */
export function rowOf(kept: readonly string[], side: string, room: number): string[] {
  const row = kept.slice(0, Math.max(1, room));
  return row.includes(side) ? row : [...row.slice(0, Math.max(0, room - 1)), side];
}
