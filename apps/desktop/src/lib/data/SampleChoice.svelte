<script lang="ts">
  // One sample of the dataset, found by what it is called. A large dataset is
  // not listed: the service answers with the first that fit what is typed.
  import { Suggest } from '$lib/components/ui/field';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, value = $bindable(''), label, placeholder = 'Find a sample', class: more = '', testid, onchange }: { data: DataModel; value?: string; label: string; placeholder?: string; class?: string; testid?: string; onchange?: (id: string) => void } = $props();

  const MOST = 30;
  let offers = $state.raw<{ value: string; text: string }[]>([]);
  let asked = 0;
  async function find(words: string): Promise<void> {
    const turn = ++asked;
    const contains = words.trim();
    const page = await data.ask({ op: 'page', query: contains ? { condition: { is: 'text', contains } } : {}, sort: [], offset: 0, limit: MOST }).catch(() => null);
    if (turn === asked && page) offers = page.rows.map((r) => ({ value: r.id, text: r.name }));
  }
</script>

<Suggest bind:value {offers} {label} {placeholder} class={more} {testid} {onchange} onquery={(words) => void find(words)} />
