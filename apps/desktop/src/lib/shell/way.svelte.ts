// Where one was: back and forth through workflows, their subgraphs, nodes one
// was led to, and the studios. A place is what was seen, not what was done:
// going back changes no document.
import type { NodeId } from '$lib/bindings/NodeId';
import type { RunStep } from '$lib/graph/trace';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { AppModel } from '$lib/state/app.svelte';
import type { DataPlace } from '$lib/state/data.svelte';
import type { LearnStand } from '$lib/learn/learn.svelte';
import type { Workbench } from './workbench.svelte';

interface Stand {
  model: AppModel;
  epoch: number;
  scope: SubgraphId[];
  run: RunStep[];
  selection: NodeId[];
  seen: AppModel['seen'];
  studio: 'data' | 'calibration' | null;
  data: DataPlace | null;
  /** The Learning Center, when it was shown. */
  learn: LearnStand | null;
}
const MOST = 60;

export class Way {
  #bench: Workbench;
  back = $state.raw<Stand[]>([]);
  forth = $state.raw<Stand[]>([]);
  #told = false;

  constructor(bench: Workbench) {
    this.#bench = bench;
  }

  #here(): Stand {
    const { active: model, studio, data } = this.#bench;
    return { model, epoch: model.documentEpoch, scope: model.scopePath, run: model.shownRun, selection: model.selection, seen: model.seen, studio: data.open ? 'data' : studio.open ? 'calibration' : null, data: data.open ? data.place() : null, learn: this.#bench.learn.stand() };
  }

  /** Called before something else is shown. One way through several steps is one. */
  leaving(): void {
    if (this.#told) return;
    this.#told = true;
    queueMicrotask(() => (this.#told = false));
    this.back = [...this.back, this.#here()].slice(-MOST);
    this.forth = [];
  }

  #there = (stand: Stand) => this.#bench.documents.includes(stand.model) && stand.model.documentEpoch === stand.epoch;
  get canBack(): boolean {
    return this.back.some(this.#there);
  }
  get canForth(): boolean {
    return this.forth.some(this.#there);
  }

  go(by: -1 | 1): void {
    const from = by < 0 ? this.back : this.forth;
    const index = from.map(this.#there).lastIndexOf(true);
    if (index < 0) return;
    const stand = from[index]!;
    const here = this.#here();
    if (by < 0) [this.back, this.forth] = [from.slice(0, index), [...this.forth, here]];
    else [this.forth, this.back] = [from.slice(0, index), [...this.back, here]];
    this.#told = true;
    queueMicrotask(() => (this.#told = false));
    const bench = this.#bench;
    bench.show(stand.model);
    if (stand.studio === 'data') void bench.data.enter().then(() => stand.data && bench.data.stand(stand.data));
    if (stand.studio === 'calibration') bench.studio.enter();
    stand.model.stand(stand.scope, stand.run, stand.selection, stand.seen);
    bench.learn.restore(stand.learn);
  }
}
