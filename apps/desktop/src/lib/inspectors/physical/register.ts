// The inspectors of physical measurements, registered through the public
// registries under the type ids `openvision.calib` registers, like an
// extension package would. No node is named.
import { listInspectors, typeInspectors } from '$lib/extensibility/registry';
import Decision from './Decision.svelte';
import Measurement from './Measurement.svelte';
import MeasurementList from './MeasurementList.svelte';

export function registerPhysicalInspectors(): void {
  for (const type of ['calib.length_result', 'calib.area_result', 'calib.angle_result']) {
    typeInspectors.register(type, Measurement);
    listInspectors.register(type, MeasurementList);
  }
  typeInspectors.register('calib.decision', Decision);
}
