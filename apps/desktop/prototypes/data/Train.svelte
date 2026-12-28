<script lang="ts">
  // Train asks what the model should learn, in words and with what the data
  // has for it, then what it should be taught with: the whole picture or what
  // a node of the open workflow gives. Teaching is the same thing as in the
  // graph, and so is what comes out: a model that is offered as a node.
  import { onDestroy } from 'svelte';
  import { MODELS } from '../live/engine';
  import { kindOf } from '../live/engine';
  import { live, nameOf } from '../live/live.svelte';
  import Teach from '../live/Teach.svelte';
  import { data } from './data.svelte';
  import Pic from './Pic.svelte';
  import Options from './Options.svelte';

  const wanted = $derived(data.labels.find((l) => l.accepts));
  const usable = (id: string) => data.samples.filter((s) => live.labels[s] === id && data.part(s) !== 'test').length;
  const own = $derived(wanted ? usable(wanted.id) : 0);
  const few = $derived(data.labels.filter((l) => usable(l.id) < 2));
  /** Every picture a node of the open workflow gives: each can be what a model is taught with. */
  const sources = $derived(live.doc.flatMap((n) => kindOf(n).outputs.filter((p) => p.type === 'image' && n.kind !== 'model').map((p) => ({ node: n.id, out: p.id, name: n.kind === 'picture' ? 'The whole picture' : `${n.title} › ${p.name}` }))));
  const sample = $derived(data.samples.includes(live.sample) ? live.sample : (data.samples[0] ?? ''));
  const chosen = $derived(live.teach && !live.teach.again ? `${live.teach.node}.${live.teach.out}` : '');
  const models = $derived((void live.teach?.state, void live.past.length, [...MODELS.values()].reverse()));
  const used = (id: string) => live.doc.find((n) => n.model === id);
  onDestroy(() => live.closeTeach());
</script>

<div class="train">
  <h2>What should it learn?</h2>
  <div class="tasks">
    <div class="task" class:on={own > 0} data-testid="task-look">
      <b>What a {wanted?.name ?? 'good'} part looks like</b>
      <span class="quiet">It says of any picture how far it is from that. For faults that nobody can list beforehand.</span>
      <span class={own > 1 ? 'good' : 'warn'}>{!wanted ? 'No class is an accepted part: say which one in Set up.' : own > 1 ? `${own} pictures labelled ${wanted.name} to teach it with.` : own ? `One picture labelled ${wanted.name} outside the test: it will not be known how far another one is.` : `No picture labelled ${wanted.name} outside the test.`}</span>
    </div>
    <div class="task off">
      <b>Which class a part is</b>
      <span class="quiet">It says one of {data.labels.map((l) => l.name).join(', ') || 'the classes'}.</span>
      <span class="warn">{few.length ? `Needs several pictures of each class outside the test. ${few.map((l) => `${l.name} has ${usable(l.id) || 'none'}`).join(', ')}.` : 'The data has enough for it.'}</span>
      <span class="quiet">Not built in this page.</span>
    </div>
    <div class="task off">
      <b>Where on the part something is</b>
      <span class="quiet">It marks boxes or regions.</span>
      <span class="warn">Needs shapes drawn on the pictures. This dataset says what a part is, not where.</span>
      <span class="quiet">Not built in this page.</span>
    </div>
  </div>

  <h2>What it is taught with <span class="quiet">on {sample ? nameOf(sample) : ''}, as the open workflow gives it now</span></h2>
  <div class="sources" role="radiogroup" aria-label="What the model is taught with">
    {#each sources as s (s.node + s.out)}
      <button role="radio" aria-checked={chosen === `${s.node}.${s.out}`} class:on={chosen === `${s.node}.${s.out}`} data-testid="from-{s.node}" disabled={!own} onclick={() => live.openTeach(s.node, s.out)}>
        <Pic {sample} w={118} value={live.valueOn(sample, s.node, s.out) ?? undefined} /><span class="cut">{s.name}</span>
      </button>
    {/each}
  </div>
  {#if !live.teach}<p class="quiet">Choose what it gets. The whole picture shows the part wherever it lies; what a node gives can show the part alone, at one place and one size.</p>{/if}

  {#if live.teach}<Teach inline keep="Use it in the workflow" />{/if}
  <Options group="training" />

  {#if models.length}
    <h2>Models</h2>
    {#each models as m (m.id)}
      {@const node = used(m.id)}
      <div class="model" data-testid="model-{m.id}">
        <b>{m.title}</b><span class="quiet cut grow">from {m.from}, taught with {m.on.length} {m.on.length === 1 ? 'picture' : 'pictures'}</span>
        <span class="rung done">Taught</span>
        <span class="rung" class:done={m.own != null && m.others != null && m.own < m.others} class:fails={m.own != null && m.others != null && m.own >= m.others}>{m.own == null || m.others == null ? 'Could not be asked' : m.own < m.others ? 'Tells them apart' : 'Cannot tell them apart'}</span>
        {#if !node && live.usable(m.id)}<button class="btn use" data-testid="use-{m.id}" title="Its node reads what it was taught from. One step, undone like any." onclick={() => live.useModel(m.id)}>Use it in the workflow</button>
        {:else}<span class="rung" class:done={!!node} title={node ? '' : 'What it was taught from is not in the workflow any more'}>{node ? 'In the workflow' : 'Not in the workflow'}</span>{/if}
        <span class="rung" title="Not in this page">Tested on what was kept away</span>
        <span class="rung" title="Only a person does this. Not in this page">Released by a person</span>
      </div>
    {/each}
    <p class="quiet">A model is trusted step by step, and none of the steps is taken for it. <a class="link" href="#/live">See it in the workflow</a></p>
  {/if}
  <Options group="model" />
  <Options group="trainings" />
  <Options group="next" />
</div>

<style>
  .train { max-width: 980px; padding: 18px 28px 40px; display: grid; gap: 10px; }
  h2 { font-size: var(--t-3); font-weight: 600; margin: 8px 0 0; } h2 span { font-weight: 400; }
  .tasks { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
  .task { display: grid; align-content: start; gap: 4px; padding: 12px 14px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); }
  .task.on { box-shadow: inset 0 0 0 1.5px var(--accent); } .task.off { opacity: 0.75; }
  .sources { display: flex; flex-wrap: wrap; gap: 6px; }
  .sources button { display: grid; gap: 3px; width: 130px; padding: 6px; border-radius: var(--r-3); font-size: var(--t-1); text-align: left; transition: background var(--m-press) var(--ease-out); }
  .sources button:hover { background: var(--hover); } .sources button.on { background: var(--chosen); box-shadow: inset 0 0 0 1.5px var(--accent); } .sources button:disabled { opacity: 0.5; }
  .model { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-radius: var(--r-3); background: var(--raised); box-shadow: var(--rim); }
  .rung { flex: none; padding: 1px 8px; border-radius: 9px; font-size: var(--t-1); color: var(--text-3); box-shadow: inset 0 0 0 1px var(--line-2); }
  .rung.done { color: var(--good); box-shadow: inset 0 0 0 1px var(--good); } .rung.fails { color: var(--bad); box-shadow: inset 0 0 0 1px var(--bad); }
  .link { color: var(--accent); text-decoration: none; } .link:hover { text-decoration: underline; }
</style>
