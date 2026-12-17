// Automatic recomputation follows the document's execution policy, waits
// for the end of a burst of changes, and an obsolete run never replaces
// the result of a newer one.
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { AppModel, AUTO_RUN_DELAY_MS } from './app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import Tools from '../../test/Tools.svelte';

const settle = () => new Promise((resolve) => setTimeout(resolve, AUTO_RUN_DELAY_MS * 2));

async function model(configure?: (backend: FakeBackend) => void) {
  const backend = new FakeBackend();
  configure?.(backend);
  const m = new AppModel(backend);
  await m.init();
  return { backend, model: m };
}

describe('recomputation', () => {
  it('runs again by itself after changes, once per burst, only when switched on', async () => {
    const { backend, model: m } = await model();
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 90 });
    await settle();
    expect(backend.callsTo('runWorkflow')).toHaveLength(0);

    m.autoRun = true;
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(1));
    expect(m.runIsStale).toBe(false);
    // Three quick changes: one run, of the last.
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 91 });
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 92 });
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 93 });
    expect(m.runIsStale).toBe(true);
    await settle();
    expect(backend.callsTo('runWorkflow')).toHaveLength(2);
    expect(m.run?.inputs_revision).toBe(m.doc?.inputs_revision);
    // The bottom panel stays where the person left it.
    expect(m.bottomTab).toBe('problems');
  });

  it('never runs a workflow with effects, state or resources by itself, and says why', async () => {
    const blocked = { automatic: false, blockers: [{ code: 'side-effect-node', message: 'node `log` (example.journal.append) acts outside the workflow', node: 'log' }] };
    const { backend, model: m } = await model((b) => (b.doc = { ...fixtures.document(), recompute: blocked }));
    render(Tools, { model: m });
    const toggle = screen.getByTestId('auto-run') as HTMLButtonElement;
    expect(toggle.disabled).toBe(true);
    expect(toggle.dataset.state).toBe('unavailable');
    expect(toggle.getAttribute('title')).toContain('acts outside the workflow');
    m.autoRun = true;
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 90 });
    await settle();
    expect(backend.callsTo('runWorkflow')).toHaveLength(0);
  });

  it('a change during a run starts a new run; the obsolete one is dropped quietly', async () => {
    const { backend, model: m } = await model();
    render(Tools, { model: m });
    await fireEvent.click(screen.getByTestId('auto-run'));
    let open!: () => void;
    backend.runGate = new Promise((resolve) => (open = resolve));
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 90 });
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(1));
    expect(m.running).toBe(true);
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 91 });
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(2));
    open();
    await waitFor(() => expect(m.running).toBe(false));
    expect(m.error).toBeNull();
    expect(m.run?.inputs_revision).toBe(m.doc?.inputs_revision);
    expect(m.runIsStale).toBe(false);
  });

  it('a result of other run inputs is out of date', async () => {
    const { model: m } = await model();
    await m.runWorkflow();
    expect(m.runIsStale).toBe(false);
    await m.updateLayout({ op: 'set_run_input', id: 'threshold', value: 90 });
    expect(m.runIsStale).toBe(true);
  });
});
