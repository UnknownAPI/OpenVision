// The interaction playground: the components of the application, with the
// answers of the test backend, for developers. One behaviour at a time, in one
// frame or in two side by side to compare a change with what was there (theme,
// density, reduced motion or another build of the page). Built only from bench/,
// never part of the application.
import './app.css';

/** A behaviour, the page that shows it and what to do there. */
export type Behaviour = { id: string; name: string; page: string; try: string };

export const BEHAVIOURS: Behaviour[] = [
  { id: 'tray', name: 'Node tray dragging', page: 'page=window&empty=1', try: 'Open the node library (Tab) and drag a node onto the graph.' },
  { id: 'placing', name: 'Node placement', page: 'page=window', try: 'Double-click empty graph space, type "invert", press Enter.' },
  { id: 'wires', name: 'Wire connections', page: 'page=window', try: 'Drag from an output to an input; let go in empty space for the node library.' },
  { id: 'snapping', name: 'Magnetic snapping', page: 'page=window', try: 'Drag a wire near an input: it is drawn to the nearest compatible one.' },
  { id: 'selection', name: 'Graph selection', page: 'page=window', try: 'Drag a box in empty space; Ctrl+click adds a node; the bar shows what can be done.' },
  { id: 'panels', name: 'Panel transitions', page: 'page=window&work=nested', try: 'Ctrl+B and Ctrl+J show and hide the panels; the graph keeps its place.' },
  { id: 'docking', name: 'Docking', page: 'page=window', try: 'Drag the grips between the sheets; double-click one to reset it.' },
  { id: 'tabs', name: 'Tab movement', page: 'page=window', try: 'Open a second workflow from the explorer and drag its tab.' },
  { id: 'palette', name: 'Command palette', page: 'page=window', try: 'Ctrl+Shift+P, type a few letters, Enter.' },
  { id: 'properties', name: 'Property editors', page: 'page=window', try: 'Choose a node: its properties open on the right.' },
  { id: 'scrubbing', name: 'Numeric scrubbing', page: 'page=window', try: 'Pull the grip at the left of a number; Shift ten times as far, Alt a tenth.' },
  { id: 'roi', name: 'ROI editing', page: 'page=window&picture=1', try: 'Choose a shape in the image and pull its handles.' },
  { id: 'mask', name: 'Mask painting', page: 'page=annotate', try: 'Choose the brush (B) and paint; [ and ] change its size.' },
  { id: 'menus', name: 'Menus', page: 'page=window', try: 'Right-click a node, the graph and a wire.' },
  { id: 'tooltips', name: 'Tooltips', page: 'page=window', try: 'Rest the pointer on a port or a button of the bars.' },
  { id: 'notifications', name: 'Notifications', page: 'page=window&work=failed', try: 'Run (F5): the failure is told in the bar and in Problems.' },
  { id: 'empty', name: 'Empty states', page: 'page=window&empty=1', try: 'A window without a workflow: what it offers.' },
  { id: 'loading', name: 'Loading states', page: 'page=samples', try: 'Scroll the samples quickly: pictures come as they are made.' },
  { id: 'light', name: 'Light theme', page: 'page=window&theme=light', try: 'Everything above, in the light theme.' },
  { id: 'dark', name: 'Dark theme', page: 'page=window&theme=dark', try: 'Everything above, in the dark theme.' },
  { id: 'density', name: 'Compact density', page: 'page=window', try: 'Compare with "Comfortable" on the other side.' },
  { id: 'motion', name: 'Reduced-motion mode', page: 'page=window', try: 'Compare with "Reduced motion" on the other side: nothing moves by itself.' },
];

type Side = { theme: '' | 'light' | 'dark'; density: 'compact' | 'comfortable'; motion: '' | 'still'; build: string };

/** The address of one frame: the page of the behaviour with what its side asks for. */
export function address(behaviour: Behaviour, side: Side): string {
  const query = new URLSearchParams(behaviour.page);
  if (side.theme) query.set('theme', side.theme);
  if (side.density === 'comfortable') query.set('density', 'comfortable');
  if (side.motion) query.set('motion', side.motion);
  return `${side.build || './index.html'}?${query}`;
}

