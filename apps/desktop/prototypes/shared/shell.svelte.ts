// What all concepts share: the open things, the command list, work in the
// background. What differs between them is where these are and how one moves.
import { graph } from './graph.svelte';
import { things, type Thing } from './project';
import { runs, samples } from './runs.svelte';
import { view } from './view.svelte';

export interface Task { id: number; name: string; part: number; of: number; state: 'working' | 'stopping' | 'stopped' | 'done'; leads: string }
export interface Command { id: string; name: string; group: string; keys?: string; run: () => void }

class Shell {
  tabs = $state<string[]>(['inspection', 'picture']);
  tab = $state('inspection');
  palette = $state(false);
  tasks = $state<Task[]>([{ id: 1, name: 'Study: Outcomes on Parts', part: samples.length, of: samples.length, state: 'done', leads: 'study' }]);
  tasksOpen = $state(false);
  extra = $state.raw<Command[]>([]);
  theme = $state<'light' | 'dark'>('dark');
  #timer: ReturnType<typeof setInterval> | undefined;

  thing = (id: string): Thing => things.find((t) => t.id === id) ?? { id: 'picture', kind: 'picture', name: `Picture: ${runs.sample.replaceAll('_', ' ')}`, says: '' };
  open = (id: string) => { if (!this.tabs.includes(id)) this.tabs = [...this.tabs, id]; this.tab = id; };
  close = (id: string) => {
    const at = this.tabs.indexOf(id);
    this.tabs = this.tabs.filter((t) => t !== id);
    if (this.tab === id) this.tab = this.tabs[Math.max(0, at - 1)] ?? '';
  };
  move(id: string, before: string | null) {
    const rest = this.tabs.filter((t) => t !== id);
    const at = before === null ? rest.length : rest.indexOf(before);
    this.tabs = [...rest.slice(0, at), id, ...rest.slice(at)];
  }
  /** Work that takes its time; here a clock, in the application `ov_tasks`. */
  start = () => {
    const id = Date.now();
    this.tasks = [{ id, name: 'Study: Outcomes on Parts', part: 0, of: 400, state: 'working', leads: 'study' }, ...this.tasks];
    clearInterval(this.#timer);
    this.#timer = setInterval(() => {
      this.tasks = this.tasks.map((t) => (t.id !== id || t.state !== 'working' ? t : t.part + 3 >= t.of ? { ...t, part: t.of, state: 'done' } : { ...t, part: t.part + 3 }));
      if (this.tasks.find((t) => t.id === id)?.state !== 'working') clearInterval(this.#timer);
    }, 100);
  };
  /** Said at once; done when the step that cannot be interrupted has ended. */
  stop = (id: number) => {
    this.tasks = this.tasks.map((t) => (t.id === id ? { ...t, state: 'stopping' } : t));
    setTimeout(() => (this.tasks = this.tasks.map((t) => (t.id === id ? { ...t, state: 'stopped' } : t))), 1400);
  };
  commands = $derived<Command[]>([
    { id: 'run', name: 'Run the workflow', group: 'Workflow', keys: 'F5', run: () => { this.open('inspection'); } },
    { id: 'study', name: 'Run the study on all pictures', group: 'Workflow', run: this.start },
    { id: 'undo', name: 'Undo', group: 'Edit', keys: 'Ctrl Z', run: graph.undo },
    { id: 'redo', name: 'Redo', group: 'Edit', keys: 'Ctrl Y', run: graph.redo },
    { id: 'fit', name: 'Show the whole graph', group: 'View', keys: '0', run: view.all },
    { id: 'theme', name: this.theme === 'dark' ? 'Light theme' : 'Dark theme', group: 'View', run: () => (this.theme = this.theme === 'dark' ? 'light' : 'dark') },
    ...this.extra,
    ...things.map((t) => ({ id: `open-${t.id}`, name: t.name, group: t.kind.replace(/^./, (c) => c.toUpperCase()), run: () => this.open(t.id) })),
    ...samples.map((s) => ({ id: `sample-${s}`, name: s.replaceAll('_', ' ').replace(/^./, (c) => c.toUpperCase()), group: 'Picture', run: () => void runs.show(s) })),
    ...graph.nodes.map((n) => ({ id: `node-${n.id}`, name: graph.title(n), group: 'Node', run: () => { this.open('inspection'); setTimeout(() => view.show(n.id), 30); } })),
  ]);
}
export const shell = new Shell();
