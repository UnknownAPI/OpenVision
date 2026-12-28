<script lang="ts">
  // The controls of an option, from its description: one line a field, shown
  // only while it has something to say. A field that differs from how it
  // starts is marked, and the mark takes it back. Lists and "for each" hold
  // fields of their own, drawn by this same component.
  import Choice from './Choice.svelte';
  import Fields from './Fields.svelte';
  import { choices, says, shows, start, type Ctx, type Field, type Item, type Rec, type Val } from './opt.svelte';

  let { fields, ctx, isSet, write, lead = '' }: { fields: Field[]; ctx: Ctx; isSet: (name: string) => boolean; write: (f: Field, v: Val) => void; /** Stands for the name of the first field: the thing these fields are about. */ lead?: string } = $props();
  const COLOURS = ['#3fb950', '#d29922', '#a371f7', '#f85149', '#58a6ff', '#db61a2', '#e3b341', '#8b949e'];
  /** The thing of a list that is open, by field. */
  let shown = $state<Record<string, string | null>>({});
  let adding = $state<Record<string, string>>({});

  const num = (text: string, f: { min?: number; max?: number }): number | null => {
    if (!text.trim()) return null;
    const v = Number(text.replace(',', '.'));
    return Number.isFinite(v) ? Math.min(f.max ?? Infinity, Math.max(f.min ?? -Infinity, v)) : null;
  };
  /** Arrow keys step a number, as everywhere. */
  function step(e: KeyboardEvent, now: number | null, f: { min?: number; max?: number; step?: number }, to: (v: number | null) => void) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    const by = (f.step ?? 1) * (e.key === 'ArrowUp' ? 1 : -1);
    to(num(String(Math.round(((now ?? f.min ?? 0) + by) * 1000) / 1000), f));
  }
  // ---- a thing of a list has fields of its own ----
  const inItem = (items: Item[], i: number, inner: Field[]): Ctx => ({ scope: ctx.scope, get: (name) => { const v = items[i]?.values[name]; const f = inner.find((x) => x.name === name); return v !== undefined ? v : f ? start(f, inItem(items, i, inner)) : null; } });
  function put(values: Rec, f: Field, v: Val, c: Ctx): Rec {
    const next = { ...values };
    if (JSON.stringify(v) === JSON.stringify(start(f, c))) delete next[f.name]; else next[f.name] = v;
    return next;
  }
  function add(f: Extract<Field, { kind: 'list' }>, items: Item[], name: string) {
    const n = name.trim() || (f.auto ? `${f.auto} ${items.length + 1}` : '');
    if (!n || items.some((i) => i.name === n)) return;
    write(f, [...items, { name: n, values: {} }]);
    adding = { ...adding, [f.name]: '' };
    if (f.item?.length) shown = { ...shown, [f.name]: n };
  }
  /** What a thing of a list says of itself beside its name. */
  const brief = (inner: Field[], items: Item[], i: number): string => { const c = inItem(items, i, inner); return inner.filter((x) => x.kind !== 'note' && shows(x, c) && (x.tell || items[i]?.values[x.name] !== undefined)).map((x) => says(x, c.get(x.name))).join(' · '); };
  // ---- the same fields for each of the things there are ----
  const inThing = (all: Rec, thing: string, inner: Field[]): Ctx => ({ scope: ctx.scope, thing, get: (name) => { const v = (all[thing] as Rec | undefined)?.[name]; const f = inner.find((x) => x.name === name); return v !== undefined ? v : f ? start(f, inThing(all, thing, inner)) : null; } });
  function setThing(f: Extract<Field, { kind: 'per' }>, all: Rec, thing: string, inner: Field, v: Val) {
    const mine = put((all[thing] as Rec | undefined) ?? {}, inner, v, inThing(all, thing, f.fields));
    const next = { ...all };
    if (Object.keys(mine).length) next[thing] = mine; else delete next[thing];
    write(f, next);
  }
</script>

