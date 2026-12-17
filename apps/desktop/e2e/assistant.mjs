// End-to-end scenario: the assistant in the window, answered by the scripted
// fixture provider (`OV_ASSISTANT_SCRIPT`, debug builds started for these
// scenarios only). No model is asked and nothing leaves the computer; what
// is checked is the window and the engineering backend: the real tools read
// the open workflow, a proposal is checked on a copy and shows its
// difference, accepting it changes the document the person sees as one
// undo step, and the conversation is kept in the project without the key.
//
// - "Explain this node" from the properties opens the assistant at their
//   place with the node as what the question is about;
// - the tool step is one line, unfolding into the call and its result;
// - the proposal card shows the parameter before and after; Accept applies
//   it: the threshold is 120 in the properties, the file is not saved yet;
// - Ctrl+Z takes it back in one step;
// - the conversation is in `.openvision/conversations` of the folder.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/assistant.mjs
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { scenario } from './app.mjs';

const WORKFLOW = 'project/check.ovflow.json';

function prepare(file) {
  mkdirSync(file('project'));
  const from = (node, port) => ({ connection: { node, port } });
  writeFileSync(
    file(WORKFLOW),
    JSON.stringify(
      {
        format: 'openvision.workflow', format_version: 5, name: 'Check',
        inputs: { image_path: { type: 'core.string' } },
        outputs: { count: { type: 'core.int', source: { node: 'blobs', port: 'count' } } },
        nodes: {
          load: { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } },
          mask: { type: 'std.image.threshold', type_version: 1, inputs: { image: from('load', 'image'), threshold: { const: 100 } } },
          label: { type: 'std.segment.label', type_version: 1, inputs: { mask: from('mask', 'image') } },
          blobs: { type: 'std.segment.blobs', type_version: 1, inputs: { labels: from('label', 'labels'), max_count: { const: 0 } } },
        },
      },
      null,
      2,
    ),
  );
  // The model's answers. The document opened from the command line is the
  // first the tools know (`d1`), at revision 1.
  writeFileSync(
    file('script.json'),
    JSON.stringify([
      { call: { id: 'c1', name: 'inspect_workflow', arguments: { document: 'd1', view: 'node', node: 'mask' } } },
      {
        call: {
          id: 'c2',
          name: 'propose_change',
          arguments: {
            document: 'd1',
            expected_revision: 1,
            summary: 'Raise the threshold of mask to 120 so that faint marks stay background.',
            operations: [{ op: 'set_binding', node: 'mask', port: 'threshold', binding: { const: 120 } }],
          },
        },
      },
      { text: 'The node separates bright parts from the background at a fixed level. I propose a stricter level.' },
    ]),
  );
  process.env.OV_ASSISTANT_SCRIPT = file('script.json');
  return [file(WORKFLOW)];
}

await scenario(
  'assistant',
  Number(process.env.OV_E2E_PORT ?? 9363),
  prepare,
  async ({ page, file, q, tid, text, click, check, shot, there, has, until }) => {
    console.log('a node explained by the assistant');
    await there('node-mask');
    await page.click(tid('node-mask'));
    await there('explain-node');
    await click('explain-node');
    await there('assistant');
    check((await page.evaluate(`${q('assistant')}.closest('aside')?.getAttribute('aria-label')`)) === 'Assistant', 'the assistant is at the place of the properties');
    check((await text('assistant-reference')) === 'mask', 'the question is about the selected node');
    await has('assistant-log', 'I propose a stricter level.');
    const step = await text('assistant-step');
    check(step.startsWith('Read'), `the tool step is one line: ${step}`);
    await page.click(`${tid('assistant-step')} button`);
    await there('assistant-step-detail');
    check((await text('assistant-step-detail')).includes('inspect_workflow') || (await text('assistant-step-detail')).includes('mask'), 'it unfolds into the call and its result');
    check((await text('assistant-step-source')) === 'Show mask in the graph', 'the step opens its source');
    await shot('assistant-answer');

    console.log('a proposal accepted and taken back');
    await there('assistant-proposal');
    const changes = await text('assistant-proposal-changes');
    check(changes.includes('mask.threshold') && changes.includes('100') && changes.includes('120'), `the proposal shows both sides: ${changes}`);
    check((await text('assistant-proposal-check')).startsWith('Checked on a copy'), 'it was checked on a copy');
    check((await page.evaluate(`document.querySelector('[data-testid="file-menu"] .ov-dot[title="Not saved"]') === null`)) === true, 'nothing changed before it is accepted');
    await click('assistant-accept');
    await page.waitFor(`${q('assistant-proposal')}.dataset.status === 'accepted'`, 'the proposal to be accepted', 20_000);
    await until('the change in the document', () => page.evaluate(`document.querySelector('[data-testid="file-menu"] .ov-dot[title="Not saved"]') !== null`));
    check(true, 'the workflow changed and is not saved');
    await shot('assistant-accepted');
    await click('assistant-close');
    await page.click(tid('node-mask'));
    await there('inspector-input-threshold');
    const shown = () => page.evaluate(`${q('inspector-input-threshold')}?.querySelector('input')?.value ?? ''`);
    await until('the threshold 120 in the properties', async () => (await shown()) === '120');
    check(true, 'the properties show the threshold the person accepted');
    await page.click(tid('node-mask'));
    await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: 2 });
    await page.click(tid('node-mask'));
    await until('the threshold 100 again', async () => (await shown()) === '100');
    check(true, 'one undo takes the accepted change back');

    console.log('the conversation is kept in the project');
    const folder = file('project/.openvision/conversations');
    const kept = await until('the conversation file', () => {
      try {
        return readdirSync(folder).filter((f) => f.endsWith('.json'));
      } catch {
        return null;
      }
    });
    const stored = readFileSync(join(folder, kept[0]), 'utf8');
    check(stored.includes('propose_change') && stored.includes('accepted'), 'the conversation records the step and the decision');
    check(!/sk-[A-Za-z0-9]/.test(stored), 'no key in the conversation');
  },
);
