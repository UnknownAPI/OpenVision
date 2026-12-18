<script lang="ts">
  // The assistant at the place of the properties (spec section 8): the
  // conversation, one line per tool step that unfolds into the call and its
  // result, proposals with their difference, approvals and consent, and
  // what the next message is about. Streaming text is added below what one
  // reads; the list follows it only while one is at its end.
  import X from '@lucide/svelte/icons/x';
  import Check from '@lucide/svelte/icons/check';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import SquarePen from '@lucide/svelte/icons/square-pen';
  import History from '@lucide/svelte/icons/history';
  import Shield from '@lucide/svelte/icons/shield';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Download from '@lucide/svelte/icons/download';
  import Trash from '@lucide/svelte/icons/trash-2';
  import { Input } from '$lib/components/ui/input';
  import ImageIcon from '@lucide/svelte/icons/image';
  import { tick } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { Select } from '$lib/components/ui/select';
  import type { Mode } from '$lib/bindings/assistant/Mode';
  import type { TypeMap } from '$lib/types';
  import { KINDS, MODES, nameOf, type AssistantModel, type Item } from './assistant.svelte';
  import AssistantSetup from './AssistantSetup.svelte';
  import ProposalCard from './ProposalCard.svelte';
  import AnswerText from './AnswerText.svelte';

  let { assistant, selection, types }: { assistant: AssistantModel; selection: string[]; types: TypeMap } = $props();

  let list: HTMLElement | undefined = $state();
  let field: HTMLTextAreaElement | undefined = $state();
  let atEnd = true;
  let unfolded = $state<Record<string, boolean>>({});
  let setup = $state(false);
  let history = $state(false);
  let privacy = $state(false);
  /** The conversation being renamed, and the title typed. */
  let renaming = $state<{ id: string; title: string } | null>(null);
  let exported = $state<string | null>(null);
  async function keepTitle() {
    const r = renaming;
    renaming = null;
    if (r) await assistant.renameConversation(r.id, r.title);
  }
  async function exportOne(id: string) {
    exported = await assistant.exportConversation(id);
  }
  async function showPrivacy() {
    privacy = !privacy;
    history = false;
    if (privacy) await assistant.loadPolicy();
  }
  const sent = $derived(assistant.state?.conversation.transfers ?? []);

  /** What a failure means for the person, and the way on; the provider's own words follow. */
  const RECOVERY: Record<string, string> = {
    auth: 'The service refused the key. Check it, or enter a new one, under Model….',
    'not-found': 'The service does not know this model, or the address is wrong. Choose again under Model….',
    'rate-limited': 'The service is busy or the account is at its limit. It was tried again; ask again later.',
    'context-too-long': 'The conversation is longer than the model takes. Start a new conversation, or ask about less at once.',
    'unsupported-input': 'The model does not take what was sent (an image or tools). Choose another model, or declare what it takes under Model….',
    network: 'The service could not be reached.',
    timeout: 'The service did not answer in time.',
    budget: 'This would go over the limit of the conversation. Raise the limit under Model…, or start a new conversation.',
    billing: 'The provider refused for the account: its credits or quota are used up. Add credits with the provider, then ask again.',
    cancelled: 'Stopped.',
  };
  const evidence: Record<string, string> = { read: 'Read', executed: 'Ran', measured: 'Measured', changed: 'Changed', suggested: 'Proposed', failed: 'Failed' };
  const about = $derived([...new Set([...assistant.references, ...selection])]);
  const spent = $derived(assistant.state?.spent.usage.cost ?? null);
  const remote = $derived(assistant.state?.transfer === 'remote');
  /** How the tools reach the model: all at once (a prefix that stays the same), or by group for a small context. */
  const listing = $derived.by(() => {
    const l = assistant.state?.listing;
    if (!l) return '';
    return l.all ? 'Every tool is listed in each request.' : `Tools are listed by group to fit the model's context: ${l.groups.join(', ')}. The model asks for more when it needs them.`;
  });

  $effect(() => {
    void assistant.items;
    if (!atEnd || !list) return;
    const shown = list;
    void tick().then(() => (shown.scrollTop = shown.scrollHeight));
  });

  $effect(() => {
    if (assistant.open) void tick().then(() => field?.focus());
  });

  function scrolled() {
    if (list) atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 24;
  }

  function key(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      void assistant.ask();
    }
  }

  function detail(item: Item & { kind: 'step' }): string {
    return JSON.stringify(item.detail, null, 2);
  }

  /** Unfolds the step of a call and brings it into view: where a number came from. */
  function openStep(call: string) {
    const at = assistant.items.findIndex((item) => item.kind === 'step' && item.id === call);
    if (at < 0) return;
    unfolded[`${call}-${at}`] = true;
    void tick().then(() => list?.querySelector(`[data-call="${CSS.escape(call)}"]`)?.scrollIntoView({ block: 'nearest' }));
  }

  async function showHistory() {
    history = !history;
    privacy = false;
    if (history) await assistant.listConversations();
  }
