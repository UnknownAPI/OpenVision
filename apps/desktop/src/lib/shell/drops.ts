// What happens to something put on a place of the window other than the graph
// and the properties: a picture on a viewer, on Run or Debug or on an input of
// the workflow, a result on a viewer or on what is watched. Each place says it
// before the hand lets go. The button or the menu that does the same without
// dragging is named in docs/ux/interactions.md.
import type { InterfaceId } from '$lib/bindings/InterfaceId';
import type { Place } from '$lib/graph/carry.svelte';
import { asking, possible } from '$lib/graph/forms.svelte';
import type { Item } from '$lib/graph/item';
import type { AppModel } from '$lib/state/app.svelte';
import type { DataModel } from '$lib/state/data.svelte';
import { valueKey } from '$lib/viewer/overlays';
import { look } from './sample';

const ran = (model: AppModel, item: Item, how: 'run' | 'debug') => look(model.bench, item.picture!, how, model);
/** An image the last run of this workflow made. */
const shownBy = (model: AppModel, item: Item) => (item.value?.model === model && item.value.image && item.value.path !== null ? { node: item.value.path, port: item.value.port } : null);

export const runPlace = (model: AppModel, how: 'run' | 'debug'): Place => ({
  does: (item) => (item.picture && model.doc ? `${how === 'run' ? 'Run' : 'Debug'} with ${item.picture.called}` : null),
  take: (item) => ran(model, item, how),
});

/** On the right half of the viewer an image is put beside the one that is there. */
export const viewerPlace = (model: AppModel, pane: 'primary' | 'compare'): Place => ({
  does: (item, at) => {
    if (shownBy(model, item)) return pane === 'compare' || at.x > 0.5 ? `Show ${item.name} beside the other` : `Show ${item.name}`;
    return pane === 'primary' ? runPlace(model, 'run').does(item, at) : null;
  },
  take: async (item, at) => {
    const image = shownBy(model, item);
    if (!image) return ran(model, item, 'run');
    if (pane === 'compare' || at.x > 0.5) {
      model.compareKey = valueKey(image.node, image.port);
      model.comparing = true;
    } else {
      model.pinSelection = null;
      model.showImage(image);
    }
    return true;
  },
});

/** The debugger takes a picture to debug with, and a result to watch. */
export const debugPlace = (model: AppModel): Place => ({
  does: (item, at) => (item.value?.model === model ? `Compute ${item.name} at every pause` : runPlace(model, 'debug').does(item, at)),
  take: (item) => (item.value ? model.debug.watch(`$${item.value.node}.${item.value.port}`) : ran(model, item, 'debug')),
});

export const inputPlace = (model: AppModel, id: InterfaceId): Place => ({
  does: (item) => (item.picture ? `Run with ${item.picture.called} as ${id} from now on` : null),
  take: (item) => look(model.bench, item.picture!, 'set', model, id),
});

/** Over the way back to the workflow: it opens under the hand. Let go there: in the workflow the study used. */
export const workflowPlace = (model: AppModel): Place => ({
  does: (item) => (item.picture ? `Run with ${item.picture.called}. Stay here a moment to choose the place` : item.form ? 'Stay here a moment to choose the property' : null),
  take: (item) => (item.picture ? look(model.bench, item.picture, 'run') : Promise.resolve(false)),
  opens: () => {
    model.studio.leave();
    model.data.leave();
  },
});

/** Over the way to the datasets: what is annotated there opens under the hand. */
export const datasetPlace = (model: AppModel): Place => ({
  does: (item) => (item.form && model.data.draft && model.data.annotate.sample ? 'Stay here a moment to annotate with it' : null),
  take: () => Promise.resolve(false),
  opens: () => {
    model.studio.leave();
    model.data.tab = 'annotate';
    void model.data.enter();
  },
});

/**
 * A shape on the sample that is annotated becomes a proposal, which a person
 * confirms like any other. Whether its positions mean anything there is the
 * service's answer (`carry`); what is not known, the person says.
 */
export const samplePlace = (data: DataModel): Pick<Place, 'does' | 'take'> => {
  const value = ({ form }: Item) => {
    const { annotate } = data;
    if (!form || annotate.locked || annotate.id === null || annotate.cls === null) return null;
    return annotate.typesOf(annotate.definition).map((type) => form.as(type.id)).find((v) => v !== null) ?? null;
  };
  return {
    does: (item) => {
      const [found, { form }, { annotate }] = [value(item), item, data];
      if (!found || !form) return null;
      const known = form.on(JSON.stringify([data.path, annotate.id, annotate.role, found.type]), annotate.shown?.image.source, (assume) => annotate.carried(found, form, assume, false).then((c) => c.carry));
      if (!possible(known)) return null;
      const what = `Propose ${item.name} as ${data.className(annotate.cls!)}, from ${form.from}`;
      if (known?.shape === null) return `${what}. It is another picture: you are asked how it belongs here`;
      return known?.moved ? `${what}, at the same place of the part` : what;
    },
    take: async (item) => {
      const [found, { form }, { annotate }] = [value(item), item, data];
      if (!found || !form) return false;
      const settled = await asking.settle(item, `sample ${annotate.id}`, (assume) => annotate.carried(found, form, assume, false).then((c) => c.carry));
      return settled !== null && annotate.propose(found, form, settled.assume);
    },
  };
};

/** A tab of another workflow. */
export const tabPlace = (model: AppModel): Place => ({
  does: (item) => (item.picture && model.doc ? `Run with ${item.picture.called} there` : null),
  take: (item) => {
    model.bench.show(model);
    return ran(model, item, 'run');
  },
  opens: () => model.bench.show(model),
});
