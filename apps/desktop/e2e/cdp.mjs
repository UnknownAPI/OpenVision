// A minimal Chrome DevTools Protocol client for driving the application's
// web view (WebView2 on Windows) in end-to-end tests. Uses only Node's
// built-in `fetch` and `WebSocket`; no dependencies.

import { basename, join } from 'node:path';
import { record } from './film.mjs';

let films = 0;

/**
 * `application: false` for a page that is not the application's window.
 * `not`: ids of pages of an earlier window, which are never taken for the
 * new one (the page of a window that ended can still be listed).
 */
export async function connect(port, { timeoutMs = Number(process.env.OV_E2E_CONNECT_MS ?? 20_000), application = true, not = [] } = {}) {
  const deadline = Date.now() + timeoutMs;
  let target;
  while (!target) {
    try {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      target = targets.find((t) => t.type === 'page' && !not.includes(t.id));
    } catch {
      // The web view is not listening yet.
    }
    if (!target) {
      if (Date.now() > deadline) throw new Error(`no web view on port ${port} after ${timeoutMs} ms`);
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }

  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true });
    socket.addEventListener('error', reject, { once: true });
  });

  let nextId = 1;
  const pending = new Map();
  const listeners = new Map();
  const heardAlways = new Map();
  socket.addEventListener('message', (event) => {
    const message = JSON.parse(event.data);
    if (message.method) {
      const heard = listeners.get(message.method);
      listeners.delete(message.method);
      heard?.(message.params);
      heardAlways.get(message.method)?.(message.params);
    }
    const waiter = pending.get(message.id);
    if (!waiter) return;
    pending.delete(message.id);
    if (message.error) waiter.reject(new Error(message.error.message));
    else waiter.resolve(message.result);
  });
  // A closed connection (the web view went away) fails what is waiting,
  // instead of leaving the scenario waiting for an answer that never comes.
  let closed = null;
  socket.addEventListener('close', (event) => {
    closed = new Error(`the web view closed the DevTools connection (code ${event.code})`);
    for (const waiter of pending.values()) waiter.reject(closed);
    pending.clear();
  });

  function send(method, params = {}) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      if (closed) return reject(closed);
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  // The same layout on every machine: hosted runners have smaller screens
  // than the window asks for, which pushed nodes of larger graphs out of
  // view. OV_E2E_VIEWPORT=none keeps the window's own size.
  //
  // The device scale factor is 1 by default, so that results do not depend
  // on the machine's display scaling. OV_E2E_SCALE=2 emulates a ratio of 2;
  // OV_E2E_SCALE=native keeps the ratio the web view gets from the system
  // (read `window.devicePixelRatio`: system scaling does not decide it alone).
  const viewport = process.env.OV_E2E_VIEWPORT ?? '1440x900';
  const scale = process.env.OV_E2E_SCALE ?? '1';
  const size = viewport === 'none' ? { width: 0, height: 0 } : Object.fromEntries(viewport.split('x').map(Number).map((n, i) => [i ? 'height' : 'width', n]));
  await emulate({ ...size, scale });
  if (application) {
    await started();
    // Problems, results and timings are put away until one wants them; most
    // scenarios read them after a run, so they are opened as a person does.
    if (await evaluate(`document.querySelector('[data-testid="lower-toggle"]')?.getAttribute('aria-expanded') === 'false'`)) await click('[data-testid="lower-toggle"]');
  }

  /**
   * Waits until the application has its catalog and document. A scenario
   * that began before would spend its own short waits on the start. A slow
   * start is said; one that never ends fails with what the page still waits
   * for, so that a hang is not taken for a slow machine.
   */
  async function started(limit = Number(process.env.OV_E2E_START_MS ?? 60_000)) {
    const begun = Date.now();
    const loaded = `document.querySelector('[data-testid="document-path"]')?.dataset.loaded === 'true'`;
    // Where the time went: the page itself, its files, or the answers of the
    // backend (requests to ipc.localhost), in ms since the page began.
    const timeline = () => evaluate(`JSON.stringify({
      ready: document.readyState,
      mounted: !!document.querySelector('[data-testid="document-path"]'),
      since: Math.round(performance.now()),
      interactive: Math.round(performance.getEntriesByType('navigation')[0]?.domInteractive ?? 0),
      requests: performance.getEntriesByType('resource').map((e) => [e.name.slice(0, 80), Math.round(e.startTime), Math.round(e.responseEnd)]).slice(-12),
    })`);
    for (;;) {
      if (await evaluate(loaded)) break;
      if (Date.now() - begun > limit) {
        const state = await timeline();
        throw new Error(`the application did not load its document within ${limit} ms: ${state}`);
      }
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    const took = Date.now() - begun;
    if (took > 3000) console.log(`  note: the application took ${took} ms to load its document: ${await timeline()}`);
  }

  /**
   * Sets the page's size in CSS pixels (0 × 0: the window's own) and its
   * device scale factor: a number, or 'native' for the system's.
   */
  async function emulate({ width = 0, height = 0, scale: factor = '1' } = {}) {
    const deviceScaleFactor = factor === 'native' ? 0 : Number(factor);
    if (width === 0 && height === 0 && deviceScaleFactor === 0) await send('Emulation.clearDeviceMetricsOverride');
    else await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor, mobile: false });
  }

  /** Evaluates an expression in the page and returns its JSON value. */
  async function evaluate(given) {
    // While the pointer rests on a thing its title waits in `data-title` (src/lib/shell/Tips.svelte).
    const expression = given.replace(/\[title=((?:\\*["']).*?["'])\]/g, ':is([title=$1],[data-title=$1])');
    const result = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) {
      const details = result.exceptionDetails;
      throw new Error(details.exception?.description ?? details.text);
    }
    return result.result.value;
  }

  /** Polls `expression` until it is truthy and returns that value. */
  async function waitFor(expression, description = expression, waitMs = 10_000) {
    const end = Date.now() + waitMs;
    for (;;) {
      const value = await evaluate(expression);
      if (value) return value;
      if (Date.now() > end) throw new Error(`timed out waiting for ${description}`);
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }

  /** Centre of the first element matching `selector`, in viewport pixels. */
  async function centre(selector) {
    const point = await evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      if (!element) return null;
      // The graph canvas positions its content itself; scrolling it would move it.
      if (!element.closest('.svelte-flow')) element.scrollIntoView({ block: 'center', inline: 'center' });
      const box = element.getBoundingClientRect();
      return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
    })()`);
    if (!point) throw new Error(`no element matches ${selector}`);
    return point;
  }

  /** Waits on the page's own clock, so that its pending work has run. */
  function pause(ms) {
    return evaluate(`new Promise((resolve) => setTimeout(resolve, ${ms}))`);
  }

  async function mouse(type, x, y, extra = {}) {
    await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...extra });
  }

  /** A real mouse click, delivered through the browser's input pipeline. */
  /** What the pointer would hit at the centre of `selector`. */
  function hitAt(selector, x, y) {
    return evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      const hit = document.elementFromPoint(${x}, ${y});
      const describe = (e) => e ? e.tagName.toLowerCase() + (e.className && typeof e.className === 'string' ? '.' + e.className.trim().split(/\\s+/).slice(0, 3).join('.') : '') : 'nothing';
      return { ok: !!hit && (hit === element || element.contains(hit)), hit: describe(hit), inCanvas: !!element.closest('.svelte-flow'), viewport: innerWidth + 'x' + innerHeight };
    })()`);
  }

  /**
   * The centre of `selector` once it has stopped moving: a panel that is
   * still laying out (an inspector filling in what the backend returned)
   * would otherwise move the target away between measuring and clicking.
   */
  async function settledCentre(selector) {
    let point = await centre(selector);
    for (let i = 0; i < 10; i++) {
      await pause(50);
      const next = await centre(selector);
      if (Math.abs(next.x - point.x) < 0.5 && Math.abs(next.y - point.y) < 0.5) return next;
      point = next;
    }
    return point;
  }

  /**
   * Not in the window at all: it may be in a view of the panel that is not shown
   * (the inputs, the variables, the outputs). The views of the workflow are
   * looked through with the panel's own switch, as a person would.
   */
  async function inAView(selector) {
    const missing = () => evaluate(`document.querySelector(${JSON.stringify(selector)}) === null && document.querySelector('[data-testid="panel-view"]') !== null`);
    if (!(await missing())) return;
    for (const view of ['workflow', 'inputs', 'variables', 'outputs']) {
      await click('[data-testid="panel-view"]');
      await click(`[data-testid="view-${view}"]`);
      await pause(120);
      if (!(await missing())) return;
    }
  }

  /**
   * Opens what `selector` lies in, as a person does who looks for it: what can
   * be put away names the control that brings it back (`data-opener`).
   */
  async function reveal(selector) {
    await inAView(selector);
    for (let i = 0; i < 3; i++) {
      // Folded away in a part that says what it holds: its heading opens it.
      const heading = await evaluate(`(() => {
        const part = document.querySelector(${JSON.stringify(selector)})?.closest('details:not([open])');
        const heading = part?.querySelector(':scope > summary');
        if (!heading || heading.matches(${JSON.stringify(selector)}) || heading.querySelector(${JSON.stringify(selector)})) return null;
        heading.scrollIntoView({ block: 'nearest' });
        const r = heading.getBoundingClientRect();
        return r.width > 0 ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : null;
      })()`);
      if (heading) {
        await mouse('mouseMoved', heading.x, heading.y, { buttons: 0 });
        await mouse('mousePressed', heading.x, heading.y);
        await mouse('mouseReleased', heading.x, heading.y);
        await pause(50);
        continue;
      }
      const opener = await evaluate(`(() => {
        const element = document.querySelector(${JSON.stringify(selector)});
        // A list that is going away (.ov-popup.hidden, docs/ux/design-system.md#motion) is closed, though still seen for a moment.
        if (!element || (element.getClientRects().length > 0 && !element.closest('.ov-popup.hidden'))) return null;
        const id = element.closest('[data-opener]')?.dataset.opener;
        if (!id) return null;
        // One that stands in a list that is closed: the button that opens it.
        return document.querySelector('[data-testid="' + id + '"]') ? '[data-testid="' + id + '"]' : null;
      })()`);
      if (!opener) return;
      const [first, listed] = opener.split('] ');
      if (listed) {
        await click(`${first}]`);
        await click(`[data-view="${listed}"]`);
      } else await click(opener);
      await pause(50);
    }
  }

  async function click(selector) {
    await reveal(selector);
    let { x, y } = await settledCentre(selector);
    let hit = await hitAt(selector, x, y);
    if (!hit.ok && hit.inCanvas && selector !== '[data-testid="fit-view"]') {
      // A node outside the visible part of the canvas: show the whole graph, by its
      // button, or by its key where the bar has other tools in its place (several chosen).
      if (await evaluate(`document.querySelector('[data-testid="fit-view"]')?.checkVisibility() === true`)) await click('[data-testid="fit-view"]');
      else await key('0', { code: 'Digit0', keyCode: 48, modifiers: 2 });
      await pause(300);
      ({ x, y } = await centre(selector));
      hit = await hitAt(selector, x, y);
    }
    // Only checked on the canvas: elsewhere a target may let the pointer
    // through to what it labels (pointer-events: none) and still work.
    if (!hit.ok && hit.inCanvas) {
      throw new Error(`a click on ${selector} at (${Math.round(x)}, ${Math.round(y)}) would hit ${hit.hit} (viewport ${hit.viewport})`);
    }
    // Said, so that a step that then waits in vain can be told from one whose click never arrived.
    if (!hit.ok) console.log(`  note: a click on ${selector} at (${Math.round(x)}, ${Math.round(y)}) falls on ${hit.hit}`);
    await mouse('mouseMoved', x, y, { buttons: 0 });
    await mouse('mousePressed', x, y);
    await mouse('mouseReleased', x, y);
  }

  /**
   * Presses and releases from one point to another in small steps.
   * `whileHeld`, if given, runs before the button is released.
   */
  /** `modifiers`: held through the drag (CDP bits: 1 Alt, 2 Ctrl, 4 Meta, 8 Shift). */
  async function drag(from, to, steps = 8, whileHeld = null, modifiers = 0) {
    // Arrive like a real pointer would: scripted input otherwise jumps here
    // from wherever the last click was, and the canvas takes a press that
    // follows such a jump for a drag at its edge and starts auto-panning.
    // Also give the canvas time to re-measure nodes that have just changed.
    await pause(150);
    await mouse('mouseMoved', from.x - 6, from.y - 6, { buttons: 0 });
    await mouse('mouseMoved', from.x, from.y, { buttons: 0 });
    await pause(50);
    await mouse('mousePressed', from.x, from.y, { modifiers });
    await pause(50);
    for (let i = 1; i <= steps; i++) {
      await mouse('mouseMoved', from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps, { modifiers });
    }
    // Let the page process the last move (drop-target detection) before releasing.
    await mouse('mouseMoved', to.x, to.y, { modifiers });
    await pause(50);
    // Lets a scenario look at the page while the button is still down.
    if (whileHeld) await whileHeld();
    await mouse('mouseReleased', to.x, to.y, { modifiers });
    // The graph library swallows clicks until a zero-delay timer set on mouse
    // release has fired (so that a drag does not end in a click). Scripted
    // input is faster than that timer; wait for the same queue to drain.
    await pause(0);
  }

  async function key(name, { code = name, keyCode, modifiers = 0, text } = {}) {
    const base = { key: name, code, windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode, modifiers };
    await send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...base, text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
  }

  /** Holds a key down while `whileHeld` looks at the page; it repeats once, as a held key does. */
  async function holdKey(name, { code = name, keyCode }, whileHeld) {
    const base = { key: name, code, windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode, modifiers: 0 };
    await send('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...base });
    await send('Input.dispatchKeyEvent', { type: 'rawKeyDown', autoRepeat: true, ...base });
    try {
      return await whileHeld();
    } finally {
      await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
    }
  }

  /** Replaces the content of a text field and commits it with Enter. */
  async function fill(selector, value) {
    await click(selector);
    await evaluate(`document.querySelector(${JSON.stringify(selector)}).select()`);
    await send('Input.insertText', { text: value });
    await key('Enter', { keyCode: 13, text: '\r' });
  }

  /** A mouse wheel turn at (x, y); negative `deltaY` zooms in. */
  async function wheel(x, y, deltaY) {
    await mouse('mouseMoved', x, y, { buttons: 0 });
    // A wheel event dispatched right after the pointer arrived was dropped
    // on the runner now and then: let the move be processed first.
    await pause(100);
    await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY, buttons: 0 });
  }

  /** Every event of this name, until what it gives back is called. */
  function on(method, does) {
    heardAlways.set(method, does);
    return () => heardAlways.delete(method);
  }

  /** The next event of this name; ask before doing what causes it. */
  function next(method, waitMs = 10_000) {
    return new Promise((resolve, reject) => {
      const late = setTimeout(() => {
        listeners.delete(method);
        reject(new Error(`no ${method} within ${waitMs} ms`));
      }, waitMs);
      listeners.set(method, (params) => {
        clearTimeout(late);
        resolve(params);
      });
    });
  }

  async function screenshot() {
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    return Buffer.from(data, 'base64');
  }

  /** The centre of what one is about to drag: it is brought to light first. */
  async function find(selector) {
    await reveal(selector);
    return centre(selector);
  }

  const page = { target: target.id, send, next, on, evaluate, waitFor, centre: find, click, drag, key, fill, mouse, wheel, pause, screenshot, emulate, close: () => socket.close() };
  if (application && process.env.OV_E2E_RECORD) {
    films += 1;
    await record(page, join(process.env.OV_E2E_RECORD, `${basename(process.argv[1] ?? 'page', '.mjs')}${films > 1 ? `-${films}` : ''}`));
  }
  return page;
}
