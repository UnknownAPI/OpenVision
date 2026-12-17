/**
 * Everything that scrolls fades out at an edge where more is hidden, and is
 * sharp at an edge where nothing more comes (docs/ux/design-system.md).
 *
 * One mechanism for the whole window, so no component has to remember it: a
 * scroll area is found by its computed `overflow` when it appears or its
 * classes change, marked with `data-fade`, and told through four numbers
 * (`--ov-fade-*`, 1 = sharp, 0 = faded) which of its edges hide something.
 * The mask itself is in `app.css`. The numbers are written only when an edge
 * changes, never at every scrolled pixel. Fields that are written in
 * (`textarea`) keep their own look; the graph and the picture do not scroll.
 */

const SCROLLS = /^(auto|scroll)$/;
/** Elements that could be scroll areas by their classes; anything else is found when it scrolls. */
const CANDIDATES = '[class*="overflow-"]';
const NOT = 'textarea, input, select, [data-no-fade]';

type Edges = { top: boolean; bottom: boolean; left: boolean; right: boolean; gutter: number; bt: number; bb: number; bl: number; br: number };

/** Which way an element scrolls, by its computed style: '' for none. */
export function scrollAxes(element: Element): '' | 'x' | 'y' | 'xy' {
  if (!(element instanceof HTMLElement) || element.matches(NOT)) return '';
  const style = getComputedStyle(element);
  const x = SCROLLS.test(style.overflowX);
  const y = SCROLLS.test(style.overflowY);
  return x && y ? 'xy' : y ? 'y' : x ? 'x' : '';
}

/** What is hidden past each edge of a scroll area, with a pixel of slack for fractional scrolling. */
export function hiddenEdges(element: HTMLElement): Edges {
  const { scrollTop, scrollLeft, scrollHeight, scrollWidth, clientHeight, clientWidth } = element;
  const style = getComputedStyle(element);
  const px = (v: string) => Number.parseFloat(v) || 0;
  const [bt, bb, bl, br] = [px(style.borderTopWidth), px(style.borderBottomWidth), px(style.borderLeftWidth), px(style.borderRightWidth)];
  return {
    top: scrollTop > 1,
    bottom: scrollTop + clientHeight < scrollHeight - 1,
    left: Math.abs(scrollLeft) > 1,
    right: Math.abs(scrollLeft) + clientWidth < scrollWidth - 1,
    // A scroll bar stays sharp: what is still to come is said by the fade, where it is is said by the bar.
    gutter: Math.max(0, element.offsetWidth - clientWidth - bl - br),
    bt,
    bb,
    bl,
    br,
  };
}

const written = new WeakMap<HTMLElement, string>();

/**
 * Writes what an area hides into its style, only when that changed. An axis
 * whose content fits gets no mask: a computed `overflow-x: auto` is often only
 * the consequence of `overflow-y: auto`.
 */
export function mark(element: HTMLElement, may: 'x' | 'y' | 'xy'): void {
  const e = hiddenEdges(element);
  const x = may.includes('x') && element.scrollWidth > element.clientWidth + 1;
  const y = may.includes('y') && element.scrollHeight > element.clientHeight + 1;
  const axes = x && y ? 'xy' : y ? 'y' : x ? 'x' : 'none';
  const key = `${axes}${+e.top}${+e.bottom}${+e.left}${+e.right}/${e.gutter}/${e.bt},${e.bb},${e.bl},${e.br}`;
  if (written.get(element) === key) return;
  written.set(element, key);
  element.dataset.fade = axes;
  const s = element.style;
  s.setProperty('--ov-fade-top', e.top ? '0' : '1');
  s.setProperty('--ov-fade-bottom', e.bottom ? '0' : '1');
  s.setProperty('--ov-fade-left', e.left ? '0' : '1');
  s.setProperty('--ov-fade-right', e.right ? '0' : '1');
  s.setProperty('--ov-fade-gutter', `${e.gutter}px`);
  s.setProperty('--ov-fade-bt', `${e.bt}px`);
  s.setProperty('--ov-fade-bb', `${e.bb}px`);
  s.setProperty('--ov-fade-bl', `${e.bl}px`);
  s.setProperty('--ov-fade-br', `${e.br}px`);
}

