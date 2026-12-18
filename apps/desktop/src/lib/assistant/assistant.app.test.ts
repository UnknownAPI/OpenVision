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
import { can, command } from '$lib/shell/commands';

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
        { type: 'tool_started', id: 'c1', tool: 'inspect_workflow', arguments: { document: 'd1', view: 'node', node: 'threshold' } },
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
    await waitFor(() => expect(screen.getByTestId('assistant-answer').textContent).toContain('It separates the part from the background.'), { timeout: 5000 });
    expect(screen.getByTestId('assistant-step').textContent).toContain('Read node threshold');
    // The card names the document as the tools know it and the selected node.
    const sent = assistant.calls.find((c) => c[0] === 'send')!;
    expect(sent[1]).toBe('What does this do?');
    expect(sent[2]).toMatchObject({ workflow: { document: 'd1' }, selection: ['threshold'] });
    // The call and its result only on request.
    expect(screen.queryByTestId('assistant-step-detail')).toBeNull();
    await fireEvent.click(screen.getByTestId('assistant-step').querySelector('button')!);
    expect(screen.getByTestId('assistant-step-detail')).toBeTruthy();
    // The step names its source in the document: shown in the graph on request.
    model.select([]);
    await fireEvent.click(await screen.findByTestId('assistant-step-source'));
    expect(model.selection).toEqual(['threshold']);
  });

  it('sends the image in view as a reference, never its pixels', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({ events: answer('A bright part.'), end: { end: 'answered' } });
    render(App, { model });
    model.viewing = { handle: 7, label: 'gray.image', width: 640, height: 480, frame: 'image', region: { x: 100, y: 50, width: 200, height: 150 } };
    const attach = command('assist.image');
    expect(can(model.bench, attach)).toBe(true);
    await attach.run(model.bench);
    const chip = await screen.findByTestId('assistant-image');
    expect(chip.textContent).toContain('gray.image (200×150 at 100, 50)');
    const input = await screen.findByTestId('assistant-input');
    await fireEvent.input(input, { target: { value: 'What is this?' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(screen.getByTestId('assistant-answer').textContent).toContain('A bright part.'), { timeout: 5000 });
    const sent = assistant.calls.find((c) => c[0] === 'send')!;
    expect(sent[3]).toEqual([{ document: 'd1', image: 7, region: { x: 100, y: 50, width: 200, height: 150 }, label: 'gray.image' }]);
    expect(sent[2]).toMatchObject({ image: { reference: 'gray.image', frame: 'image', region: [100, 50, 200, 150] } });
    expect(screen.queryByTestId('assistant-image')).toBeNull();
    // Taken away before sending, it is not sent.
    model.viewing = { ...model.viewing!, region: null };
    await model.bench.assistant.attachViewed();
    await fireEvent.click(await screen.findByTestId('assistant-image-forget'));
    expect(model.bench.assistant.images).toEqual([]);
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
    // Tried on a copy first: its outputs beside the last run's, nothing changed.
    await fireEvent.click(screen.getByTestId('assistant-try'));
    const tried = await screen.findByTestId('assistant-proposal-trial');
    expect(tried.textContent).toContain('Tried on a copy: it ran.');
    const output = screen.getByTestId('assistant-trial-output');
    expect(output.textContent).toContain('count');
    expect(output.textContent).toContain('30');
    expect(output.textContent).toContain('12');
    expect(screen.getByTestId('assistant-proposal').dataset.status).toBe('proposed');
    expect(screen.getByTestId('assistant-try').textContent).toBe('Try again');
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

  it('shows what left the computer and keeps the project closed to remote models when asked', async () => {
    const { model, assistant } = await ready();
    render(App, { model });
    await model.bench.assistant.show();
    await fireEvent.click(await screen.findByTestId('assistant-privacy'));
    expect((await screen.findByTestId('assistant-sent-none')).textContent).toContain('Nothing has left');
    const box = (await screen.findByTestId('assistant-remote-forbidden')) as HTMLInputElement;
    expect(box.checked).toBe(false);
    await fireEvent.click(box);
    await waitFor(() => expect(assistant.calls.some((c) => c[0] === 'setPolicy' && c[1] === 'C:/project' && c[2] === true)).toBe(true));
    expect(model.bench.assistant.policy?.remote_forbidden).toBe(true);
  });

  it('says what a failure means and offers the way on', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({ events: [], end: { end: 'failed', code: 'network', message: 'HTTP: connection refused' } });
    assistant.turns.push({ events: answer('Here it is.'), end: { end: 'answered' } });
    assistant.turns.push({ events: [], end: { end: 'failed', code: 'auth', message: 'HTTP 401: invalid key' } });
    render(App, { model });
    await model.bench.assistant.ask('What is the threshold?');
    const error = await screen.findByTestId('assistant-error');
    expect(error.textContent).toContain('could not be reached');
    await fireEvent.click(screen.getByTestId('assistant-ask-again'));
    await waitFor(() => expect(screen.getByTestId('assistant-answer').textContent).toContain('Here it is.'), { timeout: 5000 });
    expect(assistant.calls.filter((c) => c[0] === 'send').map((c) => c[1])).toEqual(['What is the threshold?', 'What is the threshold?']);
    // A refused key: no asking again, the way to the key instead.
    await model.bench.assistant.ask('And now?');
    await waitFor(() => expect(screen.getByTestId('assistant-error').textContent).toContain('refused the key'));
    expect(screen.queryByTestId('assistant-ask-again')).toBeNull();
    await fireEvent.click(screen.getByTestId('assistant-error-setup'));
    expect(await screen.findByTestId('assistant-setup')).toBeTruthy();
  });

  it('renames, keeps and deletes conversations, and says what changed since', async () => {
    const { model, backend, assistant } = await ready();
    assistant.earlier = [{ id: 'c0', title: 'Threshold study', updated: 0, entries: 6 }];
    assistant.changed = [{ path: 'check.ovflow.json', revision: 3, now: 'changed' }];
    assistant.resumed = { interrupted: true, proposals: ['p4'], approvals: [] };
    render(App, { model });
    await model.bench.assistant.ask('Hello');
    expect((await screen.findByTestId('assistant-changed')).textContent).toContain('check.ovflow.json is not as at revision 3');
    const resumed = screen.getByTestId('assistant-resumed').textContent!;
    expect(resumed).toContain('cut off when the application closed');
    expect(resumed).toContain('no longer to be accepted: p4');
    await fireEvent.click(screen.getByTestId('assistant-history'));
    const rows = await screen.findAllByTestId('assistant-conversation');
    expect(rows).toHaveLength(2);
    // Rename the earlier one.
    await fireEvent.click(rows[1]!.querySelector('[data-testid="assistant-conversation-rename"]')!);
    const title = screen.getByTestId('assistant-conversation-title');
    await fireEvent.input(title, { target: { value: 'Threshold, final' } });
    await fireEvent.keyDown(title, { key: 'Enter' });
    await waitFor(() => expect(assistant.calls).toContainEqual(['renameConversation', 'C:/project', 'c0', 'Threshold, final']));
    // Keep it as Markdown.
    await fireEvent.click(screen.getAllByTestId('assistant-conversation-export')[1]!);
    expect((await screen.findByTestId('assistant-exported')).textContent).toContain('C:/project/conversation.md');
    // Delete: asked first; refusing deletes nothing.
    backend.confirmAnswer = false;
    await fireEvent.click(screen.getAllByTestId('assistant-conversation-delete')[1]!);
    await waitFor(() => expect(backend.calls.some((c) => c[0] === 'confirm')).toBe(true));
    expect(assistant.calls.some((c) => c[0] === 'delete')).toBe(false);
    backend.confirmAnswer = true;
    await fireEvent.click(screen.getAllByTestId('assistant-conversation-delete')[1]!);
    await waitFor(() => expect(assistant.calls).toContainEqual(['delete', 'C:/project', 'c0']));
  });

  it('is asked from the places where questions arise, with what they are about', async () => {
    const { model, assistant } = await ready();
    for (let n = 0; n < 5; n++) assistant.turns.push({ events: answer('Seen.'), end: { end: 'answered' } });
    render(App, { model });
    const bench = model.bench;
    model.select(['threshold']);
    const improve = command('assist.improve-node');
    expect(can(bench, improve)).toBe(true);
    const settled = () => waitFor(() => expect(bench.assistant.running).toBe(false), { timeout: 5000 });
    await improve.run(bench);
    // Asked again while it answers: the question waits in the field.
    await bench.assistant.explainBottleneck('Measured while busy.');
    expect(bench.assistant.draft).toContain('Measured while busy.');
    bench.assistant.draft = '';
    await settled();
    await bench.assistant.analyseFailures('s0001', 'the 4 results shown (false accept)', { path: 'C:/project/plates', version: 'v0001' });
    await settled();
    await bench.assistant.explainTraining('e0002', { path: 'C:/project/plates', version: 'v0001' });
    await settled();
    await bench.assistant.explainCalibration('camera.ovcal.json (board, pinhole, validated)');
    await settled();
    await bench.assistant.explainBottleneck('A profile measured blobs with 61 % of the own time.');
    await settled();
    const sent = assistant.calls.filter((c) => c[0] === 'send');
    expect(sent).toHaveLength(5);
    expect(sent[0]![1]).toContain('`threshold`');
    expect(sent[0]![2]).toMatchObject({ selection: ['threshold'] });
    expect(sent[1]![1]).toContain('study s0001');
    expect(sent[1]![2]).toMatchObject({ place: 'data', dataset: { path: 'C:/project/plates', version: 'v0001' } });
    expect(sent[2]![2]).toMatchObject({ place: 'training' });
    expect(sent[3]![2]).toMatchObject({ place: 'calibration' });
    expect(sent[4]![1]).toContain('61 %');
    // None of them may set an acceptance threshold on its own.
    for (const s of [sent[0]!, sent[1]!]) expect(s[1]).toContain('Do not change acceptance thresholds');
  });

  it('floats beside a studio, where the properties are not', async () => {
    const { model } = await ready();
    render(App, { model });
    model.bench.data.open = true;
    await model.bench.assistant.show();
    expect(await screen.findByTestId('assistant-beside')).toBeTruthy();
  });

  it('shows what it points out and what its proposals would set, as proposals', async () => {
    const { model, assistant } = await ready();
    assistant.turns.push({
      events: [
        { type: 'pointed_out', reference: 'i1', document: 'd1', image: 7, frame: 'image', note: 'the scratch', shapes: [{ kind: 'rectangle', x: 4, y: 5, width: 10, height: 3, label: 'scratch' }] },
        { type: 'proposal_made', proposal: proposalFixture() },
        ...answer('There.'),
      ],
      end: { end: 'answered' },
    });
    render(App, { model });
    await model.bench.assistant.ask('Where is the scratch?');
    const line = await screen.findByTestId('assistant-pointed');
    expect(line.textContent).toContain('1 place on image i1: the scratch');
    const bench = model.bench.assistant;
    expect(bench.marksOn(7)).toHaveLength(1);
    expect(bench.marksOn(8)).toHaveLength(0);
    // The waiting proposal's constant, to be drawn as a proposal; none once decided.
    await waitFor(() => expect(bench.proposedConstants).toEqual([{ proposal: 'p1', node: 'threshold', port: 'level', literal: 140 }]));
    await fireEvent.click(screen.getByTestId('assistant-reject'));
    await waitFor(() => expect(bench.proposedConstants).toEqual([]));
    // An image a later run replaced: said, not shown wrongly.
    await fireEvent.click(screen.getByTestId('assistant-pointed-show'));
    await waitFor(() => expect(bench.error).toContain('replaced by a later run'));
  });

  it('marks each number of an answer by what backs it, and opens its source', async () => {
    const { model, assistant } = await ready();
    const said = 'The width is 12.5 mm; about 17.5 % would fail at `threshold`.';
    assistant.turns.push({
      events: [
        { type: 'tool_started', id: 'm1', tool: 'measure_image', arguments: {} },
        { type: 'tool_finished', id: 'm1', tool: 'measure_image', ok: true, evidence: 'measured', summary: 'Measured the width', revision: null },
        ...answer(said),
        { type: 'answer_checked', numbers: [
          { text: '12.5', start: 13, end: 17, call: 'm1', tool: 'measure_image', evidence: 'measured' },
          { text: '17.5', start: 28, end: 32 },
        ] },
      ],
      end: { end: 'answered' },
    });
    render(App, { model });
    await model.bench.assistant.ask('How wide?');
    const backed = await screen.findByTestId('assistant-number-backed', {}, { timeout: 5000 });
    expect(backed.textContent).toBe('12.5');
    expect(backed.getAttribute('title')).toContain('measured by measure_image');
    expect(screen.getByTestId('assistant-number-unverified').textContent).toBe('17.5');
    expect(screen.getByTestId('assistant-numbers').textContent).toContain('1 of 2 numbers from a tool result; 1 unverified');
    expect(screen.getByTestId('assistant-answer').textContent).toContain('would fail at threshold.');
    // A node named in the answer opens in the graph.
    model.select([]);
    await waitFor(() => expect(model.bench.assistant.running).toBe(false), { timeout: 5000 });
    const revealed: string[] = [];
    const reveal = model.revealNode.bind(model);
    model.revealNode = (scope, node) => (revealed.push(node), reveal(scope, node));
    await fireEvent.click(await screen.findByTestId('assistant-node-link'));
    expect(revealed).toEqual(['threshold']);
    expect(screen.queryByTestId('assistant-step-detail')).toBeNull();
    // Kept with the answer once the turn has ended.
    await fireEvent.click(screen.getByTestId('assistant-number-backed'));
    expect(await screen.findByTestId('assistant-step-detail')).toBeTruthy();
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
      mode: 'suggest', proposals: [{ ...p, status: 'accepted' }], running: false, image_input: null, transfer: 'local', consented: [], spent: {} as never, limits: {} as never, listing: { all: true, groups: [], full_chars: 0 }, changed: [], resumed: null,
    });
    expect(kept.filter((i) => i.kind === 'proposal')).toHaveLength(1);
    expect(kept.at(-1)).toMatchObject({ kind: 'proposal' });
  });
});
