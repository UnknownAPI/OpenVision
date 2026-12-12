import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { studioFixtures } from '../../test/fake-studio';
import { AppModel } from '$lib/state/app.svelte';
import CalibrationStudio from './CalibrationStudio.svelte';

let backend: FakeBackend;
let model: AppModel;

beforeEach(async () => {
  backend = new FakeBackend();
  model = new AppModel(backend);
  await model.init();
});

/** The studio with the calibrated plane of the fixtures. */
async function calibrated(): Promise<void> {
  backend.studio.view = studioFixtures.view();
  await model.studio.enter();
}
const text = (id: string) => screen.getByTestId(id).textContent ?? '';
const tab = (id: string) => fireEvent.click(screen.getByTestId(`studio-tab-${id}`));

describe('the studio', () => {
  it('starts with an empty project, and nothing to compute', async () => {
    await model.studio.enter();
    render(CalibrationStudio, { model });
    expect(text('studio-file')).toContain('new project');
    expect(screen.getByTestId<HTMLButtonElement>('studio-estimate').disabled).toBe(true);
    expect(screen.getByTestId<HTMLButtonElement>('studio-add-views').disabled).toBe(true);
    await tab('results');
    expect(screen.getByTestId('studio-no-results')).toBeTruthy();
  });

  it('shows the views, how well they fit and what judges them', async () => {
    await calibrated();
    render(CalibrationStudio, { model });
    expect(text('studio-view-plane')).toContain('63 of 63');
    expect(text('studio-view-plane')).toContain('0.011 px');
    expect(text('studio-view-plane_check')).toContain('63 of 63');
    await tab('results');
    expect(text('studio-status')).toBe('validated');
    expect(text('studio-rms')).toBe('0.0109 px');
    expect(text('studio-validation-rms')).toBe('0.0127 px');
    expect(text('studio-warnings')).toContain('would not be seen');
    expect(screen.getAllByTestId('plot-title').length).toBe(studioFixtures.plots().length);
  });

  it('says when the calibration is out of date or judged by nothing', async () => {
    const view = studioFixtures.view();
    view.fit = { ...view.fit!, stale: true, status: 'fitted', validation_rms: null, validation_warnings: [] };
    view.views = view.views.filter((v) => !v.validation);
    backend.studio.view = view;
    await model.studio.enter();
    render(CalibrationStudio, { model });
    await tab('results');
    expect(text('studio-stale')).toContain('out of date');
    expect(text('studio-not-validated')).toContain('not validated');
    expect(screen.getByTestId<HTMLButtonElement>('studio-save-calibration').disabled).toBe(true);
  });

  it('sends each change as a command with the revision it was made for', async () => {
    await calibrated();
    render(CalibrationStudio, { model });
    await fireEvent.click(screen.getByTestId('studio-use-view'));
    await waitFor(() => expect(backend.studio.callsTo('edit')).toHaveLength(1));
    expect(backend.studio.callsTo('edit')[0]).toEqual([[{ type: 'use_view', view: 'plane', used: false, reason: '' }], 5]);
    // A feature is picked in the picture and left out.
    const [x, y] = model.studio.current!.positions[3]!;
    await model.studio.press([x + 1, y], 5);
    expect(model.studio.feature).toBe(model.studio.current!.features[3]);
    await model.studio.press([x + 400, y], 5);
    expect(model.studio.feature).toBeNull();
    await model.studio.press([x, y], 5);
    await fireEvent.click(await screen.findByTestId('studio-exclude-feature'));
    await waitFor(() => expect(backend.studio.callsTo('edit')).toHaveLength(2));
    expect(backend.studio.callsTo('edit')[1]).toEqual([[{ type: 'exclude_features', view: 'plane', features: [model.studio.current!.features[3]], reason: '' }], 6]);
  });

  it('builds the target from a method, asking for what has no default', async () => {
    await model.studio.enter();
    render(CalibrationStudio, { model });
    await fireEvent.click(screen.getByTestId('studio-describe-target'));
    const apply = screen.getByTestId<HTMLButtonElement>('studio-make-target-apply');
    expect(apply.disabled).toBe(true);
    expect(apply.title).toMatch(/still needed: .+/);
  });

  it('measures what was pointed at, with its uncertainty, what is not in it, and the verdict', async () => {
    await calibrated();
    render(CalibrationStudio, { model });
    await tab('measure');
    await fireEvent.click(screen.getByTestId('studio-measure-distance'));
    await fireEvent.input(screen.getByTestId('studio-sigma'), { target: { value: '0.1' } });
    await fireEvent.input(screen.getByTestId('studio-lower'), { target: { value: '10' } });
    await model.studio.press([150, 120], 5);
    expect(backend.studio.callsTo('measure')).toHaveLength(0);
    await model.studio.press([300, 200], 5);
    expect(backend.studio.callsTo('measure')[0]?.[0]).toMatchObject({
      tool: 'distance', points: [[150, 120], [300, 200]], sigma: 0.1, lower: 10, upper: null, extrapolate: false,
    });
    await waitFor(() => expect(text('studio-tried-1-value')).toBe('35.709 ± 0.059 mm'));
    expect(text('studio-tried-1-outcome')).toBe('pass');
    expect(text('studio-tried-1')).toContain('Not evaluated: dimensions of the calibration target');
  });

  it('shows why there is no value instead of one', async () => {
    await calibrated();
    backend.studio.measurement = { ...studioFixtures.measurement(), status: 'outside', value: null, reason: 'outside-calibration: not there' };
    render(CalibrationStudio, { model });
    await tab('measure');
    model.studio.setTool('distance');
    await model.studio.press([1, 1], 5);
    await model.studio.press([2, 2], 5);
    await waitFor(() => expect(text('studio-tried-1')).toContain('outside: outside-calibration: not there'));
    expect(screen.queryByTestId('studio-tried-1-value')).toBeNull();
  });

  it('replaces an existing file only on a yes', async () => {
    await calibrated();
    backend.savePath = 'plane.ovcalib.json';
    backend.confirmAnswer = false;
    backend.studio.failures.set('saveCalibration', { kind: 'resource-exists', message: 'exists', diagnostics: [] });
    const about = { name: '', author: '', created: '', notes: '', height: '', height_uncertainty: '' };
    await model.studio.saveCalibration(about);
    expect(backend.studio.callsTo('saveCalibration')).toHaveLength(1);
    expect(model.studio.saved).toBeNull();
    backend.confirmAnswer = true;
    backend.studio.failures.set('saveCalibration', { kind: 'resource-exists', message: 'exists', diagnostics: [] });
    await model.studio.saveCalibration(about);
    expect(backend.studio.callsTo('saveCalibration').at(-1)?.[2]).toBe(true);
    expect(model.studio.saved?.reference).toBe('plane@1');
  });

  it('asks how well a part height is known, and sends both', async () => {
    await calibrated();
    backend.savePath = 'top.ovcalib.json';
    render(CalibrationStudio, { model });
    await tab('results');
    expect(screen.queryByTestId('studio-about-height-uncertainty')).toBeNull();
    await fireEvent.input(screen.getByTestId('studio-about-height'), { target: { value: '5 mm' } });
    await fireEvent.input(screen.getByTestId('studio-about-height-uncertainty'), { target: { value: '0.1 mm' } });
    await fireEvent.click(screen.getByTestId('studio-save-calibration'));
    await waitFor(() => expect(backend.studio.callsTo('saveCalibration')).toHaveLength(1));
    expect(backend.studio.callsTo('saveCalibration')[0]?.[1]).toMatchObject({ height: '5 mm', height_uncertainty: '0.1 mm' });
  });

  it('shows an error with its code and keeps the state', async () => {
    await calibrated();
    render(CalibrationStudio, { model });
    backend.studio.failures.set('edit', { kind: 'stale-revision', message: 'changed meanwhile', diagnostics: [] });
    await model.studio.edit({ type: 'remove_views', views: ['plane'] });
    await waitFor(() => expect(text('studio-error')).toContain('[stale-revision]'));
    expect(model.studio.view?.views).toHaveLength(2);
  });
});
