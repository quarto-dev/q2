#!/usr/bin/env node
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

function artifactFiles(distDir) {
  if (!existsSync(distDir)) return [];
  const files = [];
  const visit = (directory) => {
    for (const entry of readdirSync(directory)) {
      const absolute = path.join(directory, entry);
      if (statSync(absolute).isDirectory()) visit(absolute);
      else files.push(path.relative(distDir, absolute).split(path.sep).join('/'));
    }
  };
  visit(distDir);
  return files;
}

function applicationText(distDir, files) {
  return files
    .filter(
      (file) =>
        file === 'index.html' ||
        (file.startsWith('assets/') && /\.(?:js|css|html)$/.test(file)),
    )
    .map((file) => readFileSync(path.join(distDir, file), 'utf8'))
    .join('\n');
}

function requireFiles(files, required, errors) {
  for (const file of required) {
    if (!files.includes(file)) errors.push(`Missing required artifact file: ${file}`);
  }
}

function validateLocalEditor(distDir, files, errors) {
  requireFiles(
    files,
    [
      'index.html',
      'pandoc/pandoc.wasm.gz',
      'typst/typst.wasm.gz',
      'typst/fonts.bin.gz',
      'pdfjs/web/viewer.html',
      'pdfjs/build/pdf.mjs',
      'pdfjs/build/pdf.worker.mjs',
      '.nojekyll',
      'CNAME',
      'q2-source.json',
    ],
    errors,
  );
  if (!files.some((file) => /^assets\/wasm_quarto_hub_client_bg-.*\.wasm$/.test(file))) {
    errors.push('Missing renderer WASM payload');
  }
  for (const worker of ['pandoc.worker', 'typst.worker', 'editor.worker']) {
    if (!files.some((file) => file.startsWith(`assets/${worker}-`) && file.endsWith('.js'))) {
      errors.push(`Missing ${worker} bundle`);
    }
  }
  if (!files.includes('sw.js')) errors.push('Missing service worker');
  if (!files.includes('manifest.webmanifest')) errors.push('Missing web manifest');
  if (files.includes('sw.js')) {
    const serviceWorker = readFileSync(path.join(distDir, 'sw.js'), 'utf8');
    const omittedReferences = [
      'debug.html',
      'q2-debug.html',
      'q2-preview.html',
      'q2-raw.html',
      'q2-sandboxed-preview/',
    ].filter((entry) => serviceWorker.includes(entry));
    if (omittedReferences.length > 0) {
      errors.push(
        `Service worker precache references omitted payloads: ${omittedReferences.join(', ')}`,
      );
    }
  }

  const htmlApplications = files.filter((file) => file.endsWith('.html'));
  const unexpectedHtml = htmlApplications.filter(
    (file) => !['index.html', 'pdfjs/web/viewer.html'].includes(file),
  );
  if (unexpectedHtml.length > 0) {
    errors.push(`Unexpected HTML applications: ${unexpectedHtml.join(', ')}`);
  }
  const debugChunks = files.filter((file) =>
    /^assets\/(?:debug|q2-debug|q2-preview|DebugInspectorPanel)-.*\.(?:js|css)$/.test(file),
  );
  if (debugChunks.length > 0) errors.push(`Unexpected debug chunk: ${debugChunks.join(', ')}`);
  if (files.some((file) => file.startsWith('q2-sandboxed-preview/'))) {
    errors.push('Unexpected same-origin sandbox payload');
  }
  if (files.includes('build-info.json')) {
    errors.push('The local-editor artifact must not contain build-info.json');
  }

  if (files.includes('CNAME')) {
    const cname = readFileSync(path.join(distDir, 'CNAME'), 'utf8').trim();
    if (cname !== 'try.quarto.org') errors.push('CNAME must contain only try.quarto.org');
  }

  let metadata;
  if (files.includes('q2-source.json')) {
    try {
      metadata = JSON.parse(readFileSync(path.join(distDir, 'q2-source.json'), 'utf8'));
    } catch (error) {
      errors.push(`Invalid q2-source.json: ${error.message}`);
    }
  }
  if (metadata) {
    for (const key of ['q2Sha', 'sandboxSha']) {
      if (!/^[0-9a-f]{40}$/.test(metadata[key] ?? '')) {
        errors.push(`q2-source.json ${key} must be a full Git SHA`);
      }
    }
    if (!Number.isFinite(Date.parse(metadata.buildTime))) {
      errors.push('q2-source.json buildTime must be an ISO timestamp');
    }
    try {
      const sandbox = new URL(metadata.sandboxUrl);
      if (!['http:', 'https:'].includes(sandbox.protocol)) throw new Error('protocol');
    } catch {
      errors.push('q2-source.json sandboxUrl must be an absolute HTTP(S) URL');
    }
  }

  const text = applicationText(distDir, files);
  if (!text.includes('local://browser')) errors.push('Missing local://browser sentinel');
  if (metadata?.sandboxUrl && !text.includes(metadata.sandboxUrl)) {
    errors.push('Application does not contain the sandbox URL recorded in q2-source.json');
  }
  const forbidden = [
    ['external sync configuration', /wss:\/\/sync\.automerge\.org/],
    ['OIDC configuration', /accounts\.google\.com/],
    ['E2E configuration', /__quartoTest|__QUARTO_TEST_AUTH_ENABLED__/],
    ['native preview configuration', /\/api\/preview\//],
    ['same-origin sandbox fallback', /q2-sandboxed-preview\/index\.html/],
  ];
  for (const [label, pattern] of forbidden) {
    if (pattern.test(text)) errors.push(`Unexpected ${label}`);
  }
}

function validatePreviewEmbed(distDir, files, errors) {
  requireFiles(files, ['index.html'], errors);
  const text = applicationText(distDir, files);
  for (const route of ['/api/preview/import', '/api/preview/render', '/api/preview/pdf']) {
    if (!text.includes(route)) errors.push(`Missing native preview runner: ${route}`);
  }
  if (!text.includes('memoryDb:')) errors.push('Missing memory storage implementation');
  for (const directory of ['pandoc/', 'typst/', 'pdfjs/']) {
    if (files.some((file) => file.startsWith(directory))) {
      errors.push(`Preview embed must not contain ${directory}`);
    }
  }
  if (files.includes('sw.js') || files.includes('registerSW.js')) {
    errors.push('Preview embed must not contain a service worker');
  }
  if (files.includes('manifest.webmanifest')) {
    errors.push('Preview embed must not contain a web manifest');
  }
  if (files.includes('build-info.json')) {
    errors.push('Direct npm preview builds must not contain build-info.json');
  }
}

export function validateEditorArtifact(profile, distDir) {
  const errors = [];
  const files = artifactFiles(distDir);
  if (files.length === 0) return [`Artifact is missing or empty: ${distDir}`];
  if (profile === 'local-editor') validateLocalEditor(distDir, files, errors);
  else if (profile === 'preview-embed') validatePreviewEmbed(distDir, files, errors);
  else errors.push(`Unknown editor artifact profile: ${profile}`);
  return errors;
}

const invokedDirectly =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  const [profile, distDir] = process.argv.slice(2);
  if (!profile || !distDir) {
    console.error('usage: check-hub-client-artifact.mjs <local-editor|preview-embed> <dist-dir>');
    process.exit(2);
  }
  const errors = validateEditorArtifact(profile, path.resolve(distDir));
  if (errors.length > 0) {
    for (const error of errors) console.error(`artifact: ${error}`);
    process.exitCode = 1;
  } else {
    console.log(`artifact: ${profile} contract passed`);
  }
}
