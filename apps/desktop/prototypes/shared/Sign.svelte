<script lang="ts">
  import Workflow from '@lucide/svelte/icons/workflow';
  import Images from '@lucide/svelte/icons/images';
  import Box from '@lucide/svelte/icons/box';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Table from '@lucide/svelte/icons/table-2';
  import Flask from '@lucide/svelte/icons/flask-conical';
  import Image from '@lucide/svelte/icons/image';
  import type { Kind } from './project';
  let { kind }: { kind: Kind } = $props();
  const OF = { workflow: Workflow, data: Images, model: Box, calibration: Ruler, study: Table, experiment: Flask, picture: Image };
  const Icon = $derived(OF[kind]);
</script>
<Icon size={14} strokeWidth={1.75} />
