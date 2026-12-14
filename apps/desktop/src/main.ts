import '@xyflow/svelte/dist/style.css';
import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { tauriBackend } from '$lib/backend/tauri';
import { AppModel } from '$lib/state/app.svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { registerAiInspectors } from '$lib/inspectors/ai/register';
import { registerPhysicalInspectors } from '$lib/inspectors/physical/register';

registerBuiltins();
registerAiInspectors();
registerPhysicalInspectors();
const model = new AppModel(tauriBackend);
const target = document.getElementById('app');
if (!target) throw new Error('missing #app element');
mount(App, { target, props: { model } });
void model.bench.start();
