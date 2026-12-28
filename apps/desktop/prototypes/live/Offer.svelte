<script lang="ts">
  // A wire held over a port that fits is a change that can be looked at before
  // it is made: after a moment of rest the workflow is shown as it would be.
  // Leaving the port takes the look away; letting go there keeps it.
  import { useConnection } from '@xyflow/svelte';
  import { untrack } from 'svelte';
  import { live } from './live.svelte';
  const REST_MS = 150;
  const conn = useConnection();
  const over = $derived.by(() => {
    const c = conn.current;
    return c.inProgress && c.isValid && c.toHandle && c.fromHandle.type === 'source' ? [c.fromHandle.nodeId, c.fromHandle.id, c.toHandle.nodeId, c.toHandle.id].join('\n') : '';
  });
  $effect(() => {
    const now = over;
    return untrack(() => {
      if (!now) { live.drop('wire'); return; }
      const [from, out, to, port] = now.split('\n') as [string, string, string, string];
      const timer = setTimeout(() => live.offer(from, out, to, port), REST_MS);
      return () => clearTimeout(timer);
    });
  });
</script>
