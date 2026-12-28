// The keys of the commands, as a person has changed them.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { allCommands, command, heard, shownKeys, withKeys } from './commands';
import KeyList from './KeyList.svelte';
import { Keys, shown, unfit } from './keys.svelte';
import type { Workbench } from './workbench.svelte';

const press = (key: string, more: KeyboardEventInit = {}) => new KeyboardEvent('keydown', { key, ...more });
let bench: Workbench;
beforeEach(async () => {
  localStorage.clear();
  const model = new AppModel(new FakeBackend());
  await model.init();
  bench = model.bench;
});

it('no two commands have the same keys to begin with, and all of them may have theirs', () => {
  const all = allCommands(bench);
  const keys = all.flatMap((c) => c.keys ?? []);
  expect(new Set(keys).size).toBe(keys.length);
  expect(all.flatMap((c) => (c.keys ?? []).map((k) => unfit(k, c.typing === true, c.end !== undefined))).filter(Boolean)).toEqual([]);
});

it('are heard, shown and kept as they were changed', () => {
  const { keys } = bench.shell;
  keys.set(command('run.run'), ['Ctrl+Enter'], allCommands(bench));
  expect(heard(bench, press('Enter', { ctrlKey: true }))?.id).toBe('run.run');
  expect(heard(bench, press('F5'))).toBeNull();
  expect(withKeys(bench.shell, 'run.run', 'Run the workflow')).toBe('Run the workflow (Ctrl+Enter)');
  expect(new Keys().of(command('run.run'))).toEqual(['Ctrl+Enter']);
  keys.usual(command('run.run'), allCommands(bench));
  expect([keys.any, shownKeys(bench.shell, command('run.run'))]).toEqual([false, 'F5']);
});

it('are never those of two commands', () => {
  const { keys } = bench.shell;
  const all = allCommands(bench);
  expect(keys.holder('Ctrl+P', all, command('run.run'))?.id).toBe('go.anything');
  keys.set(command('run.run'), ['Ctrl+P'], all);
  expect(keys.of(command('go.anything'))).toEqual(['Ctrl+K']);
  keys.usual(command('go.anything'), all);
  expect([keys.of(command('go.anything')), keys.of(command('run.run'))]).toEqual([['Ctrl+K', 'Ctrl+P'], []]);
});

it('a broken store is as if nothing had been changed', () => {
  localStorage.setItem('openvision.keys', JSON.stringify({ version: 1, value: { 'run.run': 'F6' } }));
  expect(new Keys().of(command('run.run'))).toEqual(['F5']);
});

it('say why some cannot be taken', () => {
  expect(unfit('R', true)).toContain('Ctrl');
  expect(unfit('R', false)).toContain('picture');
  expect(unfit('Shift+R', false)).toBeNull();
  // One that lasts as long as its key may have a letter, but none of the picture's.
  expect(unfit('R', false, true)).toBeNull();
  expect(unfit('M', false, true)).toContain('picture');
  expect(unfit('Escape', true)).not.toBeNull();
  expect(unfit('Ctrl++', true)).toBeNull();
  expect(shown('Ctrl+Shift++')).toBe('Ctrl ⇧ +');
});

describe('the list', () => {
  const row = (id: string) => screen.getByTestId(`keys-${id}`).querySelector<HTMLElement>('[data-command]')!;
  it('takes the keys that are pressed, from another command when a person says so', async () => {
    bench.shell.keyList = true;
    render(KeyList, { bench });
    await fireEvent.click(row('run.validate'));
    await fireEvent.keyDown(row('run.validate'), { key: 'Control', ctrlKey: true });
    expect(row('run.validate').textContent).toContain('Press the keys');
    await fireEvent.keyDown(row('run.validate'), { key: 'F5' });
    expect(screen.getByTestId('keys-answer').textContent).toContain('“Run”');
    expect(bench.shell.keys.any).toBe(false);
    await fireEvent.click(screen.getByTestId('keys-take'));
    expect(bench.shell.keys.of(command('run.validate'))).toEqual(['F5']);
    expect(bench.shell.keys.of(command('run.run'))).toEqual([]);
    await fireEvent.click(screen.getByTestId('keys-usual'));
    expect(bench.shell.keys.of(command('run.run'))).toEqual(['F5']);
  });

  it('Escape gives up one, then closes', async () => {
    bench.shell.keyList = true;
    render(KeyList, { bench });
    await fireEvent.click(row('file.save'));
    await fireEvent.keyDown(row('file.save'), { key: 'Escape' });
    expect([bench.shell.keyList, bench.shell.keys.any]).toEqual([true, false]);
    await fireEvent.keyDown(screen.getByTestId('keys-query'), { key: 'Escape' });
    expect(bench.shell.keyList).toBe(false);
  });

  it('finds a command by its keys', async () => {
    render(KeyList, { bench });
    await fireEvent.input(screen.getByTestId('keys-query'), { target: { value: 'ctrl ⇧ s' } });
    expect(screen.getAllByTestId(/^keys-(file|run|edit|view|go|debug|graph)\./)).toHaveLength(1);
  });
});
