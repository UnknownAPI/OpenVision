<script lang="ts">
  // The shared controls, as a surface uses them.
  import { ColorPicker } from '$lib/components/ui/color';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { Suggest } from '$lib/components/ui/field';

  let { told, many = 3, number = 0.123456789012 }: { told: (what: string, value: unknown) => void; many?: number; number?: number } = $props();
  let chosen = $state('b');
  let said = $state('');
  let color = $state('#e69f00');
</script>

<label>Letter
  <Select bind:value={chosen} onchange={(e) => told('select', e.currentTarget.value)} data-testid="select">
    {#each 'abcdefghijklmnop'.slice(0, many) as l (l)}<option value={l} disabled={l === 'c'} title={l === 'c' ? 'Not offered here' : ''}>{l.toUpperCase()}{l}</option>{/each}
  </Select>
</label>
<output data-testid="chosen">{chosen}</output>
<NumberField value={number} min={0} max={10} label="Number" onchange={(n) => told('number', n)} onlive={(n) => told('live', n)} />
<ColorPicker value={color} label="Colour" onlive={(c) => told('shown', c)} onchange={(c) => ((color = c), told('color', c))} used={[{ color: '#123456', name: 'scratch' }]} />
<Suggest bind:value={said} label="Metric" offers={[{ value: 'f1', text: 'F1 score' }, { value: 'recall', text: 'Recall' }]} onchange={(v) => told('suggest', v)} />
