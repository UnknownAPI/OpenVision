import { beforeEach, describe, expect, it } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { flushSync } from 'svelte';
import { settle } from './kept';
import { ShellModel } from './shell.svelte';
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
