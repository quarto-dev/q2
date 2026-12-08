import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
  renderNatively: vi.fn(async () => {
    throw new Error('hosted local must not construct a native download');
  }),
  renderPdfNatively: vi.fn(async () => {
    throw new Error('hosted local must not construct a native PDF preview');
  }),
  pandocRun: vi.fn(),
  previewPandocRun: vi.fn(),
  typstRun: vi.fn(),
  listFonts: vi.fn(),
  saveBlob: vi.fn(),
  renderPandocRequest: vi.fn(),
  classifyPandocCompletion: vi.fn(() => ({ success: true, diagnostics: [] })),
}));

vi.mock('./nativeRender', () => ({ renderNatively: h.renderNatively, renderPdfNatively: h.renderPdfNatively }));
vi.mock('./pandocService', () => ({
  getPandoc: () => ({ runner: { run: h.pandocRun } }),
  getPreviewPandocRunner: () => ({ run: h.previewPandocRun, acquire: vi.fn(), release: vi.fn() }),
}));
vi.mock('../typst/typstService', () => ({
  getTypst: () => ({ runner: { run: h.typstRun, listFonts: h.listFonts } }),
  getPreviewTypstRunner: () => ({ run: h.typstRun, listFonts: h.listFonts }),
}));
vi.mock('./saveBlob', () => ({ saveBlob: h.saveBlob }));
vi.mock('./downloadAttribution', () => ({ attributionJsonFor: async () => null }));
vi.mock('./captureFetch', () => ({ fetchChapterCaptures: vi.fn() }));
vi.mock('../typst/typstAssetSplit', () => ({ splitTypstAssets: () => ({ vendoredPackages: [], fonts: [] }) }));
vi.mock('../typst/typstAssets', () => ({ TYPST_FONTS_SHA256: 'fonts-sha' }));
vi.mock('@quarto/preview-runtime', () => ({
  initWasm: vi.fn(async () => undefined),
  renderPandocRequest: h.renderPandocRequest,
  classifyPandocCompletion: h.classifyPandocCompletion,
  getPandocFormats: vi.fn(() => []),
  getPandocShareTree: vi.fn(() => ({ share_tree_version: 'v1', files: [] })),
  getPandocShareTreeVersion: vi.fn(() => 'v1'),
  getTypstAssets: vi.fn(() => ({ files: [] })),
  getTypstAssetsVersion: vi.fn(() => 'v1'),
  typstDatePrelude: vi.fn(() => ''),
}));

const DOCX = { key: 'docx', label: 'Word', extension: 'docx', mime: 'application/docx' };
const PDF = { key: 'typst-pdf', label: 'PDF', extension: 'pdf', mime: 'application/pdf' };
const success = () => ({
  ok: true as const,
  status: 0,
  output: new TextEncoder().encode('output'),
  outputPath: '/out',
  collected: [],
  stderr: '',
  stdout: '',
  diagnostics: [],
  stats: {},
  notices: [],
});
const request = (format: string) => ({
  stage_name: 'pandoc',
  json_path: '/request.json',
  output_path: format === PDF.key ? '/doc.typ' : '/doc.docx',
  share_tree_path: '/tree',
  post: format === PDF.key ? 'compile_typst' : undefined,
  files: [],
  resource_refs: [],
  env: { SOURCE_DATE_EPOCH: '0' },
});

beforeEach(() => {
  vi.stubEnv('VITE_LOCAL_EDITOR', '1');
  vi.stubEnv('VITE_PREVIEW_EMBED', '0');
  vi.resetModules();
  vi.clearAllMocks();
  h.classifyPandocCompletion.mockReturnValue({ success: true, diagnostics: [] });
  h.pandocRun.mockResolvedValue(success());
  h.previewPandocRun.mockResolvedValue(success());
  h.renderPandocRequest.mockImplementation(async (_path: string, format: string) => ({ success: true, diagnostics: [], stats: {}, request: request(format) }));
  h.listFonts.mockResolvedValue({ ok: true, families: [], notices: [] });
  h.typstRun.mockResolvedValue({ ok: true, pdf: new Uint8Array([37, 80, 68, 70]), diagnostics: [], notices: [] });
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('hosted-local download runner selection', () => {
  it('downloads through the existing browser Pandoc runner without native construction', async () => {
    const { getDownloadController } = await import('./downloadService');
    const controller = getDownloadController();

    await controller.start({ path: 'doc.qmd', format: DOCX });

    expect(controller.getSnapshot()).toMatchObject({ phase: 'done', fileName: 'doc.docx' });
    expect(h.pandocRun).toHaveBeenCalledTimes(1);
    expect(h.saveBlob).toHaveBeenCalledTimes(1);
    expect(h.renderNatively).not.toHaveBeenCalled();
    expect(h.renderPdfNatively).not.toHaveBeenCalled();
  });

  it('reports a browser Pandoc failure without native fallback', async () => {
    h.pandocRun.mockResolvedValue({ ok: false, kind: 'pandoc-exit', status: 1, stderr: 'boom', diagnostics: [], notices: [] });
    h.classifyPandocCompletion.mockReturnValue({ success: false, diagnostics: [{ kind: 'error', title: 'Pandoc failed' }] });
    const { getDownloadController } = await import('./downloadService');
    const controller = getDownloadController();

    await controller.start({ path: 'doc.qmd', format: DOCX });

    expect(controller.getSnapshot()).toMatchObject({ phase: 'failed', diagnostics: [{ title: 'Pandoc failed' }] });
    expect(h.pandocRun).toHaveBeenCalledTimes(1);
    expect(h.saveBlob).not.toHaveBeenCalled();
    expect(h.renderNatively).not.toHaveBeenCalled();
    expect(h.renderPdfNatively).not.toHaveBeenCalled();
  });

  it('previews PDF through browser Pandoc and Typst runners without native construction', async () => {
    const { createPdfPreviewController } = await import('./downloadService');
    const onPdf = vi.fn();
    const controller = createPdfPreviewController(onPdf, { warm: false });

    await controller.start({ path: 'doc.qmd', format: PDF });

    expect(controller.getSnapshot()).toMatchObject({ phase: 'done', fileName: 'doc.pdf' });
    expect(h.pandocRun).toHaveBeenCalledTimes(1);
    expect(h.typstRun).toHaveBeenCalledTimes(1);
    expect(onPdf).toHaveBeenCalledTimes(1);
    expect(h.renderNatively).not.toHaveBeenCalled();
    expect(h.renderPdfNatively).not.toHaveBeenCalled();
  });

  it('reports a browser Typst failure without native PDF fallback', async () => {
    h.typstRun.mockResolvedValue({ ok: false, kind: 'crash', diagnostics: [{ kind: 'error', message: 'Typst failed' }], notices: [] });
    const { createPdfPreviewController } = await import('./downloadService');
    const onPdf = vi.fn();
    const controller = createPdfPreviewController(onPdf, { warm: false });

    await controller.start({ path: 'doc.qmd', format: PDF });

    expect(controller.getSnapshot()).toMatchObject({ phase: 'failed', diagnostics: [{ message: 'Typst failed' }] });
    expect(h.pandocRun).toHaveBeenCalledTimes(1);
    expect(h.typstRun).toHaveBeenCalledTimes(1);
    expect(onPdf).not.toHaveBeenCalled();
    expect(h.renderNatively).not.toHaveBeenCalled();
    expect(h.renderPdfNatively).not.toHaveBeenCalled();
  });
});
