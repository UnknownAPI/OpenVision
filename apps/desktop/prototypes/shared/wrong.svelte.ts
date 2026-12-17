// What is wrong, in one list: what keeps the workflow from running, and what
// the last run decided against this picture.
import { graph, needed } from './graph.svelte';
import { runs } from './runs.svelte';
import { shell } from './shell.svelte';
import { view } from './view.svelte';
export interface Problem { id: string; kind: 'stops' | 'decides'; says: string; where: string; node: string }
const DECIDES: [string, string, string][] = [['hole_ok', 'The hole is not within its tolerance', 'hole'], ['height_ok', 'The height is not within its tolerance', 'plate_height'], ['slot_ok', 'The slot is not within its tolerance', 'slot'], ['bead_ok', 'The bead is too narrow, too wide or interrupted', 'bead'], ['screws_ok', 'A screw is missing or not sure', 'screws'], ['scratch_free', 'There is a scratch', 'surface'], ['clean', 'There is a stain', 'surface'], ['check_digit_ok', 'The check digit of the code is wrong', 'check_digit']];
class Problems {
  list = $derived.by((): Problem[] => {
    const open = graph.nodes.flatMap((n) => n.def.inputs.filter((p) => needed(p) && !n.inputs[p.id]).map((p) => ({ id: `${n.id}.${p.id}`, kind: 'stops' as const, says: `${p.display_name} is not connected`, where: graph.title(n), node: n.id })));
    const o = runs.current.outputs;
    if (!o.found) return [...open, { id: 'found', kind: 'decides', says: 'The part was not found, so nothing was measured', where: 'Find', node: 'find' }];
    return [...open, ...DECIDES.filter(([k]) => o[k] === false).map(([k, says, node]) => ({ id: k, kind: 'decides' as const, says: k === 'check_digit_ok' && !o.codes.length ? 'The code could not be read' : says, where: graph.title(graph.node(node) ?? graph.nodes[0]!), node }))];
  });
  stops = $derived(this.list.filter((p) => p.kind === 'stops').length);
  show = (p: Problem) => { shell.open('inspection'); setTimeout(() => view.show(p.node), 30); };
}
export const problems = new Problems();
