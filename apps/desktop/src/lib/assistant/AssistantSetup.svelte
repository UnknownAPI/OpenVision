<script lang="ts">
  // Which model answers: an OpenAI-compatible address (a local server such as
  // llama.cpp, Ollama, vLLM or LM Studio, or a cloud endpoint), its key, kept
  // in the credential store of the system and never shown again, and the
  // model, chosen from what the address describes. Nothing about a project is
  // sent to find the models.
  import { untrack } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import { Select } from '$lib/components/ui/select';
  import type { ModelInfo } from '$lib/bindings/assistant/ModelInfo';
  import type { AssistantModel } from './assistant.svelte';

  let { assistant, done }: { assistant: AssistantModel; done: () => void } = $props();

  // The settings as they were when the form opened.
  const saved = untrack(() => assistant.provider?.settings ?? null);
  let endpoint = $state(saved?.endpoint ?? 'http://127.0.0.1:11434/v1');
  let key = $state('');
  let models = $state.raw<ModelInfo[]>(saved?.model ? [saved.model] : []);
  let chosen = $state(saved?.model?.id ?? '');
  let limit = $state(saved?.limits.usd != null ? String(saved.limits.usd) : '');
  let busy = $state(false);
  let problem = $state<string | null>(null);

  const local = $derived(/^https?:\/\/(localhost|127\.|\[::1\])/i.test(endpoint.trim()));
  const model = $derived(models.find((m) => m.id === chosen) ?? null);
  const can = (flag: boolean | null) => (flag === true ? 'yes' : flag === false ? 'no' : 'unknown');

  function settings() {
    const usd = Number.parseFloat(limit);
    return {
      endpoint: endpoint.trim(),
      model,
      cache_breakpoints: saved?.cache_breakpoints ?? false,
      extra_body: saved?.extra_body ?? null,
      limits: { ...(saved?.limits ?? { usd: null, tokens: null, tool_calls: null, requests: null, seconds: null }), usd: Number.isFinite(usd) && usd > 0 ? usd : null },
      remote_forbidden: saved?.remote_forbidden ?? false,
    };
  }

  async function find() {
    busy = true;
    problem = null;
    try {
      assistant.provider = await assistant.backend.configure(settings(), key.trim() || null, false);
      key = '';
      models = await assistant.backend.models();
      if (!models.some((m) => m.id === chosen)) chosen = models[0]?.id ?? '';
    } catch (e) {
      problem = (e as { message?: string }).message ?? String(e);
    } finally {
      busy = false;
    }
  }

  async function keep() {
    busy = true;
    problem = null;
    try {
      assistant.provider = await assistant.backend.configure(settings(), key.trim() || null, false);
      key = '';
      done();
    } catch (e) {
      problem = (e as { message?: string }).message ?? String(e);
    } finally {
      busy = false;
    }
  }
</script>

<form class="flex min-h-0 flex-1 flex-col gap-2 overflow-auto px-3 py-2 text-xs" onsubmit={(e) => (e.preventDefault(), void keep())} data-testid="assistant-setup">
  <p class="ov-text text-muted-foreground">Choose the model that answers. A model on this computer keeps everything here; a remote one asks before anything of the project is sent.</p>
  <label class="flex flex-col gap-1">
    <span>Address</span>
    <Input class="h-7 text-xs" bind:value={endpoint} spellcheck="false" autocomplete="off" data-testid="assistant-endpoint" />
    <span class="text-2xs text-muted-foreground">{local ? 'On this computer.' : 'Remote: the project stays here until you allow what is sent.'}</span>
  </label>
  <label class="flex flex-col gap-1">
    <span>Key {assistant.provider?.has_key ? '(one is kept)' : ''}</span>
    <Input class="h-7 text-xs" type="password" bind:value={key} autocomplete="off" placeholder={assistant.provider?.has_key ? 'Leave empty to keep it' : local ? 'Usually none' : ''} data-testid="assistant-key" />
  </label>
  <div class="flex items-end gap-1.5">
    <label class="flex min-w-0 flex-1 flex-col gap-1">
      <span>Model</span>
      <Select class="h-7 text-xs" bind:value={chosen} disabled={models.length === 0} data-testid="assistant-model-choice">
        {#each models as m (m.id)}<option value={m.id}>{m.name ?? m.id}</option>{:else}<option value="">Find the models first</option>{/each}
      </Select>
    </label>
    <Button size="sm" variant="outline" type="button" disabled={busy || endpoint.trim() === ''} onclick={find} data-testid="assistant-find-models">Find models</Button>
  </div>
  {#if model}
    <p class="ov-text text-2xs text-muted-foreground" data-testid="assistant-capabilities">
      Images: {can(model.capabilities.image_input)} · tools: {can(model.capabilities.tool_calls)} · context: {model.capabilities.context_length ?? 'unknown'}{model.prices.input != null ? ` · $${(model.prices.input * 1e6).toFixed(2)} per million input tokens` : ' · price unknown'}
    </p>
    {#if model.capabilities.tool_calls !== true}
      <p class="ov-text text-2xs text-warning">The address does not say this model calls tools: it can only answer from what you send it.</p>
    {/if}
  {/if}
  {#if !local}
    <label class="flex flex-col gap-1">
      <span>Most a conversation may cost (US dollars)</span>
      <Input class="h-7 w-24 text-xs" bind:value={limit} inputmode="decimal" placeholder="1.00" data-testid="assistant-limit" />
      <span class="text-2xs text-muted-foreground">Without a known price, requests are refused rather than guessed.</span>
    </label>
  {/if}
  {#if problem}<p class="ov-text text-2xs text-destructive" role="alert">{problem}</p>{/if}
  <div class="flex gap-1.5">
    <Button size="sm" type="submit" disabled={busy || model === null} data-testid="assistant-keep">Use this model</Button>
    {#if assistant.configured}<Button size="sm" variant="ghost" type="button" onclick={done}>Cancel</Button>{/if}
  </div>
</form>