function start(root: HTMLElement) {
  const sides: Side[] = [
    { theme: '', density: 'compact', motion: '', build: '' },
    { theme: '', density: 'compact', motion: '', build: '' },
  ];
  let chosen = BEHAVIOURS[0]!;
  let both = false;
  root.style.cssText = 'display:grid;grid-template-columns:15rem 1fr;height:100vh;font:12px Geist, system-ui, sans-serif';
  const list = document.createElement('nav');
  list.setAttribute('aria-label', 'Behaviours');
  list.style.cssText = 'overflow:auto;padding:8px;border-right:1px solid #8884';
  const main = document.createElement('main');
  main.style.cssText = 'display:flex;flex-direction:column;min-width:0';
  root.append(list, main);
  const draw = () => {
    list.replaceChildren(
      ...BEHAVIOURS.map((b) => {
        const button = document.createElement('button');
        button.textContent = b.name;
        button.dataset.testid = `behaviour-${b.id}`;
        button.setAttribute('aria-current', String(b === chosen));
        button.style.cssText = `display:block;width:100%;text-align:left;padding:4px 8px;border-radius:6px;border:0;background:${b === chosen ? '#8883' : 'transparent'};color:inherit;font:inherit;cursor:pointer`;
        button.onclick = () => ((chosen = b), draw());
        return button;
      }),
    );
    const head = document.createElement('header');
    head.style.cssText = 'display:flex;gap:12px;align-items:center;padding:8px 12px;border-bottom:1px solid #8884';
    head.innerHTML = `<strong>${chosen.name}</strong><span style="opacity:.7">${chosen.try}</span><label style="margin-left:auto"><input type="checkbox" data-testid="compare" ${both ? 'checked' : ''}> Compare side by side</label>`;
    head.querySelector('input')!.onchange = (e) => ((both = (e.target as HTMLInputElement).checked), draw());
    const frames = document.createElement('div');
    frames.style.cssText = 'display:flex;flex:1;min-height:0';
    for (const [n, side] of sides.slice(0, both ? 2 : 1).entries()) {
      const column = document.createElement('section');
      column.setAttribute('aria-label', n === 0 ? 'First' : 'Second');
      column.style.cssText = 'display:flex;flex-direction:column;flex:1;min-width:0;border-left:1px solid #8884';
      const bar = document.createElement('div');
      bar.style.cssText = 'display:flex;gap:8px;padding:4px 8px;align-items:center';
      bar.innerHTML = `
        <select data-testid="theme-${n}" aria-label="Theme"><option value="">Theme of the page</option><option value="light">Light</option><option value="dark">Dark</option></select>
        <select data-testid="density-${n}" aria-label="Density"><option value="compact">Compact</option><option value="comfortable">Comfortable</option></select>
        <label><input type="checkbox" data-testid="motion-${n}"> Reduced motion</label>
        <input data-testid="build-${n}" aria-label="Page to load" placeholder="./index.html (another build: ./dist-before/index.html)" style="flex:1;min-width:8rem">`;
      const [theme, density] = bar.querySelectorAll('select');
      const [motion, build] = bar.querySelectorAll('input');
      theme!.value = side.theme;
      density!.value = side.density;
      motion!.checked = side.motion === 'still';
      build!.value = side.build;
      theme!.onchange = () => ((side.theme = theme!.value as Side['theme']), draw());
      density!.onchange = () => ((side.density = density!.value as Side['density']), draw());
      motion!.onchange = () => ((side.motion = motion!.checked ? 'still' : ''), draw());
      build!.onchange = () => ((side.build = build!.value.trim()), draw());
      const frame = document.createElement('iframe');
      frame.title = `${chosen.name}, ${n === 0 ? 'first' : 'second'}`;
      frame.dataset.testid = `frame-${n}`;
      frame.src = address(chosen, side);
      frame.style.cssText = 'flex:1;border:0;width:100%';
      column.append(bar, frame);
      frames.append(column);
    }
    main.replaceChildren(head, frames);
  };
  draw();
}

const root = document.getElementById('playground');
if (root) start(root);
