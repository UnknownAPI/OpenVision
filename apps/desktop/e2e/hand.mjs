// A hand for scenarios: the pointer goes from where it is to where it is sent,
// at the pace of a person, instead of being there at once. What is filmed can
// then be followed, and what depends on movements between a press and a release
// is tried with many of them.

export function handOf(page, start = { x: 700, y: 450 }) {
  const hand = { ...start, held: false, modifiers: 0 };
  const send = (type, more = {}) => page.mouse(type, hand.x, hand.y, { modifiers: hand.modifiers, buttons: hand.held ? 1 : 0, button: hand.held || type !== 'mouseMoved' ? 'left' : 'none', ...more });
  async function go(to, ms = 450) {
    const from = { x: hand.x, y: hand.y };
    const steps = Math.max(3, Math.round(ms / 16));
    const began = performance.now();
    for (let i = 1; i <= steps; i++) {
      const t = i / steps;
      const s = t * t * (3 - 2 * t);
      hand.x = from.x + (to.x - from.x) * s;
      hand.y = from.y + (to.y - from.y) * s;
      await send('mouseMoved');
      const ahead = began + ms * t - performance.now();
      if (ahead > 0) await page.pause(ahead);
    }
    await page.pause(60);
  }
  async function press() {
    hand.held = true;
    await send('mousePressed');
    await page.pause(60);
  }
  async function release() {
    hand.held = false;
    await send('mouseReleased');
    await page.pause(60);
  }
  return {
    at: hand,
    go,
    press,
    release,
    tap: async (to, ms) => {
      await go(to, ms);
      await press();
      await release();
    },
    drag: async (from, to, ms = 600) => {
      await go(from);
      await press();
      await go(to, ms);
      await release();
    },
    /** While `modifiers` (8: Shift, 2: Ctrl) are held. */
    holding: async (modifiers, act) => {
      hand.modifiers = modifiers;
      try {
        return await act();
      } finally {
        hand.modifiers = 0;
      }
    },
  };
}
