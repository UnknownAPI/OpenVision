<script lang="ts">
  // A new project: what it is made from, what it is called. The service makes
  // it of ordinary files (`project_create`); this only asks.
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import { size } from '$lib/train/show';
  import AskSheet from './AskSheet.svelte';
  import type { ProjectModel } from './project.svelte';

  let { project }: { project: ProjectModel } = $props();
  const now = $derived(project.starting);
  let chosen = $state('openvision.project.empty');
  let name = $state('');
  let description = $state('');
  const template = $derived(now?.templates?.find((t) => t.id === chosen) ?? null);

  function key(event: KeyboardEvent) {
    const all = [...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('[role=radio]')];
    const by = event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? -1 : 0;
    if (by === 0) return;
    event.preventDefault();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const next = all[(at + by + all.length) % all.length];
    next?.focus();
    if (next?.dataset.id) chosen = next.dataset.id;
  }
</script>

<AskSheet label="New project" testid="new-project" leave={() => (project.starting = null)}>
  <h2 class="text-sm font-semibold">New project</h2>
  <form
    class="flex flex-col gap-2"
    onsubmit={(event) => {
      event.preventDefault();
      void project.createProject(chosen, name, description);
    }}
  >
    <Input class="h-7 text-xs" placeholder="Name" aria-label="Name of the project" bind:value={name} spellcheck={false} data-testid="new-project-name" />
    <div class="flex flex-col gap-0.5" role="radiogroup" aria-label="Start from" tabindex="-1" onkeydown={key}>
      <p class="text-muted-foreground">Start from</p>
      {#if now?.templates === null}<p class="text-muted-foreground">Looking for templates…</p>{/if}
      <div class="flex max-h-56 flex-col gap-0.5 overflow-y-auto">
        {#each now?.templates ?? [] as t (t.id)}
          <button
            type="button"
            role="radio"
            aria-checked={t.id === chosen}
            tabindex={t.id === chosen ? 0 : -1}
            class="rounded-md px-2 py-1 text-left {t.id === chosen ? 'bg-chosen' : 'hover:bg-accent'}"
            onclick={() => (chosen = t.id)}
            data-id={t.id}
            data-testid="template-{t.id}"
          >
            <span class="block font-medium">{t.title}</span>
            <span class="ov-text block text-muted-foreground">{t.summary}</span>
          </button>
        {/each}
      </div>
    </div>
    {#if template && template.files > 0}
      <p class="ov-text text-muted-foreground" data-testid="template-brings">{template.files} files, {size(template.bytes)}{template.license ? `, licence ${template.license}` : ''}. They are copied into the project and are yours to change.</p>
    {/if}
    <details>
      <summary class="cursor-pointer text-muted-foreground">Description{description.trim() ? ': set' : ''}</summary>
      <textarea class="mt-1 h-16 w-full rounded-md bg-field p-1.5 outline-none focus:ring-1 focus:ring-ring" aria-label="Description of the project" bind:value={description} data-testid="new-project-description"></textarea>
    </details>
    <p class="ov-text text-muted-foreground">Next you choose where it goes: it gets a folder of its own, named after it.</p>
    {#if now?.refused}<p class="ov-text text-destructive" role="alert" data-testid="new-project-refused">{now.refused}</p>{/if}
    <div class="flex justify-end gap-1.5">
      <Button size="xs" variant="outline" onclick={() => (project.starting = null)}>Cancel</Button>
      <Button size="xs" type="submit" disabled={name.trim() === '' || now?.busy || !template} data-testid="new-project-create">Create…</Button>
    </div>
  </form>
</AskSheet>