function unmark(element: HTMLElement): void {
  if (!written.has(element)) return;
  written.delete(element);
  delete element.dataset.fade;
  for (const name of ['top', 'bottom', 'left', 'right', 'gutter', 'bt', 'bb', 'bl', 'br']) element.style.removeProperty(`--ov-fade-${name}`);
}

/** Starts the fades for a document; returns what stops them. */
export function fadeScrolling(document: Document): () => void {
  const view = document.defaultView;
  if (!view || typeof ResizeObserver === 'undefined' || typeof MutationObserver === 'undefined') return () => {};
  const areas = new Set<HTMLElement>();
  const dirty = new Set<HTMLElement>();
  const looked = new Set<Element>();
  let frame = 0;

  const flush = () => {
    frame = 0;
    for (const element of looked) {
      if (!(element instanceof HTMLElement) || !element.isConnected) continue;
      const axes = scrollAxes(element);
      if (axes) {
        if (!areas.has(element)) {
          areas.add(element);
          sizes.observe(element);
        }
        dirty.add(element);
      } else if (areas.has(element)) {
        areas.delete(element);
        sizes.unobserve(element);
        unmark(element);
      }
    }
    looked.clear();
    for (const element of dirty) {
      if (!element.isConnected) {
        areas.delete(element);
        sizes.unobserve(element);
        continue;
      }
      const axes = scrollAxes(element);
      if (axes) mark(element, axes);
    }
    dirty.clear();
  };
  const soon = () => {
    if (frame === 0) frame = view.requestAnimationFrame(flush);
  };
  const look = (root: Element) => {
    if (root.matches(CANDIDATES)) looked.add(root);
    for (const element of root.querySelectorAll(CANDIDATES)) looked.add(element);
    soon();
  };
  /** The scroll areas around something that changed may now hide more or less. */
  const around = (node: Node | null) => {
    const from = node instanceof Element ? node : (node?.parentElement ?? null);
    for (let area = from?.closest<HTMLElement>('[data-fade]') ?? null; area; area = area.parentElement?.closest<HTMLElement>('[data-fade]') ?? null) dirty.add(area);
    soon();
  };

  const sizes = new ResizeObserver((entries) => {
    for (const entry of entries) if (entry.target instanceof HTMLElement) dirty.add(entry.target);
    soon();
  });
  const changes = new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === 'attributes') {
        // Classes change all the time (a choice, a hover): only those that could scroll are looked at.
        const target = record.target;
        if (target instanceof HTMLElement && (areas.has(target) || target.matches(CANDIDATES))) {
          looked.add(target);
          soon();
        }
        continue;
      }
      for (const node of record.addedNodes) if (node instanceof Element) look(node);
      around(record.target);
    }
  });
  // Anything that scrolls is a scroll area, also one no class announced.
  const scrolled = (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    if (!areas.has(target)) looked.add(target);
    else dirty.add(target);
    soon();
  };
  const all = () => {
    for (const element of areas) dirty.add(element);
    soon();
  };

  look(document.documentElement);
  changes.observe(document.documentElement, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['class'] });
  document.addEventListener('scroll', scrolled, { capture: true, passive: true });
  view.addEventListener('resize', all);
  void document.fonts?.ready.then(all);
  return () => {
    if (frame !== 0) view.cancelAnimationFrame(frame);
    changes.disconnect();
    sizes.disconnect();
    document.removeEventListener('scroll', scrolled, { capture: true });
    view.removeEventListener('resize', all);
    for (const element of areas) unmark(element);
    areas.clear();
  };
}
