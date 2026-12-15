// A picture looked at in a workflow: a sample of a dataset, one a study found
// something about, or a file. The service says what a run needs for it and
// what would not be as the study had it (`sample_inputs`); the values are those
// of the editor for runs, the workflow file does not change.
import type { InterfaceId } from '$lib/bindings/InterfaceId';
import type { Literal } from '$lib/bindings/Literal';
import type { SampleInputs } from '$lib/bindings/data/SampleInputs';
import type { Item } from '$lib/graph/item';
import type { AppModel } from '$lib/state/app.svelte';
import type { Workbench } from './workbench.svelte';

export interface Pictured {
  /** `plate003` or `plate003 of study e0001`. */
  called: string;
  /** Asked when it is put down. */
  inputs: () => Promise<SampleInputs>;
  /** The sample of the dataset beside the document. */
  sample?: string;
}

/** A sample of the dataset that is open in its studio. */
export function sampleItem(bench: Workbench, sample: { id: string; name: string }, study: { id: string; level: number } | null = null): Item {
  const { data } = bench;
  const version = data.version;
  return {
    kind: 'sample',
    id: sample.id,
    name: sample.name,
    definition: null,
    picture: {
      called: study ? `${sample.name} of study ${study.id}` : sample.name,
      inputs: () => data.ask({ op: 'sample_inputs', sample: sample.id, ...(study ? { study: study.id, level: study.level } : {}) }, version),
    },
  };
}

/** What is known of a file: that it is one. */
export const pictureOf = (file: string, name: string, sample?: string): Pictured => ({
  called: name,
  inputs: async () => ({ sample: name, name, file, inputs: {}, variables: {}, differs: [] }),
  ...(sample === undefined ? {} : { sample }),
});

const same = (a: string | null | undefined, b: string | null | undefined) => a != null && b != null && a.replaceAll('\\', '/').toLowerCase() === b.replaceAll('\\', '/').toLowerCase();

/**
 * Runs or debugs with the picture: in `here` with the picture alone, or
 * without `here` in the workflow of the study, as the study had it.
 */
export async function look(bench: Workbench, picture: Pictured, how: 'run' | 'debug' | 'set', here: AppModel | null = null, input: InterfaceId | null = null): Promise<boolean> {
  const asking = here ?? bench.active;
  let given: SampleInputs | null = null;
  const asked = await asking.attempt(async () => {
    given = await picture.inputs();
  });
  const inputs = given as SampleInputs | null;
  if (!asked || !inputs) return false;
  const model = here ?? (inputs.workflow ? await bench.open(inputs.workflow) : bench.active);
  if (!model?.doc) return false;
  bench.learn.exit();
  bench.studio.leave();
  bench.data.leave();
  if (model.running) {
    model.notice = 'A run is in progress. Stop it before running with another image.';
    return false;
  }
  // The values of a study are for its own workflow only.
  const own = same(inputs.workflow, model.doc.path) && input === null;
  const set: [InterfaceId, Literal][] = own ? (Object.entries(inputs.inputs) as [InterfaceId, Literal][]) : [];
  if (!own) {
    const to = input ?? model.datasets.target;
    if (to === null) {
      model.notice = 'This workflow has no image path input.';
      return false;
    }
    set.push([to, inputs.file]);
  }
  for (const [id, value] of set) await model.updateLayout({ op: 'set_run_input', id, value });
  if (own) for (const [id, value] of Object.entries(inputs.variables)) await model.updateLayout({ op: 'set_run_variable', id, value: value as Literal });
  model.datasets.selected = picture.sample ?? null;
  const differs = own ? [...inputs.differs, ...(model.doc.dirty ? ['The workflow has changes that are not saved'] : [])] : [];
  if (differs.length > 0) model.notice = `${picture.called}. Differs from the study: ${differs.join('. ')}.`;
  else if (picture.sample === undefined && how !== 'set') model.notice = `${how === 'run' ? 'Run' : 'Debugged'} with ${picture.called}.`;
  if (how === 'set' || !model.doc.valid) return true;
  // Without a pause anywhere it would be over before one sees it.
  if (how === 'debug') void model.debug.start(model.debug.breakpoints.length === 0);
  else void model.runWorkflow();
  return true;
}
