// Records what a page shows while something happens, as frames with their
// times. The pointer is not part of what the browser draws for a recording,
// so a mark stands where the page was told the pointer is.
//
// A recording shows what happens and in which order. It measures nothing: to
// record costs time itself, the rate of frames is that of the recording, and
// a picture that stands still is shortened to two seconds.
//
// `OV_E2E_RECORD=<folder>` records every scenario from its first connection
// (`cdp.mjs`), one folder for each; `encode.sh` makes films of them.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const MARK = `(() => {
  if (document.getElementById('film-pointer')) return;
  const mark = document.createElement('div');
  mark.id = 'film-pointer';
  mark.style.cssText = 'position:fixed;left:0;top:0;z-index:2147483647;pointer-events:none;width:22px;height:22px;transform:translate(-100px,-100px)';
  mark.innerHTML = '<svg width="22" height="22" viewBox="0 0 22 22"><path d="M3 2 L3 17 L7 13.4 L9.8 19.4 L12.4 18.2 L9.7 12.4 L15 12 Z" fill="#fff" stroke="#000" stroke-width="1.2"/></svg>';
  document.documentElement.append(mark);
  const at = (e) => { mark.style.transform = 'translate(' + (e.clientX - 3) + 'px,' + (e.clientY - 2) + 'px)'; mark.style.filter = e.buttons ? 'drop-shadow(0 0 5px #3b82f6)' : ''; };
  for (const name of ['pointermove', 'pointerdown', 'pointerup', 'dragover']) addEventListener(name, at, { capture: true, passive: true });
})()`;

/** A still picture stands no longer than this in a recording, in seconds. */
const LONGEST = 2;

/** Records into `folder` from now on; what it gives back ends that. */
export async function record(page, folder) {
  mkdirSync(folder, { recursive: true });
  await page.send('Page.enable');
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `addEventListener('DOMContentLoaded', () => ${MARK})` });
  await page.evaluate(MARK);
  const times = [];
  const name = (i) => `${String(i).padStart(5, '0')}.jpg`;
  const off = page.on('Page.screencastFrame', ({ data, metadata, sessionId }) => {
    writeFileSync(join(folder, name(times.length)), Buffer.from(data, 'base64'));
    times.push(metadata.timestamp);
    void page.send('Page.screencastFrameAck', { sessionId }).catch(() => undefined);
  });
  let written = false;
  /** The list ffmpeg reads: every picture with how long it stood. */
  const list = () => {
    if (written || times.length === 0) return;
    written = true;
    const ended = Date.now() / 1000;
    const lines = times.flatMap((at, i) => [`file ${name(i)}`, `duration ${Math.min(LONGEST, Math.max(0.001, (times[i + 1] ?? ended) - at)).toFixed(4)}`]);
    writeFileSync(join(folder, 'frames.ffconcat'), `${['ffconcat version 1.0', ...lines, `file ${name(times.length - 1)}`].join('\n')}\n`);
    console.log(`  recorded ${times.length} frames in ${folder}`);
  };
  process.once('exit', list);
  await page.send('Page.startScreencast', { format: 'jpeg', quality: 82, everyNthFrame: 1 });
  return async () => {
    await page.send('Page.stopScreencast').catch(() => undefined);
    off();
    list();
    process.off('exit', list);
  };
}

/** Records while `does` runs; gives back what that gives. */
export async function filmed(page, folder, does) {
  const stop = await record(page, folder);
  try {
    return await does();
  } finally {
    await stop();
  }
}