{#each fields as f, index (f.name)}
  {#if shows(f, ctx)}
    {@const v = ctx.get(f.name)}
    {#if f.kind === 'note'}
      <p class="note quiet">{f.name}</p>
    {:else}
      <div class="f" class:tall={f.kind === 'list' || f.kind === 'per' || (f.kind === 'text' && f.long)}>
        <span class="l">
          <span class="cut">{index === 0 && lead ? lead : f.name}</span>
          {#if isSet(f.name)}<button class="mark" aria-label="{f.name}: back to how it starts" title="Differs from how it starts. Press to take it back." onclick={() => write(f, start(f, ctx))}></button>{/if}
        </span>
        <span class="c">
          {#if f.kind === 'pick'}
            <Choice options={choices(f, ctx)} value={String(v ?? '')} label={f.name} onpick={(o) => write(f, o)} />
          {:else if f.kind === 'switch'}
            <button class="switch" role="switch" aria-checked={!!v} aria-label={f.name} onclick={() => write(f, !v)}><i></i></button>
          {:else if f.kind === 'number'}
            <input class="field n" inputmode="decimal" aria-label={f.name} value={v ?? ''} placeholder={f.none ?? ''} onchange={(e) => write(f, num(e.currentTarget.value, f))} onkeydown={(e) => step(e, v as number | null, f, (to) => write(f, to))} />{#if f.unit}<span class="quiet">{f.unit}</span>{/if}
          {:else if f.kind === 'range'}
            {@const r = v as (number | null)[]}
            <span class="quiet">from</span><input class="field n" inputmode="decimal" aria-label="{f.name}, from" value={r[0] ?? ''} placeholder="any" onchange={(e) => write(f, [num(e.currentTarget.value, f), r[1] ?? null])} onkeydown={(e) => step(e, r[0] ?? null, f, (to) => write(f, [to, r[1] ?? null]))} />
            <span class="quiet">to</span><input class="field n" inputmode="decimal" aria-label="{f.name}, to" value={r[1] ?? ''} placeholder="any" onchange={(e) => write(f, [r[0] ?? null, num(e.currentTarget.value, f)])} onkeydown={(e) => step(e, r[1] ?? null, f, (to) => write(f, [r[0] ?? null, to]))} />{#if f.unit}<span class="quiet">{f.unit}</span>{/if}
          {:else if f.kind === 'text'}
            {#if f.long}<textarea class="field t" rows="3" aria-label={f.name} placeholder={f.hint ?? ''} value={String(v ?? '')} onchange={(e) => write(f, e.currentTarget.value)}></textarea>
            {:else}<input class="field t" aria-label={f.name} placeholder={f.hint ?? ''} value={String(v ?? '')} onchange={(e) => write(f, e.currentTarget.value)} />{/if}
          {:else if f.kind === 'colour'}
            <span class="swatches" role="radiogroup" aria-label={f.name}>{#each [...new Set([String(start(f, ctx)), ...COLOURS])] as c (c)}<button role="radio" aria-checked={c === v} aria-label={c} class:on={c === v} style:--c={c} onclick={() => write(f, c)}></button>{/each}</span>
            <input class="field hex" aria-label="{f.name}, as a value" value={String(v ?? '')} onchange={(e) => write(f, e.currentTarget.value.trim())} />
          {:else if f.kind === 'list'}
            {@const items = v as Item[]}
            {@const from = f.from ? (typeof f.from === 'function' ? f.from(ctx) : f.from).filter((n) => !items.some((i) => i.name === n)) : null}
            <span class="things">
              {#each items as it, i (it.name)}
                {@const b = f.item ? brief(f.item, items, i) : ''}
                <span class="thing" class:open={shown[f.name] === it.name}>
                  {#if f.item?.length}<button class="who" aria-expanded={shown[f.name] === it.name} onclick={() => (shown = { ...shown, [f.name]: shown[f.name] === it.name ? null : it.name })}>{it.name}{#if b}<span class="quiet brief">{b}</span>{/if}</button>
                  {:else}<span class="who">{it.name}</span>{/if}
                  <button class="x" aria-label="Take {it.name} away" onclick={() => write(f, items.filter((_, j) => j !== i))}>✕</button>
                </span>
              {/each}
              {#if from}
                {#if from.length}<Choice options={from} value="" add="Add…" label="Add to {f.name}" onpick={(n) => add(f, items, n)} />{:else if !items.length}<span class="quiet none">Nothing to choose from yet</span>{/if}
              {:else if f.auto}
                <button class="btn" onclick={() => add(f, items, '')}>Add a {f.auto.toLowerCase()}</button>
              {:else}
                <input class="field t new" aria-label={f.add} placeholder={f.add} value={adding[f.name] ?? ''} oninput={(e) => (adding = { ...adding, [f.name]: e.currentTarget.value })} onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); add(f, items, adding[f.name] ?? ''); } }} />
                {#if adding[f.name]?.trim()}<button class="btn" onclick={() => add(f, items, adding[f.name] ?? '')}>Add<span class="key">Enter</span></button>{/if}
              {/if}
            </span>
            {#each items as it, i (it.name)}
              {#if f.item?.length && shown[f.name] === it.name}
                <div class="inner"><Fields fields={f.item} ctx={inItem(items, i, f.item)} isSet={(name) => it.values[name] !== undefined} write={(inner, to) => write(f, items.map((x, j) => (j === i ? { ...x, values: put(x.values, inner, to, inItem(items, i, f.item!)) } : x)))} /></div>
              {/if}
            {/each}
          {:else if f.kind === 'per'}
            {@const all = v as Rec}
            {@const things = typeof f.of === 'function' ? f.of(ctx) : f.of}
            {#if things.length}
              <div class="each">{#each things as thing (thing)}
                <div class="inner flat"><Fields fields={f.fields} lead={thing} ctx={inThing(all, thing, f.fields)} isSet={(name) => (all[thing] as Rec | undefined)?.[name] !== undefined} write={(inner, to) => setThing(f, all, thing, inner, to)} /></div>
              {/each}</div>
            {:else}<span class="quiet none">{f.none}</span>{/if}
          {/if}
          {#if f.hint && f.kind !== 'text'}<span class="quiet hint">{f.hint}</span>{/if}
        </span>
      </div>
    {/if}
  {/if}
{/each}

<style>
  .f { display: grid; grid-template-columns: 208px minmax(0, 1fr); gap: 12px; align-items: center; min-height: 34px; }
  .f.tall { align-items: start; } .f.tall > .l { line-height: 28px; }
  .l { display: flex; align-items: center; gap: 6px; min-width: 0; color: var(--text-2); }
  .c { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; min-width: 0; }
  .mark { flex: none; width: 14px; height: 14px; border-radius: 50%; display: grid; place-items: center; } .mark::after { content: ''; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .mark:hover { background: var(--chosen); }
  .note { padding: 3px 0 5px; max-width: 640px; } .hint { font-size: var(--t-1); } .none { line-height: 28px; }
  .n { width: 92px; text-align: right; font-variant-numeric: tabular-nums; } .t { width: min(100%, 360px); } textarea.t { height: auto; padding: 6px 10px; resize: vertical; font: inherit; line-height: 1.45; } .hex { width: 96px; }
  .switch { position: relative; width: 32px; height: 18px; border-radius: 9px; background: var(--line-2); flex: none; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; left: 2px; top: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--raised); box-shadow: var(--shadow-1); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 14px 0; }
  .swatches { display: inline-flex; gap: 5px; } .swatches button { width: 20px; height: 20px; border-radius: 50%; background: var(--c); } .swatches button.on { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--c); }
  .things { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; width: 100%; }
  .thing { display: inline-flex; align-items: center; height: 28px; padding: 0 3px 0 0; border-radius: 14px; background: var(--field); } .thing.open { box-shadow: inset 0 0 0 1.5px var(--accent); }
  .who { height: 28px; padding: 0 4px 0 11px; border-radius: 14px; line-height: 28px; } button.who:hover { color: var(--accent); }
  .x { width: 20px; height: 20px; border-radius: 50%; color: var(--text-3); font-size: 10px; } .x:hover { background: var(--hover); color: var(--text); }
  .new { width: 190px; } .brief { margin-left: 8px; }
  .inner { width: 100%; padding: 6px 0 6px 14px; border-left: 2px solid var(--line-2); } .inner.flat { padding: 0; border: 0; } .inner.flat :global(.f) { grid-template-columns: 150px minmax(0, 1fr); }
  .each { display: grid; width: 100%; }
</style>
