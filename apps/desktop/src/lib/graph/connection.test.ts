import { afterEach, describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { beginConnection, connection, endConnection, mayConnect, portFeedback, setCandidates } from './connection.svelte';

afterEach(endConnection);

describe('connection feedback', () => {
  it('is idle without a drag and until the backend has answered', () => {
    expect(portFeedback('a', 'in', 'input')).toBe('idle');
    beginConnection('src', 'out', 'output');
    expect(portFeedback('src', 'out', 'output')).toBe('origin');
    expect(portFeedback('a', 'in', 'input')).toBe('idle');
    // Nothing is ruled out before the answer is known.
    expect(mayConnect('a', 'in')).toBe(true);
  });

  it('marks exactly the ports the backend lists as candidates', () => {
    beginConnection('src', 'out', 'output');
    setCandidates('src', 'out', [{ node: 'a', port: 'in' }]);
    expect(portFeedback('a', 'in', 'input')).toBe('candidate');
    expect(portFeedback('a', 'other', 'input')).toBe('incompatible');
    // Another output can never be the end of a drag that started at an output,
    // even if it shares a name with a candidate input.
    expect(portFeedback('a', 'in', 'output')).toBe('incompatible');
    expect(mayConnect('a', 'in')).toBe(true);
    expect(mayConnect('a', 'other')).toBe(false);
    endConnection();
    expect(portFeedback('a', 'other', 'input')).toBe('idle');
  });

  it('ignores an answer that arrives for an earlier drag', () => {
    beginConnection('src', 'out', 'output');
    endConnection();
    beginConnection('b', 'value', 'input');
    setCandidates('src', 'out', [{ node: 'a', port: 'in' }]);
    expect(connection.pending?.candidates).toBeNull();
  });

  it('asks the backend through the model and survives a failure', async () => {
    const backend = new FakeBackend();
    const model = new AppModel(backend);
    await model.init();
    backend.candidates = [{ node: 'count', port: 'image' }];
    await model.beginConnection('threshold', 'image', 'output');
    expect(backend.callsTo('connectionCandidates')).toEqual([[null, 'threshold', 'image', 'output']]);
    expect(portFeedback('count', 'image', 'input')).toBe('candidate');
    expect(portFeedback('gray', 'image', 'input')).toBe('incompatible');
    model.endConnection();

    backend.failures.set('connectionCandidates', new Error('offline'));
    await model.beginConnection('threshold', 'image', 'output');
    expect(mayConnect('gray', 'image')).toBe(true);
    expect(model.error).toBeNull();
  });
});
