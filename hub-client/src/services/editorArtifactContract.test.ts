import { afterEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { validateEditorArtifact } from '../../../scripts/check-hub-client-artifact.mjs';

const temporaryDirectories: string[] = [];
const productionSandbox = 'https://quarto-dev.github.io/q2-sandbox/';
const sourceMetadata = {
  q2Sha: 'a'.repeat(40),
  buildTime: '2026-12-07T09:00:00.000Z',
  sandboxUrl: productionSandbox,
  sandboxSha: 'b'.repeat(40),
};

function fixture() {
  const root = mkdtempSync(path.join(tmpdir(), 'q2-editor-artifact-'));
  temporaryDirectories.push(root);
  return root;
}

function write(root: string, relativePath: string, content = 'fixture') {
  const target = path.join(root, relativePath);
  mkdirSync(path.dirname(target), { recursive: true });
  writeFileSync(target, content);
}

function localFixture() {
  const root = fixture();
  write(root, 'index.html', '<script type="module" src="./assets/main.js"></script>');
  write(root, 'assets/main.js', `local://browser\n${productionSandbox}`);
  write(root, 'assets/wasm_quarto_hub_client_bg-hash.wasm', 'wasm');
  write(root, 'assets/pandoc.worker-hash.js');
  write(root, 'assets/typst.worker-hash.js');
  write(root, 'assets/editor.worker-hash.js');
  write(root, 'pandoc/pandoc.wasm.gz', 'pandoc');
  write(root, 'typst/typst.wasm.gz', 'typst');
  write(root, 'typst/fonts.bin.gz', 'fonts');
  write(root, 'pdfjs/web/viewer.html', '<html></html>');
  write(root, 'pdfjs/build/pdf.mjs');
  write(root, 'pdfjs/build/pdf.worker.mjs');
  write(root, 'sw.js');
  write(root, 'manifest.webmanifest', '{}');
  write(root, '.nojekyll', '');
  write(root, 'CNAME', 'try.quarto.org\n');
  write(root, 'q2-source.json', JSON.stringify(sourceMetadata));
  return root;
}

function previewFixture() {
  const root = fixture();
  write(root, 'index.html');
  write(
    root,
    'assets/main.js',
    '/api/preview/import\n/api/preview/render\n/api/preview/pdf\nmemoryDb:',
  );
  return root;
}

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    rmSync(directory, { recursive: true, force: true });
  }
});

describe('local-editor artifact contract', () => {
  it('accepts the complete static application and source metadata', () => {
    expect(validateEditorArtifact('local-editor', localFixture())).toEqual([]);
  });

  it('rejects missing conversion, renderer, worker, and PWA payloads', () => {
    const root = localFixture();
    for (const entry of [
      'assets/wasm_quarto_hub_client_bg-hash.wasm',
      'assets/pandoc.worker-hash.js',
      'assets/typst.worker-hash.js',
      'pandoc',
      'typst',
      'pdfjs',
      'sw.js',
      'manifest.webmanifest',
    ]) {
      rmSync(path.join(root, entry), { recursive: true, force: true });
    }

    const errors = validateEditorArtifact('local-editor', root).join('\n');
    expect(errors).toContain('renderer WASM');
    expect(errors).toContain('pandoc.worker');
    expect(errors).toContain('typst.worker');
    expect(errors).toContain('pandoc/pandoc.wasm.gz');
    expect(errors).toContain('typst/typst.wasm.gz');
    expect(errors).toContain('typst/fonts.bin.gz');
    expect(errors).toContain('pdfjs/web/viewer.html');
    expect(errors).toContain('service worker');
    expect(errors).toContain('web manifest');
  });

  it('rejects auth, sync, E2E, native-preview, debug, and same-origin fallback remnants', () => {
    const root = localFixture();
    write(
      root,
      'assets/main.js',
      [
        'local://browser',
        productionSandbox,
        'wss://sync.automerge.org',
        'https://accounts.google.com/gsi/client',
        '__quartoTest',
        '/api/preview/render',
        'q2-sandboxed-preview/index.html',
      ].join('\n'),
    );
    write(root, 'debug.html');
    write(root, 'q2-raw.html');
    write(root, 'assets/debug-hash.js');
    write(root, 'assets/DebugInspectorPanel-hash.js');
    write(root, 'q2-sandboxed-preview/index.html');

    const errors = validateEditorArtifact('local-editor', root).join('\n');
    expect(errors).toContain('external sync');
    expect(errors).toContain('OIDC');
    expect(errors).toContain('E2E');
    expect(errors).toContain('native preview');
    expect(errors).toContain('HTML applications');
    expect(errors).toContain('debug chunk');
    expect(errors).toContain('same-origin sandbox');
  });

  it('rejects service-worker precache references to omitted payloads', () => {
    const root = localFixture();
    write(root, 'sw.js', 'precache:["q2-raw.html","q2-sandboxed-preview/index.html"]');

    const errors = validateEditorArtifact('local-editor', root).join('\n');
    expect(errors).toContain(
      'Service worker precache references omitted payloads: q2-raw.html, q2-sandboxed-preview/',
    );
  });

  it('requires the sentinel, Pages files, and complete accurate source metadata', () => {
    const root = localFixture();
    write(root, 'assets/main.js', productionSandbox);
    write(root, 'CNAME', 'example.com\n');
    write(
      root,
      'q2-source.json',
      JSON.stringify({ ...sourceMetadata, q2Sha: 'abc', sandboxSha: undefined }),
    );
    rmSync(path.join(root, '.nojekyll'));

    const errors = validateEditorArtifact('local-editor', root).join('\n');
    expect(errors).toContain('local://browser');
    expect(errors).toContain('.nojekyll');
    expect(errors).toContain('try.quarto.org');
    expect(errors).toContain('q2Sha');
    expect(errors).toContain('sandboxSha');
  });
});

describe('preview-embed artifact contract', () => {
  it('accepts native runners, memory storage, and no browser conversion payload', () => {
    expect(validateEditorArtifact('preview-embed', previewFixture())).toEqual([]);
  });

  it('rejects missing native/memory markers and converter, PWA, or stamp bloat', () => {
    const root = previewFixture();
    write(root, 'assets/main.js', 'no native services');
    write(root, 'pandoc/pandoc.wasm.gz');
    write(root, 'typst/typst.wasm.gz');
    write(root, 'pdfjs/web/viewer.html');
    write(root, 'sw.js');
    write(root, 'manifest.webmanifest');
    write(root, 'build-info.json', '{}');

    const errors = validateEditorArtifact('preview-embed', root).join('\n');
    expect(errors).toContain('/api/preview/import');
    expect(errors).toContain('/api/preview/render');
    expect(errors).toContain('/api/preview/pdf');
    expect(errors).toContain('memory storage');
    expect(errors).toContain('pandoc/');
    expect(errors).toContain('typst/');
    expect(errors).toContain('pdfjs/');
    expect(errors).toContain('service worker');
    expect(errors).toContain('web manifest');
    expect(errors).toContain('build-info.json');
  });
});