</script>

<div class="flex h-full flex-col" data-testid="assistant">
  <div class="flex h-8 shrink-0 items-center gap-1 pr-1.5 pl-3 text-2xs text-muted-foreground">
    <span class="min-w-0 flex-1 truncate" title={assistant.state?.conversation.title ?? ''}>Assistant</span>
    <Select
      class="h-6 w-28 text-2xs"
      aria-label="What the assistant may do"
      value={assistant.mode}
      disabled={assistant.running}
      onchange={(e) => void assistant.setMode(e.currentTarget.value as Mode)}
      data-testid="assistant-mode"
    >
      {#each MODES as mode (mode.id)}<option value={mode.id} title={mode.hint}>{mode.name}</option>{/each}
    </Select>
    <Button variant="ghost" size="icon-xs" aria-label="Conversations" title="Earlier conversations of this project" aria-expanded={history} onclick={showHistory} data-testid="assistant-history"><History /></Button>
    <Button variant="ghost" size="icon-xs" aria-label="Privacy" title="What leaves this computer, and what this project allows" aria-expanded={privacy} onclick={() => void showPrivacy()} data-testid="assistant-privacy"><Shield /></Button>
    <Button variant="ghost" size="icon-xs" aria-label="New conversation" title="Start a new conversation" disabled={assistant.running} onclick={() => assistant.fresh()} data-testid="assistant-new"><SquarePen /></Button>
    <Button variant="ghost" size="icon-xs" aria-label="Close the assistant" title="Close the assistant (the conversation is kept)" onclick={() => assistant.hide()} data-testid="assistant-close"><X /></Button>
  </div>

  {#if !assistant.configured || setup}
    <AssistantSetup {assistant} done={() => (setup = false)} />
  {:else}
    {#if privacy}
      <section class="mx-3 mb-1 flex max-h-56 flex-col gap-1.5 overflow-auto text-xs" aria-label="Privacy" data-testid="assistant-privacy-panel">
        <p class="ov-text text-2xs text-muted-foreground">
          {remote ? 'The model answers from elsewhere: each kind of content is sent only after you allow it.' : 'The model runs on this computer: nothing of the project leaves it.'}
        </p>
        {#if assistant.policy}
          <label class="flex items-center gap-1.5">
            <input type="checkbox" checked={assistant.policy.remote_forbidden} onchange={(e) => void assistant.setRemoteForbidden(e.currentTarget.checked)} data-testid="assistant-remote-forbidden" />
            This project allows no model outside this computer
          </label>
          {#if assistant.policy.problem}<p class="ov-text text-2xs text-warning" role="alert">{assistant.policy.problem}</p>{/if}
          {#if !assistant.policy.remote_forbidden && remote}<p class="text-2xs text-muted-foreground">Allowing again applies from the next conversation.</p>{/if}
        {/if}
        <span class="ov-heading">{remote ? 'Sent to the remote model in this conversation' : 'Given to the model on this computer'}</span>
        {#each sent as t, i (i)}
          <span class="text-2xs" data-testid="assistant-sent">{t.kinds.map((k) => KINDS[k]).join(', ')}{t.images ? `, ${t.images} ${t.images === 1 ? 'image' : 'images'}` : ''} · {t.characters.toLocaleString()} characters · {t.endpoint}</span>
        {:else}
          <span class="text-2xs text-muted-foreground" data-testid="assistant-sent-none">Nothing has left this computer.</span>
        {/each}
      </section>
    {/if}
    {#if history}
      <div class="mx-3 mb-1 flex max-h-40 flex-col overflow-auto text-xs" aria-label="Conversations" data-testid="assistant-conversations">
        {#each assistant.conversations as c (c.id)}
          <div class="group flex items-center gap-1 rounded hover:bg-accent focus-within:bg-accent" data-testid="assistant-conversation">
            {#if renaming?.id === c.id}
              <Input
                class="h-6 min-w-0 flex-1 text-xs"
                aria-label="Title of the conversation"
                bind:value={renaming.title}
                onkeydown={(e) => {
                  if (e.key === 'Enter') void keepTitle();
                  if (e.key === 'Escape') renaming = null;
                }}
                onblur={() => void keepTitle()}
                data-testid="assistant-conversation-title"
              />
            {:else}
              <button class="flex min-h-7 min-w-0 flex-1 items-center gap-2 rounded-md px-2 text-left" title={c.id === assistant.state?.conversation.id ? 'The open conversation' : 'Continue this conversation'} onclick={() => ((history = false), void assistant.resume(c.id))}>
                <span class="min-w-0 flex-1 truncate" class:font-medium={c.id === assistant.state?.conversation.id}>{c.title}</span>
                <span class="text-2xs text-muted-foreground">{c.entries}</span>
              </button>
              <span class="flex opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">
                <Button variant="ghost" size="icon-xs" aria-label={`Rename ${c.title}`} title="Rename" onclick={() => (renaming = { id: c.id, title: c.title })} data-testid="assistant-conversation-rename"><Pencil /></Button>
                <Button variant="ghost" size="icon-xs" aria-label={`Export ${c.title}`} title="Keep as a Markdown file" onclick={() => void exportOne(c.id)} data-testid="assistant-conversation-export"><Download /></Button>
                <Button variant="ghost" size="icon-xs" aria-label={`Delete ${c.title}`} title="Delete the conversation (nothing it refers to)" disabled={assistant.running} onclick={() => void assistant.deleteConversation(c.id)} data-testid="assistant-conversation-delete"><Trash /></Button>
              </span>
            {/if}
          </div>
        {:else}
          <p class="px-2 py-1 text-2xs text-muted-foreground">No earlier conversation in this project.</p>
        {/each}
        {#if exported}<p class="px-2 py-1 text-2xs text-muted-foreground" role="status" data-testid="assistant-exported">Kept as {exported}</p>{/if}
      </div>
    {/if}

    <div class="min-h-0 flex-1 overflow-auto px-3" bind:this={list} onscroll={scrolled} role="log" aria-live="polite" aria-label="Conversation" data-testid="assistant-log">
      {#if assistant.state?.resumed}
        {@const r = assistant.state.resumed}
        <div class="ov-float my-1 px-3 py-2 text-2xs" role="status" data-testid="assistant-resumed">
          <span class="ov-heading">Continued from an earlier session.</span>
          {#if r.interrupted}<span class="block">Its last answer was cut off when the application closed; nothing more was done. Ask again to go on.</span>{/if}
          {#if r.proposals.length}<span class="block">Not applied, and no longer to be accepted: {r.proposals.join(', ')}. Ask for them again on the workflow as it is.</span>{/if}
          {#if r.approvals.length}<span class="block">Approvals not given lapsed: {r.approvals.join(', ')}.</span>{/if}
        </div>
      {/if}
      {#if (assistant.state?.changed ?? []).length > 0}
        <div class="ov-float my-1 px-3 py-2 text-2xs" role="status" data-testid="assistant-changed">
          <span class="ov-heading">Changed since this conversation read them</span>
          {#each assistant.state?.changed ?? [] as c (c.path)}
            <span class="block font-mono">{c.path} <span class="font-sans text-muted-foreground">{c.now === 'missing' ? 'is gone' : `is not as at revision ${c.revision}`}</span></span>
          {/each}
          <span class="block text-muted-foreground">What was said about them may no longer hold; ask again to read them as they are.</span>
        </div>
      {/if}
      {#if assistant.items.length === 0}
        <p class="ov-text py-2 text-xs text-muted-foreground">
          Ask about the workflow, a node or a result. The assistant works with the tools of OpenVision on the open workflow; a change it suggests is a proposal you accept or reject.
        </p>
      {/if}
      {#each assistant.items as item, i (i)}
        {#if item.kind === 'user'}
          <div class="ov-text my-2 rounded-md bg-secondary px-2.5 py-1.5 text-xs whitespace-pre-wrap" data-testid="assistant-message">
            {item.text}
            {#if item.references.length}<span class="mt-1 block text-2xs text-muted-foreground">About {item.references.join(', ')}</span>{/if}
          </div>
        {:else if item.kind === 'answer'}
          <div class="ov-text my-2 text-xs whitespace-pre-wrap" data-testid="assistant-answer"><AnswerText text={item.text} numbers={item.numbers} open={openStep} isNode={(n) => assistant.isNode(n)} showNode={(n) => assistant.showSource(n)} />{#if item.streaming && assistant.running}<span class="caret" aria-hidden="true"></span>{/if}</div>
        {:else if item.kind === 'step'}
          {@const key = `${item.id}-${i}`}
          <div class="text-2xs" data-testid="assistant-step" data-ok={item.ok} data-call={item.id}>
            <button class="flex w-full items-center gap-1.5 rounded py-0.5 text-left text-muted-foreground hover:text-foreground" aria-expanded={unfolded[key] === true} onclick={() => (unfolded[key] = !unfolded[key])}>
              {#if item.ok === null}<LoaderCircle class="size-3 shrink-0 animate-spin" />{:else if item.ok}<Check class="size-3 shrink-0" />{:else}<CircleAlert class="size-3 shrink-0 text-warning" />{/if}
              <span class="shrink-0">{item.evidence ? evidence[item.evidence] : 'Working'}</span>
              <span class="min-w-0 flex-1 truncate">{item.summary}</span>
            </button>
            {#if unfolded[key]}
              {@const source = assistant.sourceOf(item)}
              {#if source}<Button variant="link" size="xs" class="h-auto px-0 text-2xs" onclick={() => assistant.showSource(source)} data-testid="assistant-step-source">Show {source} in the graph</Button>{/if}
              <pre class="my-1 max-h-48 overflow-auto rounded-md bg-field p-2 font-mono text-2xs break-all whitespace-pre-wrap" data-testid="assistant-step-detail">{detail(item)}</pre>
            {/if}
          </div>
        {:else if item.kind === 'proposal'}
          <ProposalCard proposal={item.proposal} {types} busy={assistant.running || assistant.trying !== null} trying={assistant.trying === item.proposal.id} tryIt={() => assistant.tryProposal(item.proposal.id)} accept={() => assistant.accept(item.proposal.id)} reject={() => assistant.reject(item.proposal.id)} />
        {:else if item.kind === 'approval'}
          {#if assistant.waiting?.end === 'waiting_for_approval' && assistant.waiting.id === item.request.id}
            <section class="ov-float my-1 flex flex-col gap-1.5 px-3 py-2 text-xs" aria-label="Approval" data-testid="assistant-approval">
              <span class="ov-heading">The assistant asks to {item.request.tool.replaceAll('_', ' ')}</span>
              <p class="ov-text text-2xs text-muted-foreground">{item.request.reason}</p>
              <div class="flex gap-1.5">
                <Button size="xs" onclick={() => assistant.decide(item.request.id, true)} data-testid="assistant-allow">Allow once</Button>
                <Button size="xs" variant="outline" onclick={() => assistant.decide(item.request.id, false)} data-testid="assistant-refuse">Refuse</Button>
              </div>
            </section>
          {/if}
        {:else if item.kind === 'pointed'}
          <div class="my-1 flex items-baseline gap-2 text-2xs" data-testid="assistant-pointed">
            <span class="ov-key">Pointed out</span>
            <span class="min-w-0 flex-1">{item.count} {item.count === 1 ? 'place' : 'places'} on image <span class="font-mono">{item.reference}</span>{item.note ? `: ${item.note}` : ''}</span>
            {#if item.image !== null}<Button variant="link" size="xs" class="h-auto px-0 text-2xs" onclick={() => assistant.showPointed(item.image!)} data-testid="assistant-pointed-show">Show in the picture</Button>{/if}
          </div>
        {:else if item.kind === 'notice'}
          <p class="ov-text my-1 text-2xs text-muted-foreground" role="status">{item.text}</p>
        {:else}
          <div class="my-1 flex flex-col gap-1" data-testid="assistant-error-item">
            <p class="ov-text text-2xs text-destructive" role="alert" data-testid="assistant-error">{RECOVERY[item.code] ?? item.message} <span class="font-mono opacity-70">[{item.code}]</span></p>
            {#if RECOVERY[item.code]}<p class="ov-text text-2xs text-muted-foreground">{item.message}</p>{/if}
            {#if i === assistant.items.length - 1 && !assistant.running}
              <div class="flex gap-1.5">
                {#if item.code !== 'auth' && item.code !== 'not-found' && assistant.lastQuestion}<Button size="xs" variant="outline" onclick={() => void assistant.askAgain()} data-testid="assistant-ask-again">Ask again</Button>{/if}
                {#if item.code === 'auth' || item.code === 'not-found' || item.code === 'unsupported-input'}<Button size="xs" variant="outline" onclick={() => (setup = true)} data-testid="assistant-error-setup">Model…</Button>{/if}
                {#if item.code === 'context-too-long'}<Button size="xs" variant="outline" disabled={assistant.running} onclick={() => assistant.fresh()}>New conversation</Button>{/if}
              </div>
            {/if}
          </div>
        {/if}
      {/each}
      {#if assistant.waiting?.end === 'waiting_for_transfer_consent'}
        {@const kinds = assistant.waiting.kinds}
        <section class="ov-float my-1 flex flex-col gap-1.5 px-3 py-2 text-xs" aria-label="Sending to a remote model" data-testid="assistant-consent">
          <span class="ov-heading">Send to {assistant.state?.conversation.provider?.endpoint ?? 'the remote model'}?</span>
          <p class="ov-text text-2xs text-muted-foreground">The model runs outside this computer. It needs {kinds.map((k) => KINDS[k]).join(', ')} of this project. Nothing has been sent yet.</p>
          <div class="flex gap-1.5">
            <Button size="xs" onclick={() => assistant.consent(kinds)} data-testid="assistant-consent-allow">Allow for this conversation</Button>
            <Button size="xs" variant="outline" onclick={() => assistant.decline()}>Don't send</Button>
          </div>
        </section>
      {/if}
    </div>

    {#if assistant.error}<p class="ov-text mx-3 mt-1 text-2xs text-destructive" role="alert" data-testid="assistant-failure">{assistant.error}</p>{/if}

    <div class="shrink-0 px-3 pt-1 pb-2">
      {#if about.length || assistant.images.length}
        <div class="mb-1 flex flex-wrap gap-1 text-2xs" aria-label="About">
          {#each about as node (node)}<span class="ov-chip font-mono" data-testid="assistant-reference">{node}</span>{/each}
          {#each assistant.images as image (nameOf(image))}
            <span class="ov-chip pr-0.5" data-testid="assistant-image">
              <ImageIcon class="size-3" aria-hidden="true" />{nameOf(image)}
              <Button variant="ghost" size="icon-xs" class="size-4" aria-label={`Do not send ${nameOf(image)}`} title="Do not send this image" onclick={() => assistant.forgetImage(image)} data-testid="assistant-image-forget"><X class="size-3" /></Button>
            </span>
          {/each}
        </div>
        {#if assistant.images.length && assistant.state?.image_input !== true}
          <p class="mb-1 text-2xs text-muted-foreground" data-testid="assistant-no-images">{assistant.state?.image_input === false ? 'This model does not take images: they will not be sent.' : 'It is not known whether this model takes images: they will not be sent.'}</p>
        {/if}
      {/if}
      <textarea
        class="ov-field h-16 w-full resize-none text-xs"
        placeholder="Ask about this workflow…"
        aria-label="Message to the assistant"
        bind:this={field}
        bind:value={assistant.draft}
        onkeydown={key}
        data-testid="assistant-input"
      ></textarea>
      <div class="mt-1 flex items-center gap-2 text-2xs text-muted-foreground">
        <span class="min-w-0 flex-1 truncate" data-testid="assistant-model" title={listing}>
          {assistant.state?.conversation.model ?? assistant.provider?.settings?.model?.id ?? ''}{remote ? ' · remote' : ' · on this computer'}{spent !== null && spent > 0 ? ` · $${spent.toFixed(3)}` : ''}
        </span>
        <button class="underline decoration-dotted underline-offset-2 hover:text-foreground" onclick={() => (setup = true)}>Model…</button>
        {#if assistant.running}
          <Button size="xs" variant="outline" onclick={() => assistant.stop()} data-testid="assistant-stop">Stop</Button>
        {:else}
          <Button size="xs" disabled={assistant.draft.trim() === ''} onclick={() => assistant.ask()} data-testid="assistant-send">Send</Button>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .caret {
    display: inline-block;
    width: 0.4em;
    height: 1em;
    margin-left: 1px;
    vertical-align: text-bottom;
    background: currentColor;
    opacity: 0.4;
  }
  @media (prefers-reduced-motion: no-preference) {
    .caret {
      animation: blink 1s steps(2) infinite;
    }
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
</style>
