<script lang="ts">
  import { onMount } from 'svelte';
  import A from './shells/A.svelte';
  import B from './shells/B.svelte';
  import C from './shells/C.svelte';
  import Motion from './Motion.svelte';
  import Palette from './shared/Palette.svelte';
  import CarryLayer from './shared/CarryLayer.svelte';
  import TrayPage from './TrayPage.svelte';
  import LivePage from './LivePage.svelte';
  import DataPage from './DataPage.svelte';
  import { graph } from './shared/graph.svelte';
  import { shell } from './shared/shell.svelte';

  const PAGES = { a: ['A Workbench', A], b: ['B Canvas', B], c: ['C Stages', C], tray: ['Node tray', TrayPage], live: ['Live graph', LivePage], data: ['Dataset', DataPage], motion: ['Motion', Motion] } as const;
  type Page = keyof typeof PAGES;
  const read = () => {
    const [page = 'a', query = ''] = location.hash.replace(/^#\/?/, '').split('?');
    return { page: (page in PAGES ? page : 'a') as Page, query: new URLSearchParams(query) };
  };
  const first = read();
  let page = $state<Page>(first.page);
  let still = $state(first.query.has('still'));
  if (first.query.get('theme') === 'light') shell.theme = 'light';
  $effect(() => { document.documentElement.className = `${shell.theme === 'dark' ? 'dark' : ''} ${still ? 'still' : ''}`; });
  onMount(() => {
    const go = () => (page = read().page);
    addEventListener('hashchange', go);
    return () => removeEventListener('hashchange', go);
  });
  function key(e: KeyboardEvent) {
    const typing = (e.target as Element).closest?.('input, textarea, select');
    if ((e.ctrlKey || e.metaKey) && (e.key === 'k' || e.key === 'p')) { e.preventDefault(); shell.palette = !shell.palette; }
    else if (typing || e.defaultPrevented) return;
    else if ((e.ctrlKey || e.metaKey) && e.key === 'z' && !e.shiftKey) { e.preventDefault(); graph.undo(); }
    else if ((e.ctrlKey || e.metaKey) && (e.key === 'y' || (e.key.toLowerCase() === 'z' && e.shiftKey))) { e.preventDefault(); graph.redo(); }
  }
  const Now = $derived(PAGES[page][1]);
</script>

<svelte:window onkeydown={key} />
<div class="frame">
  <div class="note"><span>Prototype, not the application.</span>
    <nav aria-label="Prototypes">{#each Object.entries(PAGES) as [id, [name]] (id)}<a href="#/{id}" aria-current={page === id ? 'page' : undefined}>{name}</a>{/each}</nav>
    <span class="grow"></span>
    <label class="row"><input type="checkbox" checked={shell.theme === 'light'} onchange={(e) => (shell.theme = e.currentTarget.checked ? 'light' : 'dark')} />Light</label>
    <label class="row"><input type="checkbox" bind:checked={still} />Reduced motion</label>
  </div>
  <div class="page">{#key page}<Now />{/key}</div>
</div>
<Palette />
<CarryLayer />

<style>
  .frame { display: grid; grid-template-rows: 28px minmax(0, 1fr); height: 100%; }
  .note { display: flex; align-items: center; gap: 16px; padding: 0 12px; background: var(--text); color: var(--app); font-size: var(--t-1); }
  nav { display: flex; gap: 14px; } a { color: inherit; text-decoration: none; opacity: 0.7; } a:hover, a[aria-current] { opacity: 1; } a[aria-current] { text-decoration: underline; text-underline-offset: 3px; }
  .page { position: relative; min-height: 0; overflow: hidden; }
</style>
