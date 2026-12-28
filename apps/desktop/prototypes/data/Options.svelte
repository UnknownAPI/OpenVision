<script lang="ts">
  // A group of options, folded beside what it belongs to. A row says what is
  // set; opened, it holds its controls, one row at a time. What differs from
  // how it starts is marked on the field, on the row and on the fold, and
  // goes back with one press.
  import { data } from './data.svelte';
  import Fields from './Fields.svelte';
  import { GROUPS, opts, type Option } from './opt.svelte';

  let { group, bare = false }: { group: string; /** Its rows only: what folds it is drawn by whoever shows it. */ bare?: boolean } = $props();
  const g = $derived(GROUPS[group]!);
  const list = $derived(opts.in(group));
  const open = $derived(bare || !!opts.unfolded[group]);
  const differs = $derived(list.filter((o) => opts.changed(o)).length);
  const label = (a: string | [string, 'main']) => (typeof a === 'string' ? a : a[0]);
  /** What changing an option means, said where it is changed. */
  function means(o: Option): string {
    if (o.kind === 'dataset') return 'A change of the dataset: made at once, undone like any step.';
    if (o.kind === 'view') return 'Changes only what is shown.';
    const main = o.acts?.find((a) => typeof a !== 'string') ?? o.acts?.[0];
    return main ? `Kept for the next time. Nothing happens before "${label(main)}".` : 'Kept for the next time it is used. Nothing happens by setting it.';
  }
  function key(e: KeyboardEvent, id: string) {
    if (e.key !== 'Escape' || opts.open !== id) return;
    e.preventDefault();
    opts.open = null;
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>('.row')?.focus();
  }
</script>

<section class="opts" data-testid="group-{group}">
  {#if !bare}<button class="fold" aria-expanded={open} data-testid="fold-{group}" onclick={() => (opts.unfolded = { ...opts.unfolded, [group]: !open })}>
    <svg class:open viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6" /></svg>
    <span>{g.title}</span><span class="quiet">{list.length}</span><span class="grow"></span>
    {#if differs}<span class="accent" data-testid="differs-{group}">{differs} not as {differs === 1 ? 'it' : 'they'} started</span>{/if}
  </button>{/if}
  {#if open}
    {#if g.per === 'class'}
      {#if data.labels.length}
        <div class="about"><span class="quiet">About</span>
          <div class="pick" role="radiogroup" aria-label="Which class">{#each data.labels as l (l.id)}<button role="radio" aria-checked={opts.scope === l.id} class:on={opts.scope === l.id} data-testid="about-{l.id}" onclick={() => (opts.cls = l.id)}><i class="dot" style:background={l.color}></i>{l.name}</button>{/each}</div>
        </div>
      {:else}<p class="quiet about">Name a class first.</p>{/if}
    {/if}
    {#if !g.per || data.labels.length}
      {#each list as o (o.id)}
        {@const on = opts.open === o.id}
        {@const n = opts.changed(o)}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div class="opt" class:on role="group" aria-label={o.name} data-testid={`opt-${o.id}`} onkeydown={(e) => key(e, o.id)}>
          <button class="row" aria-expanded={on} onclick={() => (opts.open = on ? null : o.id)}>
            <span class="name cut">{o.name}</span><span class="set cut grow" class:quiet={!n} data-testid="set-{o.id}">{opts.tell(o)}</span>
            {#if n}<i class="mark" title="Not as it started"></i>{/if}
          </button>
          {#if on}
            <div class="body">
              {#if o.says}<p class="says">{o.says}</p>{/if}
              <Fields fields={o.fields} ctx={opts.ctx(o)} isSet={(name) => opts.values[opts.key(o)]?.[name] !== undefined} write={(f, v) => opts.write(o, f, v)} />
              {#if o.here}<p class="here"><span class="key">In this page</span> {o.here}</p>{/if}
              <div class="foot">
                <span class="quiet grow">{means(o)}</span>
                {#if n}<button class="btn" data-testid="reset-{o.id}" onclick={() => opts.reset(o)}>As it started</button>{/if}
                {#each o.acts ?? [] as a (label(a))}<button class="btn" class:main={typeof a !== 'string'} onclick={() => opts.act(o, label(a))}>{label(a)}</button>{/each}
              </div>
            </div>
          {/if}
        </div>
      {/each}
    {/if}
  {/if}
</section>

<style>
  .opts { display: grid; max-width: 860px; }
  .fold, .row { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 30px; padding: 0 8px; border-radius: var(--r-2); text-align: left; font-weight: 400; }
  .fold { color: var(--text-2); font-weight: 600; padding-left: 4px; gap: 6px; } .fold .quiet { font-weight: 400; } .fold .accent { font-weight: 400; font-size: var(--t-1); }
  .fold:hover, .row:hover { background: var(--hover); }
  .fold svg { width: 12px; height: 12px; flex: none; stroke-width: 2.2; color: var(--text-3); transition: rotate 100ms var(--ease-out); } .fold svg.open { rotate: 90deg; }
  .about { display: flex; align-items: center; gap: 10px; padding: 4px 8px 6px 22px; } .about .pick { flex-wrap: wrap; } .about .pick > button { flex: none; display: inline-flex; align-items: center; }
  .opt { margin-left: 14px; border-radius: var(--r-3); }
  .opt.on { margin: 4px 0 6px 14px; box-shadow: var(--rim); background: color-mix(in oklch, var(--field) 45%, transparent); }
  .opt.on > .row { font-weight: 600; } .opt.on > .row:hover { background: none; }
  .name { flex: none; width: 250px; } .set { font-weight: 400; }
  .mark { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .body { display: grid; gap: 2px; padding: 2px 14px 12px 8px; }
  .says { color: var(--text-2); max-width: 660px; padding: 0 0 6px; } .here { padding: 6px 0 0; color: var(--text-2); max-width: 660px; }
  .foot { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding-top: 10px; margin-top: 8px; border-top: 1px solid var(--line); }
</style>
