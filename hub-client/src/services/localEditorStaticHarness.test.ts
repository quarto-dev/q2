import { afterEach, describe, expect, it } from 'vitest';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import type { AddressInfo } from 'node:net';
import type { Server } from 'node:http';
import { createStaticFileServer } from '../../../scripts/static-file-server.mjs';
import config from '../../playwright.local-editor.config';

const roots: string[] = [];
const servers: Server[] = [];

function fixture() {
  const root = mkdtempSync(path.join(tmpdir(), 'q2-static-server-'));
  roots.push(root);
  return root;
}

async function listen(server: Server) {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });
  servers.push(server);
  const address = server.address() as AddressInfo;
  return `http://127.0.0.1:${address.port}`;
}

afterEach(async () => {
  for (const server of servers.splice(0)) {
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

describe('local-editor static file server', () => {
  it('serves exact files and HEAD responses with browser-required MIME types', async () => {
    const root = fixture();
    const { mkdirSync, writeFileSync } = await import('node:fs');
    mkdirSync(path.join(root, 'assets'), { recursive: true });
    writeFileSync(path.join(root, 'index.html'), '<h1>static editor</h1>');
    writeFileSync(path.join(root, 'assets/main.js'), 'export default 1;');
    writeFileSync(path.join(root, 'assets/renderer.wasm'), new Uint8Array([0, 97, 115, 109]));
    const baseUrl = await listen(createStaticFileServer({ root }));

    const index = await fetch(`${baseUrl}/`);
    expect(index.status).toBe(200);
    expect(index.headers.get('content-type')).toContain('text/html');
    expect(await index.text()).toBe('<h1>static editor</h1>');

    const module = await fetch(`${baseUrl}/assets/main.js`);
    expect(module.headers.get('content-type')).toContain('application/javascript');

    const wasm = await fetch(`${baseUrl}/assets/renderer.wasm`, { method: 'HEAD' });
    expect(wasm.status).toBe(200);
    expect(wasm.headers.get('content-type')).toContain('application/wasm');
    expect(await wasm.text()).toBe('');
  });

  it('returns 404 for missing application/API routes and never falls back to the SPA', async () => {
    const root = fixture();
    const { writeFileSync } = await import('node:fs');
    writeFileSync(path.join(root, 'index.html'), 'not an API');
    const baseUrl = await listen(createStaticFileServer({ root }));

    for (const route of ['/missing', '/auth/me', '/api/preview/render', '/health', '/ws']) {
      const response = await fetch(`${baseUrl}${route}`);
      expect(response.status, route).toBe(404);
      expect(await response.text(), route).not.toBe('not an API');
    }
    const post = await fetch(`${baseUrl}/api/preview/render`, { method: 'POST' });
    expect(post.status).toBe(405);
  });
});

describe('local-editor Playwright harness', () => {
  it('starts only the two freshly built static artifacts on distinct local origins', () => {
    expect(config.use?.baseURL).toBe('http://127.0.0.1:5180/');
    expect(config.globalSetup).toBeUndefined();
    expect(config.globalTeardown).toBeUndefined();
    expect(config.testDir).toBe('./e2e-local-editor');
    expect(config.webServer).toEqual([]);
    const fixture = readFileSync(
      path.resolve(__dirname, '../../e2e-local-editor/fixtures.ts'),
      'utf8',
    );
    expect(fixture).toContain('dist-local-editor');
    expect(fixture).toContain('quarto-hub-sandboxed-preview/dist');
    expect(fixture).toContain('5180');
    expect(fixture).toContain('5181');
    expect(fixture).toContain('restartEditor');
    expect(fixture).not.toMatch(/cargo\s+run|(?:^|\s)q2(?:\s|$)|(?:^|\s)hub(?:\s|$)|vite/);
    expect(fixture).not.toContain('quarto-dev.github.io');
  });

  it('defines Chromium, Firefox, and WebKit projects without E2E application hooks', () => {
    expect(config.projects?.map((project) => project.name)).toEqual([
      'chromium',
      'firefox',
      'webkit',
    ]);
    expect(JSON.stringify(config)).not.toContain('VITE_E2E');
    expect(JSON.stringify(config)).not.toContain('__quartoTest');
  });
});
