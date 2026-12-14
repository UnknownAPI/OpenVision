import { beforeEach, describe, expect, it } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { flushSync } from 'svelte';
import { settle } from './kept';
import { ShellModel } from './shell.svelte';
import { fireEvent, render, screen } from '@testing-library/svelte';
import ArrangementList from './ArrangementList.svelte';
import { allCommands } from './commands';
import { rowOf } from './views';

beforeEach(() => localStorage.clear());

describe('the subjects of the panel', () => {
  it('stand in their order, as many as there is room for', () => {
    expect(rowOf(['a', 'b', 'c'], 'b', 3)).toEqual(['a', 'b', 'c']);
    expect(rowOf(['a', 'b', 'c'], 'a', 2)).toEqual(['a', 'b']);
  });

  it('always have the one that is shown, kept or not', () => {
    expect(rowOf(['a', 'b', 'c'], 'z', 3)).toEqual(['a', 'b', 'z']);
    expect(rowOf(['a', 'b', 'c'], 'c', 1)).toEqual(['c']);
    expect(rowOf([], 'a', 0)).toEqual(['a']);
  });

  it('come back as they were left', () => {
    const shell = new ShellModel();
    shell.show('nodes');
    shell.hideSide();
    expect(shell.side).toBeNull();
    shell.callSide();
    expect(shell.side).toBe('nodes');
  });

  it('keep what stands in the row for the next window, and bear with a broken store', () => {
    const shell = new ShellModel();
    shell.keep('nodes');
    shell.sideWidth = 301;
    flushSync();
    settle();
    const next = new ShellModel();
    expect([next.kept, next.sideWidth]).toEqual([['workflow', 'project'], 301]);
    // One part that is not what it should be is as if it had not been kept.
    const kept = JSON.parse(localStorage.getItem('openvision.window')!);
    localStorage.setItem('openvision.window', JSON.stringify({ ...kept, value: { ...kept.value, sideWidth: 'wide', lastSide: 7 } }));
    const part = new ShellModel();
    expect([part.kept, part.sideWidth, part.lastSide]).toEqual([['workflow', 'project'], 264, 'workflow']);
    localStorage.setItem('openvision.window', '{"not": "whole"');
    expect(new ShellModel().kept).toEqual(['workflow', 'nodes', 'project']);
  });
});

describe('the window', () => {
  it('opens the panel below when one is led there, not after every run', async () => {
    const model = new AppModel(new FakeBackend());
    await model.init();
    model.bottomTab = 'results';
    expect(model.shell.lower).toBe(false);
    model.bottomTab = 'problems';
    expect(model.shell.lower).toBe(true);
  });

  it('brings the picture back for a region that is edited in it', async () => {
    const model = new AppModel(new FakeBackend());
    await model.init();
    model.shell.viewer = false;
    model.editInImage('load', 'path', { name: 'core.rectangle' } as never);
    expect(model.shell.viewer).toBe(true);
  });
});

describe('arrangements of the window', () => {
  it('are kept under a name for the next window, and taken with the way back', () => {
    const shell = new ShellModel();
    shell.show('project');
    shell.viewer = false;
    shell.sideWidth = 320;
    expect(shell.arrangements.save('  Mine ')).toBe(true);
    const next = new ShellModel();
    expect(next.arrangements.names).toEqual(['Mine']);
    expect(next.arrangements.take('Looking')).toBe(true);
    expect([next.side, next.viewer]).toEqual([null, true]);
    next.arrangements.take('Mine');
    expect([next.side, next.viewer, next.sideWidth]).toEqual(['project', false, 320]);
    next.arrangements.back();
    expect([next.side, next.viewer]).toEqual([null, true]);
    expect(next.arrangements.take('No such')).toBe(false);
  });

  it('do not replace another by a new name, nor one that is always there', () => {
    const { arrangements } = new ShellModel();
    arrangements.save('A');
    arrangements.save('B');
    expect(arrangements.rename('A', 'B')).toBe(false);
    expect(arrangements.save('usual')).toBe(false);
    expect(arrangements.rename('A', 'C')).toBe(true);
    arrangements.remove('B');
    expect(arrangements.names).toEqual(['C']);
  });

  it('are all in the list, where each can be taken by its name', async () => {
    const model = new AppModel(new FakeBackend());
    await model.init();
    const { shell } = model.bench;
    render(ArrangementList, { shell });
    await fireEvent.click(screen.getByTestId('arrangement-Only the graph'));
    expect([shell.side, shell.inspector, shell.viewer]).toEqual([null, false, false]);
    await fireEvent.input(screen.getByTestId('arrangement-name'), { target: { value: 'Quiet' } });
    await fireEvent.click(screen.getByTestId('arrangement-save'));
    expect(await screen.findByTestId('arrangement-Quiet')).toBeTruthy();
    expect(allCommands(model.bench).map((c) => c.name)).toContain('Arrangement: Quiet');
  });
});

it('how much room there is around things is kept for the next window', () => {
  const shell = new ShellModel();
  expect(shell.density).toBe('compact');
  shell.density = 'comfortable';
  flushSync();
  settle();
  expect(new ShellModel().density).toBe('comfortable');
});
