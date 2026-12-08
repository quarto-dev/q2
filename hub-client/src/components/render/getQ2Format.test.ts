/**
 * The hub-client preview-mode rule. TypeScript decides nothing about the format: the Rust
 * resolver returns the document's `key`, `class` and `pseudoFormat`, and `classifyPreviewMode`
 * maps them to the pane `PreviewRouter` mounts (bd-kltzdhle's renderer routing, now driven by
 * the project-aware resolver, format-resolution F6).
 */

import { beforeEach, describe, it, expect, vi } from 'vitest';

const runtime = vi.hoisted(() => ({ kind: 'hub-unauthenticated' }));
vi.mock('../../services/editorRuntime', () => ({
  resolveEditorRuntime: () => ({ kind: runtime.kind }),
}));

import { classifyPreviewMode } from './getQ2Format';

type Cls = 'preview' | 'download' | 'neither';

const resolved = (key: string, cls: Cls, pseudoFormat: string | null = null) => () => ({
  success: true as const,
  source: 'project' as const,
  key,
  class: cls,
  pseudoFormat,
  scope: 'chapter' as const,
  formats: [{ key, class: cls }],
});
const deps = (r: ReturnType<typeof resolved> | (() => null), canDownload = true) => ({ resolve: r, canDownload: () => canDownload });

describe('classifyPreviewMode', () => {
  beforeEach(() => {
    runtime.kind = 'hub-unauthenticated';
  });

  it('mounts the React preview for the resolver pseudoFormat (html → q2-preview, revealjs, q2-*)', () => {
    expect(classifyPreviewMode('a.qmd', deps(resolved('html', 'preview', 'q2-preview')))).toEqual({ mode: 'react', format: 'q2-preview' });
    expect(classifyPreviewMode('a.qmd', deps(resolved('revealjs', 'preview', 'revealjs')))).toEqual({ mode: 'react', format: 'revealjs' });
    expect(classifyPreviewMode('a.qmd', deps(resolved('q2-slides', 'preview', 'q2-slides')))).toEqual({ mode: 'react', format: 'q2-slides' });
  });

  it('the explicit full-DOM opt-out is dom', () => {
    expect(classifyPreviewMode('a.qmd', deps(resolved('q2-html-render', 'preview')))).toEqual({ mode: 'dom' });
  });

  it('a downloadable own format is the download mode, naming the resolved key', () => {
    expect(classifyPreviewMode('a.qmd', deps(resolved('docx', 'download')))).toEqual({ mode: 'download', formatKey: 'docx' });
  });

  it('a document whose own format is pdf (LaTeX) is neither: the browser cannot run it', () => {
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('pdf', 'neither')), canPreviewPdf: () => true })).toEqual({ mode: 'neither', formatKey: 'pdf' });
  });

  it('the resolved typst-pdf key (a typst document, or a typst project) is the pdf mode when the build compiles PDF in the browser, else the download mode', () => {
    const r = deps(resolved('typst-pdf', 'download'));
    expect(classifyPreviewMode('a.qmd', { ...r, canPreviewPdf: () => true })).toEqual({ mode: 'pdf', formatKey: 'typst-pdf' });
    expect(classifyPreviewMode('a.qmd', { ...r, canPreviewPdf: () => false })).toEqual({ mode: 'download', formatKey: 'typst-pdf' });
    expect(classifyPreviewMode('a.qmd', r)).toEqual({ mode: 'download', formatKey: 'typst-pdf' });
    // Download must be possible at all, and only typst-pdf gets the viewer.
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('typst-pdf', 'download'), false), canPreviewPdf: () => true })).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('docx', 'download')), canPreviewPdf: () => true })).toEqual({ mode: 'download', formatKey: 'docx' });
  });

  // Plan 8.9 (D48): a `format: latex` document gets the read-only source view where the host can show it.
  it('a latex download is the source mode where the host can view source, else the download mode (or dom when not downloadable)', () => {
    const r = deps(resolved('latex', 'download'), false);
    expect(classifyPreviewMode('a.qmd', { ...r, canViewSource: () => true })).toEqual({ mode: 'source', formatKey: 'latex' });
    expect(classifyPreviewMode('a.qmd', { ...r, canViewSource: () => false })).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode('a.qmd', r)).toEqual({ mode: 'dom' });
    const downloadable = deps(resolved('latex', 'download'), true);
    expect(classifyPreviewMode('a.qmd', { ...downloadable, canViewSource: () => false })).toEqual({ mode: 'download', formatKey: 'latex' });
  });

  it('a latex document is neither where the resolver says neither (the browser-only host), whatever the view capability', () => {
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('latex', 'neither')), canViewSource: () => true })).toEqual({ mode: 'neither', formatKey: 'latex' });
  });

  it('only latex gets the source view', () => {
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('docx', 'download')), canViewSource: () => true })).toEqual({ mode: 'download', formatKey: 'docx' });
  });

  it('a latex-pdf download is the pdf mode wherever the build can preview PDF: the resolver is the authority, not the menu allow-list', () => {
    const r = deps(resolved('latex-pdf', 'download'), false);
    expect(classifyPreviewMode('a.qmd', { ...r, canPreviewPdf: () => true })).toEqual({ mode: 'pdf', formatKey: 'latex-pdf' });
    // Without the native PDF preview it is not a viewer page, and (not downloadable here) keeps the full-DOM renderer.
    expect(classifyPreviewMode('a.qmd', { ...r, canPreviewPdf: () => false })).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode('a.qmd', r)).toEqual({ mode: 'dom' });
  });

  it('a latex-pdf document the host cannot produce (class neither) stays neither', () => {
    expect(classifyPreviewMode('a.qmd', { ...deps(resolved('latex-pdf', 'neither')), canPreviewPdf: () => true })).toEqual({ mode: 'neither', formatKey: 'latex-pdf' });
  });

  it('reads the resolved key, never formats[0]', () => {
    const r = () => ({ ...resolved('typst-pdf', 'download')(), formats: [{ key: 'html', class: 'preview' as const }, { key: 'typst-pdf', class: 'download' as const }] });
    expect(classifyPreviewMode('a.qmd', { resolve: r, canDownload: () => true, canPreviewPdf: () => true })).toEqual({ mode: 'pdf', formatKey: 'typst-pdf' });
  });

  it('a downloadable format this build cannot produce keeps the full-DOM renderer', () => {
    expect(classifyPreviewMode('a.qmd', deps(resolved('docx', 'download'), false))).toEqual({ mode: 'dom' });
  });

  it('a format that is neither mounts neither preview and names the format', () => {
    expect(classifyPreviewMode('a.qmd', deps(resolved('latex', 'neither')))).toEqual({ mode: 'neither', formatKey: 'latex' });
  });

  it('falls back to the full-DOM renderer when the resolver fails, has no path, or says preview without a pseudo-format', () => {
    expect(classifyPreviewMode('a.qmd', deps(() => null))).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode('a.qmd', deps(() => ({ success: false as const, error: 'no' })))).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode('a.qmd', deps(resolved('acm-html', 'preview')))).toEqual({ mode: 'dom' });
    expect(classifyPreviewMode(undefined, deps(resolved('docx', 'download')))).toEqual({ mode: 'dom' });
  });
});

