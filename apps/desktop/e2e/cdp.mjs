// A minimal Chrome DevTools Protocol client for driving the application's
// web view (WebView2 on Windows) in end-to-end tests. Uses only Node's
// built-in `fetch` and `WebSocket`; no dependencies.

export async function connect(port, { timeoutMs = Number(process.env.OV_E2E_CONNECT_MS ?? 20_000) } = {}) {
  const deadline = Date.now() + timeoutMs;
  let target;
  while (!target) {
    try {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      target = targets.find((t) => t.type === 'page');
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
  socket.addEventListener('message', (event) => {
    const message = JSON.parse(event.data);
    const waiter = pending.get(message.id);
    if (!waiter) return;
    pending.delete(message.id);
    if (message.error) waiter.reject(new Error(message.error.message));
    else waiter.resolve(message.result);
  });

  function send(method, params = {}) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ id, method, params }));
    });
  }

  // The same layout on every machine: hosted runners have smaller screens
  // than the window asks for, which pushed nodes of larger graphs out of
  // view. OV_E2E_VIEWPORT=none keeps the window's own size.
  const viewport = process.env.OV_E2E_VIEWPORT ?? '1440x900';
  if (viewport !== 'none') {
    const [width, height] = viewport.split('x').map(Number);
    await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  }

  /** Evaluates an expression in the page and returns its JSON value. */
  async function evaluate(expression) {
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
  const pause = (ms) => evaluate(`new Promise((resolve) => setTimeout(resolve, ${ms}))`);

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

  async function click(selector) {
    let { x, y } = await centre(selector);
    let hit = await hitAt(selector, x, y);
    if (!hit.ok && hit.inCanvas && selector !== '.svelte-flow__controls-fitview') {
      // A node outside the visible part of the canvas: show the whole graph.
      await click('.svelte-flow__controls-fitview');
      await pause(300);
      ({ x, y } = await centre(selector));
      hit = await hitAt(selector, x, y);
    }
    // Only checked on the canvas: elsewhere a target may let the pointer
    // through to what it labels (pointer-events: none) and still work.
    if (!hit.ok && hit.inCanvas) {
      throw new Error(`a click on ${selector} at (${Math.round(x)}, ${Math.round(y)}) would hit ${hit.hit} (viewport ${hit.viewport})`);
    }
    await mouse('mouseMoved', x, y, { buttons: 0 });
    await mouse('mousePressed', x, y);
    await mouse('mouseReleased', x, y);
  }

  /**
   * Presses and releases from one point to another in small steps.
   * `whileHeld`, if given, runs before the button is released.
   */
  async function drag(from, to, steps = 8, whileHeld = null) {
    // Arrive like a real pointer would: scripted input otherwise jumps here
    // from wherever the last click was, and the canvas takes a press that
    // follows such a jump for a drag at its edge and starts auto-panning.
    // Also give the canvas time to re-measure nodes that have just changed.
    await pause(150);
    await mouse('mouseMoved', from.x - 6, from.y - 6, { buttons: 0 });
    await mouse('mouseMoved', from.x, from.y, { buttons: 0 });
    await pause(50);
    await mouse('mousePressed', from.x, from.y);
    await pause(50);
    for (let i = 1; i <= steps; i++) {
      await mouse('mouseMoved', from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps);
    }
    // Let the page process the last move (drop-target detection) before releasing.
    await mouse('mouseMoved', to.x, to.y);
    await pause(50);
    // Lets a scenario look at the page while the button is still down.
    if (whileHeld) await whileHeld();
    await mouse('mouseReleased', to.x, to.y);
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

  async function screenshot() {
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    return Buffer.from(data, 'base64');
  }

  return { send, evaluate, waitFor, centre, click, drag, key, fill, mouse, wheel, pause, screenshot, close: () => socket.close() };
}
