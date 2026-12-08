// The editor's own contributions, registered through the public registries
// exactly as an extension's would be. Keys are data *type* ids: there is no
// per-node registration here.

import BoolEditor from '$lib/editors/BoolEditor.svelte';
import ScalarEditor from '$lib/editors/ScalarEditor.svelte';
import { valueEditors } from './registry';

export function registerBuiltins(): void {
  valueEditors.register('core.bool', BoolEditor);
  valueEditors.register('core.int', ScalarEditor);
  valueEditors.register('core.float', ScalarEditor);
  valueEditors.register('core.string', ScalarEditor);
}
