// Opens built web pages of this repository (prototypes, components alone) in a
// browser without a window. Never the application: that needs `app.mjs` and CI.
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';
import { connect } from './cdp.mjs';

const KINDS = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.bin': 'application/octet-stream' };

/** Serves `folder`, opens the browser and calls `does(page, site)`. OV_BROWSER names another browser. */
export async function inBrowser(folder, port, does) {
  const browser = [process.env.OV_BROWSER, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find((p) => p && existsSync(p));
  if (!browser) throw new Error('no browser found; name one in OV_BROWSER');
  if (!existsSync(join(folder, 'index.html'))) throw new Error(`${folder} is not built`);
  const server = createServer((request, answer) => {
    const path = new URL(request.url, 'http://x').pathname;
    const file = join(folder, path === '/' ? 'index.html' : path.replaceAll('..', ''));
    if (!existsSync(file)) return answer.writeHead(404).end();
    answer.writeHead(200, { 'content-type': KINDS[extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file));
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const profile = mkdtempSync(join(tmpdir(), 'ov-pages-'));
  const running = spawn(browser, ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--hide-scrollbars', '--window-size=1440,900', 'about:blank'], { stdio: 'ignore' });
  try {
    const page = await connect(port, { application: false });
    await page.send('Page.enable');
    const given = await does(page, `http://127.0.0.1:${server.address().port}`);
    page.close();
    return given;
  } finally {
    running.kill();
    server.close();
    await new Promise((done) => setTimeout(done, 600));
    try { rmSync(profile, { recursive: true, force: true }); } catch { /* the browser still holds a file */ }
  }
}
