// The assistant from the person's side: it opens at the place of the
// properties, a question is answered as it streams with one line per tool
// step, a proposal shows its difference and changes the workflow only when
// accepted, an approval waits for the person, and the window refreshes the
// document after a change.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { proposalFixture } from '../../test/fake-assistant';
import { AppModel } from '$lib/state/app.svelte';
import { apply, itemsOf } from './assistant.svelte';

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  model.bench.project.folder = 'C:/project';
  model.id = 1;
  return { model, backend, assistant: backend.assistant };
}

const answer = (text: string) => text.split(' ').map((w, i) => ({ type: 'text_delta' as const, text: i ? ` ${w}` : w }));

describe('the assistant', () => {
  it('opens at the place of the properties from the command and closes again', async () => {
    const { model } = await ready();
    render(App, { model });
    await fireEvent.keyDown(window, { key: 'A', ctrlKey: true, shiftKey: true });
    const sheet = await screen.findByTestId('assistant');
    expect(sheet.closest('aside')?.getAttribute('aria-label')).toBe('Assistant');
    expect(screen.queryByLabelText('Properties')).toBeNull();
    await fireEvent.click(screen.getByTestId('assistant-close'));
    await waitFor(() => expect(screen.queryByTestId('assistant')).toBeNull());
  });

  it('answers with what it read and sends what the person has in front of them', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({
      events: [
        { type: 'tool_started', id: 'c1', tool: 'inspect_workflow', arguments: { view: 'node' } },
        { type: 'tool_finished', id: 'c1', tool: 'inspect_workflow', ok: true, evidence: 'read', summary: 'Read node threshold', revision: 3 },
        ...answer('It separates the part from the background.'),
      ],
      end: { end: 'answered' },
    });
    render(App, { model });
    model.select(['threshold']);
    await model.bench.assistant.show();
    await waitFor(() => expect(screen.getByTestId('assistant-reference').textContent).toBe('threshold'));
    const input = await screen.findByTestId('assistant-input');
    await fireEvent.input(input, { target: { value: 'What does this do?' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(screen.getByTestId('assistant-answer').textContent).toContain('It separates the part from the background.'));
    expect(screen.getByTestId('assistant-step').textContent).toContain('Read node threshold');
    // The card names the document as the tools know it and the selected node.
    const sent = assistant.calls.find((c) => c[0] === 'send')!;
    expect(sent[1]).toBe('What does this do?');
    expect(sent[2]).toMatchObject({ workflow: { document: 'd1' }, selection: ['threshold'] });
    // The call and its result only on request.
    expect(screen.queryByTestId('assistant-step-detail')).toBeNull();
    await fireEvent.click(screen.getByTestId('assistant-step').querySelector('button')!);
    expect(screen.getByTestId('assistant-step-detail')).toBeTruthy();
  });

  it('shows a proposal with its difference and changes the workflow only when it is accepted', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({ events: [{ type: 'proposal_made', proposal: proposalFixture() }, ...answer('Proposed.')], end: { end: 'answered' } });
    render(App, { model });
    await model.bench.assistant.ask('Make it stricter.');
    const card = await screen.findByTestId('assistant-proposal');
    expect(card.textContent).toContain('Raise the threshold to 140.');
    expect(screen.getByTestId('assistant-proposal-changes').textContent).toContain('threshold.level');
    expect(screen.getByTestId('assistant-proposal-check').textContent).toContain('would run');
    expect(assistant.calls.some((c) => c[0] === 'accept')).toBe(false);
    let refreshed = 0;
    const refresh = model.refresh.bind(model);
    model.refresh = () => ((refreshed += 1), refresh());
    await fireEvent.click(screen.getByTestId('assistant-accept'));
    await waitFor(() => expect(screen.getByTestId('assistant-proposal').dataset.status).toBe('accepted'));
    expect(assistant.calls.filter((c) => c[0] === 'accept')).toEqual([['accept', 'p1']]);
    expect(refreshed).toBeGreaterThan(0);
  });

  it('waits for the person before a consequential step and goes on when allowed', async () => {
    const { model, assistant } = await ready();
    const request = { id: 'a1', tool: 'save_workflow', arguments: {}, arguments_hash: 'h', revision: 3, expires: 0, status: 'pending' as const, reason: 'Writes the workflow file.' };
    assistant.turns.push({ events: [{ type: 'approval_requested', request }], end: { end: 'waiting_for_approval', id: 'a1' } });
    assistant.turns.push({ events: answer('Saved.'), end: { end: 'answered' } });
    render(App, { model });
    await model.bench.assistant.ask('Save it.');
    await fireEvent.click(await screen.findByTestId('assistant-allow'));
    await waitFor(() => expect(screen.getAllByTestId('assistant-answer').at(-1)?.textContent).toContain('Saved.'));
    expect(assistant.calls.filter((c) => c[0] === 'decide' || c[0] === 'proceed')).toEqual([['decide', 'a1', true], ['proceed']]);
    expect(screen.queryByTestId('assistant-approval')).toBeNull();
  });

  it('asks before anything is sent to a remote model', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({ events: [], end: { end: 'waiting_for_transfer_consent', kinds: ['workflow_structure', 'image'] } });
    render(App, { model });
    await model.bench.assistant.ask('Look at this.');
    const consent = await screen.findByTestId('assistant-consent');
    expect(consent.textContent).toContain('workflow structure, images');
    await fireEvent.click(screen.getByTestId('assistant-consent-allow'));
    await waitFor(() => expect(assistant.calls.some((c) => c[0] === 'proceed')).toBe(true));
    expect(assistant.calls.find((c) => c[0] === 'consent')).toEqual(['consent', ['workflow_structure', 'image']]);
  });

  it('refuses to start without a folder to work in', async () => {
    const { model, backend } = await ready();
    model.bench.project.folder = null;
    backend.doc = { ...backend.doc, path: null };
    await model.refresh();
    await model.bench.assistant.ask('Hello');
    expect(model.bench.assistant.error).toContain('folder');
  });
});

describe('the lines of a conversation', () => {
  it('joins streamed text, completes a step in place and keeps one card per proposal', () => {
    let items = apply([], [{ type: 'tool_started', id: 'c1', tool: 'run_workflow', arguments: {} }, ...answer('Ran')]);
    items = apply(items, [{ type: 'tool_finished', id: 'c1', tool: 'run_workflow', ok: false, evidence: 'failed', summary: 'The run failed', revision: null }, { type: 'text_delta', text: ' it.' }]);
    expect(items.map((i) => i.kind)).toEqual(['step', 'answer']);
    expect(items[0]).toMatchObject({ ok: false, summary: 'The run failed' });
    expect(items[1]).toMatchObject({ text: 'Ran it.' });
    const p = proposalFixture();
    const kept = itemsOf({
      conversation: { format: '', format_version: 1, id: 'c', title: '', created: 0, updated: 0, mode: 'suggest', provider: null, model: null, usage: {} as never, transfers: [], entries: [{ kind: 'proposal', id: 'p1', status: 'proposed' }, { kind: 'assistant', text: 'x' }, { kind: 'proposal', id: 'p1', status: 'accepted' }] },
      mode: 'suggest', proposals: [{ ...p, status: 'accepted' }], running: false, image_input: null, transfer: 'local', consented: [], spent: {} as never, limits: {} as never,
    });
    expect(kept.filter((i) => i.kind === 'proposal')).toHaveLength(1);
    expect(kept.at(-1)).toMatchObject({ kind: 'proposal' });
  });
});
