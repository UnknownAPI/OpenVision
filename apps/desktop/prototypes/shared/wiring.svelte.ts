import type { TypeRef } from './graph.svelte';
/** The wire in the hand, while there is one. */
export const wiring = $state<{ from: { node: string; port: string; side: 'in' | 'out'; type: TypeRef } | null }>({ from: null });
