<script lang="ts">
  // What backends found on this computer, and what is missing. Nothing is
  // installed from here: the commands are for the person to run.
  import Facts from '$lib/data/Facts.svelte';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data }: { data: DataModel } = $props();
  const train = $derived(data.train);
</script>

<div class="flex max-w-4xl flex-col gap-4" data-testid="train-computer">
  {#each train.backends.filter((b) => train.environments[b.id]) as b (b.id)}
    {@const found = train.environments[b.id]!}
    <section class="flex flex-col gap-2 ov-part">
      <h3 class="font-semibold">{b.name} {b.version}</h3>
      <p class="ov-text">{b.description}</p>
      <p class="ov-text text-muted-foreground">License: {b.licence}</p>
      {#each b.limitations as l (l)}<p class="ov-text text-muted-foreground">{l}</p>{/each}
      {#if found.environment}
        {@const e = found.environment}
        <Facts
          testid="train-environment"
          columns={['Component', 'Version']}
          rows={[
            ...(e.python ? [['Python', e.python]] : []),
            ['System', e.system],
            ['Threads', e.threads],
            ...(e.cuda ? [['CUDA', e.cuda]] : []),
            ...Object.entries(e.packages).map(([k, v]) => [k, v ?? 'Not installed']),
            ...e.devices.map((d) => [`Device ${d.id}`, `${d.name} (${d.precisions.join(', ')})`]),
          ]}
        />
      {:else}
        <p class="ov-text text-destructive" data-testid="train-environment-problem">{found.problem ?? 'Not available on this computer.'}</p>
        {#each found.setup as s (s.id)}
          <div class="rounded-md bg-muted p-2" data-testid="train-setup-{s.id}">
            <p class="font-medium">{s.title}</p>
            <p>Downloads about {s.download_mb} MB from {s.sources.join(', ')} and uses about {s.disk_mb} MB of disk space. Requires {s.needs}.</p>
            <p>Run this command in <span class="font-mono select-text">{found.folder}</span>:</p>
            <pre class="ov-text bg-muted p-1 select-text">{s.command.join(' ')}</pre>
          </div>
        {/each}
      {/if}
      {#if b.problem}<p class="ov-text text-destructive">{b.problem}</p>{/if}
      <Facts columns={['Architecture', 'Tasks']} rows={b.architectures.map((a) => [a.title, a.tasks.map((t) => t.replaceAll('_', ' ')).join(', ')])} />
    </section>
  {:else}<p class="text-muted-foreground">Checking…</p>{/each}
</div>
