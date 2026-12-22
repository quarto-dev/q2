import { chromium } from 'playwright';
import { pathToFileURL } from 'node:url';
const b = await chromium.launch();
try {
  await Promise.all(process.argv.slice(2).map(async (dir) => {
    const p = await b.newPage({ viewport: { width: 1200, height: 900 } });
    await p.goto(pathToFileURL(`${dir}/_site/index.html`).href, { timeout: 15000 });
    await p.waitForTimeout(1000);
    const r = await p.evaluate(() => [...document.querySelectorAll('.quarto-post')].map((q) => {
      const h = q.querySelector('h3'), d = q.querySelector('.listing-date'), t = q.getBoundingClientRect().top, c = getComputedStyle(h);
      return { mt: c.marginTop, mb: c.marginBottom, h3Top: +(h.getBoundingClientRect().top - t).toFixed(1), dateTop: +(d.getBoundingClientRect().top - t).toFixed(1), anchorjs: !!h.querySelector('.anchorjs-link') };
    }));
    console.log(dir.split('/').pop(), JSON.stringify(r, null, 1));
  }));
} finally { await b.close(); }