describe('classifyPreviewMode in the hosted local editor', () => {
  beforeEach(() => {
    runtime.kind = 'local-editor';
  });

  it.each([
    ['html', 'q2-preview'],
    ['q2-preview', 'q2-preview'],
    ['revealjs', 'revealjs'],
    ['q2-dashboard', 'q2-dashboard'],
    ['q2-slides', 'q2-slides'],
  ])('keeps the supported %s preview in the React sandbox path', (key, pseudoFormat) => {
    expect(classifyPreviewMode('a.qmd', deps(resolved(key, 'preview', pseudoFormat)))).toEqual({
      mode: 'react',
      format: pseudoFormat,
    });
  });

  it.each([
    ['q2-debug', 'q2-debug'],
    ['q2-html-render', null],
    ['acm-html', null],
  ])('rejects the full-DOM or extension preview for %s', (key, pseudoFormat) => {
    expect(classifyPreviewMode('a.qmd', deps(resolved(key, 'preview', pseudoFormat)))).toEqual({
      mode: 'unsupported',
      formatKey: key,
    });
  });

  it('never falls back to the full-DOM renderer when resolution fails', () => {
    expect(classifyPreviewMode('a.qmd', deps(() => null))).toEqual({
      mode: 'unsupported',
      formatKey: 'unknown',
    });
    expect(classifyPreviewMode('a.qmd', deps(resolved('docx', 'download'), false))).toEqual({
      mode: 'unsupported',
      formatKey: 'docx',
    });
  });
});
