// Smoke test for the noVNC viewer (plan 5.4 of the demo bundle epic). Run it inside the container, with the display,
// x11vnc and websockify up (for example `docker run ... shell`, then `node demo/image/tests/viewer-smoke.mjs`):
//
//   node vscode-sync-experiment/demo/image/tests/viewer-smoke.mjs [--url <viewer url>] [--shot <png path>]
//
// It starts an xterm with text on $DISPLAY (an empty openbox desktop is one flat color), opens the viewer URL in the
// image's headless Chromium, waits for noVNC's canvas, and asserts that the canvas has the Xvfb screen's size and more
// than 100 distinct colors. noVNC 1.3.0 gives its canvas no id, so the canvas is found as `#noVNC_container canvas`; it
// is the framebuffer itself, so it is not tainted and getImageData works (with resize=scale the CSS scales it, not the
// canvas's width and height).
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';

const args = process.argv.slice(2);
const opt = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
};
const port = process.env.NOVNC_PORT || '6080';
const url = opt('--url', `http://127.0.0.1:${port}/vnc.html?autoconnect=true&resize=scale&reconnect=true`);
const shot = opt('--shot', '/tmp/viewer-smoke.png');
const size = process.env.DISPLAY_SIZE || '1920x1200';
const [w, h] = size.split('x').map(Number);
const MIN_COLORS = 100;

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

let xterm;
let failed = false;
const fail = (msg) => {
  console.error(`FAIL: ${msg}`);
  failed = true;
};

try {
  if (process.env.DISPLAY && !args.includes('--no-xterm')) {
    xterm = spawn(
      'xterm',
      ['-geometry', '100x30+40+40', '-e', 'sh', '-c', 'ls -l /opt /usr/share | head -50; sleep 600'],
      { stdio: 'ignore' },
    );
    xterm.on('error', (e) => console.error(`xterm did not start: ${e.message}`));
    await new Promise((r) => setTimeout(r, 1500));
  }
  const browser = await chromium.launch({ args: ['--no-sandbox'] });
  const page = await browser.newPage({ viewport: { width: 1440, height: 800 } });
  await page.goto(url);
  const canvas = page.locator('#noVNC_container canvas');
  await canvas.waitFor({ state: 'attached', timeout: 30000 });
  // noVNC sets the framebuffer size when the first frame arrives.
  await page.waitForFunction(
    () => {
      const c = document.querySelector('#noVNC_container canvas');
      return c && c.width > 300 && c.height > 300;
    },
    undefined,
    { timeout: 30000 },
  );
  await page.waitForTimeout(2000);
  await page.screenshot({ path: shot });
  const info = await page.evaluate(() => {
    const c = document.querySelector('#noVNC_container canvas');
    const data = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const seen = new Set();
    for (let i = 0; i < data.length; i += 4) {
      seen.add((data[i] << 16) | (data[i + 1] << 8) | data[i + 2]);
      if (seen.size > 5000) break;
    }
    return { width: c.width, height: c.height, colors: seen.size };
  });
  console.log(`canvas ${info.width}x${info.height}, ${info.colors} distinct colors, screenshot ${shot}`);
  if (info.width !== w || info.height !== h) fail(`canvas is ${info.width}x${info.height}, expected ${w}x${h}`);
  if (info.colors < MIN_COLORS) fail(`only ${info.colors} distinct colors (need ${MIN_COLORS}): the screen looks empty`);
  await browser.close();
} catch (e) {
  fail(e && e.message ? e.message : String(e));
} finally {
  if (xterm) xterm.kill();
}
if (failed) process.exit(1);
console.log('viewer smoke: pass');
