// Back and forth through what was seen. It is never a change of a document.
import { expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { can, command } from './commands';

const tick = () => new Promise((done) => setTimeout(done, 0));

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  return { backend, model, bench: model.bench };
}

it('goes back to the node one came from, and forth again', async () => {
  const { backend, model, bench } = await ready();
  const [back, forth] = [command('go.back'), command('go.forth')];
  expect(can(bench, back)).toBe(false);
  model.focusNode('gray');
  await tick();
  model.focusNode('threshold');
  await tick();
  void back.run(bench);
  expect(model.selection).toEqual(['gray']);
  expect(can(bench, forth)).toBe(true);
  await tick();
  void forth.run(bench);
  expect(model.selection).toEqual(['threshold']);
  await tick();
  // Somewhere else from here: what was ahead is no way any more.
  void back.run(bench);
  await tick();
  model.focusNode('load');
  expect(can(bench, forth)).toBe(false);
  expect(backend.callsTo('applyEdit')).toEqual([]);
  expect(backend.callsTo('applyEdits')).toEqual([]);
});

it('several steps taken at once are one, and a document that is gone is passed over', async () => {
  const { model, bench } = await ready();
  model.revealNode(null, 'gray');
  expect(bench.way.back).toHaveLength(1);
  await tick();
  model.documentEpoch += 1; // another document in its place
  expect(bench.way.canBack).toBe(false);
  bench.way.go(-1);
  expect(model.selection).toEqual(['gray']);
});

it('the next problem is the next node something is wrong at', async () => {
  const { backend, model, bench } = await ready();
  backend.doc = fixtures.brokenDocument();
  await model.validate();
  const wrong = model.problems.map((p) => p.node);
  expect(wrong.length).toBeGreaterThan(1);
  expect(new Set(wrong).size).toBe(wrong.length);
  const next = command('go.problem');
  for (const node of [...wrong, wrong[0]]) {
    void next.run(bench);
    expect(model.selection).toEqual([node]);
  }
  void command('go.problem-before').run(bench);
  expect(model.selection).toEqual([wrong.at(-1)]);
});
