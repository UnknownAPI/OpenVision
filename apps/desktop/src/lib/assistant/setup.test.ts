// Choosing the model that answers: the protocol and its usual address, what
// the address says about the model, and what the person declares where it
// says nothing, kept apart from what was said.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { expect, it } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import AssistantSetup from './AssistantSetup.svelte';
import type { ProviderSettings } from '$lib/bindings/assistant/ProviderSettings';

it('chooses a service, finds its models and declares what the address does not say', async () => {
  const backend = new FakeBackend();
  backend.assistant.view = { settings: null, has_key: false, transfer: null, fixture: false };
  backend.assistant.listed = [
    {
      id: 'listed-model',
      name: 'Listed model',
      capabilities: { image_input: null, tool_calls: null, parallel_tool_calls: null, streaming: true, prompt_cache: null, context_length: null, output_limit: null },
      prices: { input: null, output: null, cached_input: null, cache_write: null },
    },
  ];
  const model = new AppModel(backend);
  await model.init();
  let finished = false;
  render(AssistantSetup, { assistant: model.bench.assistant, done: () => (finished = true) });
  const kind = screen.getByTestId('assistant-kind') as HTMLSelectElement;
  kind.value = 'anthropic';
  await fireEvent.change(kind);
  expect((screen.getByTestId('assistant-endpoint') as HTMLInputElement).value).toBe('https://api.anthropic.com/v1');
  await fireEvent.click(screen.getByTestId('assistant-find-models'));
  await waitFor(() => expect(screen.getByTestId('assistant-capabilities').textContent).toContain('tools: unknown'));
  await fireEvent.click(screen.getByTestId('assistant-declare-tools'));
  await fireEvent.input(screen.getByTestId('assistant-price-in'), { target: { value: '3' } });
  await fireEvent.input(screen.getByTestId('assistant-price-out'), { target: { value: '15' } });
  await fireEvent.click(screen.getByTestId('assistant-keep'));
  await waitFor(() => expect(finished).toBe(true));
  const kept = backend.assistant.calls.filter((c) => c[0] === 'configure').at(-1)![1] as ProviderSettings;
  expect(kept.kind).toBe('anthropic');
  expect(kept.declared.tool_calls).toBe(true);
  expect(kept.declared.image_input).toBeNull();
  expect(kept.declared_prices.input).toBeCloseTo(3e-6);
  expect(kept.declared_prices.output).toBeCloseTo(15e-6);
  // What the address said stays as it said it.
  expect(kept.model?.capabilities.tool_calls).toBeNull();
});
