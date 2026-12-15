import { expect, test as base, type Page } from '@playwright/test';
import type { Server } from 'node:http';
import path from 'node:path';
import { createStaticFileServer } from '../../scripts/static-file-server.mjs';
import { editorUrl, sandboxUrl } from './helpers';

export { expect } from '@playwright/test';

const documentedOrigins = new Set([
  new URL(editorUrl).origin,
  new URL(sandboxUrl).origin,
  'https://fonts.googleapis.com',
  'https://fonts.gstatic.com',
  'https://packages.typst.org',
]);

async function listen(server: Server, port: number) {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve());
  });
}

async function close(server: Server) {
  server.closeAllConnections();
  await new Promise<void>((resolve) => server.close(() => resolve()));
}

export const test = base.extend<
  { staticNetworkAudit: void },
  { staticServerControls: { restartEditor: () => Promise<void> } }
>({
  staticServerControls: [
    async ({ browserName: _browserName }, use) => {
      void _browserName;
      const deployed = Boolean(process.env.Q2_LOCAL_EDITOR_URL);
      const root = path.resolve('dist-local-editor');
      const sandboxRoot = path.resolve('quarto-hub-sandboxed-preview/dist');
      let editor: Server | undefined;
      let sandbox: Server | undefined;
      if (!deployed) {
        editor = createStaticFileServer({ root });
        sandbox = createStaticFileServer({ root: sandboxRoot });
        await listen(editor, 5180);
        await listen(sandbox, 5181);
      }
      const restartEditor = async () => {
        if (deployed) throw new Error('The deployed static server cannot be restarted by Playwright');
        if (editor) await close(editor);
        editor = createStaticFileServer({ root });
        await listen(editor, 5180);
      };
      await use({ restartEditor });
      if (editor) await close(editor);
      if (sandbox) await close(sandbox);
    },
    { auto: true, scope: 'worker' },
  ],
  staticNetworkAudit: [
    async ({ context }, use, testInfo) => {
      const applicationRequests: string[] = [];
      const webSockets: string[] = [];
      const requests: string[] = [];
      const observedPages = new Set<Page>();
      const observePage = (page: Page) => {
        if (observedPages.has(page)) return;
        observedPages.add(page);
        page.on('websocket', (socket) => webSockets.push(socket.url()));
      };

      context.on('page', observePage);
      for (const page of context.pages()) observePage(page);
      context.on('request', (request) => {
        const url = request.url();
        if (!/^https?:/.test(url)) return;
        const parsed = new URL(url);
        requests.push(`${request.method()} ${url}`);
        if (/^\/(?:auth|api|health|ws)(?:\/|$)/.test(parsed.pathname)) {
          applicationRequests.push(`${request.method()} ${url}`);
        }
      });

      await use();

      const additionalOrigins = new Set(
        testInfo.annotations
          .filter((annotation) => annotation.type === 'allow-network-origin')
          .map((annotation) => annotation.description),
      );
      const unexpectedOrigins = requests.filter((entry) => {
        const origin = new URL(entry.slice(entry.indexOf(' ') + 1)).origin;
        return !documentedOrigins.has(origin) && !additionalOrigins.has(origin);
      });
      expect(applicationRequests, 'application API requests').toEqual([]);
      expect(webSockets, 'WebSocket connections').toEqual([]);
      expect(unexpectedOrigins, 'undocumented request origins').toEqual([]);
    },
    { auto: true },
  ],
});
