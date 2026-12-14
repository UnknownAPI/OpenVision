// What the service does with the commands that arrange, rename and declare
// inputs and outputs, as far as components can see it. The real one is proven
// in crates/ov-session/tests/interface.rs.
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { InterfaceSection } from '$lib/bindings/InterfaceSection';

const declared = (sections: InterfaceSection[] | undefined, ids: string[]): InterfaceSection[] => {
  const named = new Set((sections ?? []).flatMap((s) => s.members));
  const rest = ids.filter((id) => !named.has(id)).sort();
  const plain = (sections ?? []).find((s) => !s.title)?.members ?? [];
  return [{ members: [...plain, ...rest] }, ...(sections ?? []).filter((s) => s.title)].filter((s) => s.members.length > 0);
};

export function editInterface(doc: DocumentState, command: EditCommand): void {
  const { workflow } = doc;
  if (command.op === 'set_workflow_input') workflow.inputs[command.id] = command.input;
  if (command.op === 'set_workflow_output') workflow.outputs[command.id] = command.output;
  if (command.op === 'remove_workflow_input') delete workflow.inputs[command.id];
  if (command.op === 'remove_workflow_output') delete workflow.outputs[command.id];
  if (command.op === 'arrange_interface') workflow.interface = command.interface;
  if (command.op === 'rename_workflow_input' || command.op === 'rename_workflow_output') {
    const side = command.op === 'rename_workflow_input' ? ('inputs' as const) : ('outputs' as const);
    const of = workflow[side] as Record<string, unknown>;
    of[command.to] = of[command.id];
    delete of[command.id];
    for (const s of workflow.interface?.[side] ?? []) s.members = s.members.map((m) => (m === command.id ? command.to : m));
  }
  const known = (sections: InterfaceSection[] | undefined, of: object) => (sections ?? []).map((s) => ({ ...s, members: s.members.filter((id) => id in of) }));
  doc.interface = {
    inputs: declared(known(workflow.interface?.inputs, workflow.inputs), Object.keys(workflow.inputs)),
    outputs: declared(known(workflow.interface?.outputs, workflow.outputs), Object.keys(workflow.outputs)),
  };
}

/** A workflow with as many inputs and outputs as a real one has. */
export function manyInputs(doc: DocumentState): void {
  const number = (description: string, value: number) => ({ type: 'core.float', description, default: value });
  Object.assign(doc.workflow.inputs, {
    part_width: number('Nominal width of the part, in millimetres.', 42.5),
    part_height: number('Nominal height of the part, in millimetres.', 18),
    width_tolerance: number('Largest accepted deviation of the width, in millimetres.', 0.05),
    height_tolerance: number('Largest accepted deviation of the height, in millimetres.', 0.1),
    recipe: { type: 'core.string', description: 'Name of the recipe in the report.' },
    edge_smoothing: number('Standard deviation of the smoothing along the edge, in pixels.', 1.2),
    minimum_contrast: number('Weakest edge that counts, in gray levels.', 24),
  });
  doc.workflow.interface = {
    inputs: [{ members: ['image_path', 'recipe', 'part_width', 'part_height'] }, { title: 'Limits', members: ['width_tolerance', 'height_tolerance', 'max_ratio'] }, { title: 'Edge detection', advanced: true, members: ['threshold', 'minimum_contrast', 'edge_smoothing'] }],
  };
  editInterface(doc, { op: 'arrange_interface', interface: doc.workflow.interface });
}
