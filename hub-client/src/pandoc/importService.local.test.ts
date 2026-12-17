import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
  createNativeImportRunner: vi.fn(() => {
    throw new Error('hosted local must not construct a native import runner');
  }),
  getImportRunner: vi.fn(),
  run: vi.fn(),
  initWasm: vi.fn(async () => undefined),
  getImportFormatTable: vi.fn(() => ({ formats: [], max_source_bytes: 1000 })),
  prepareImport: vi.fn((name: string, size: number, sha256: string) =>
    sha256 === ''
      ? { success: true, diagnostics: [], format: 'docx' }
      : {
          success: true,
          diagnostics: [],
          format: 'docx',
          request: { job_id: 'local' },
          share_tree: { share_tree_version: 'v1', files: [] },
          source_path: '/__q2_share__/import/source.docx',
        },
  ),
  finishImport: vi.fn(() => ({ success: true, diagnostics: [], qmd: '# Imported\n', media_plan: [] })),
  classifyImportFailure: vi.fn(() => ({ diagnostics: [{ origin: 'rust', kind: 'error', code: 'Q-24-3', title: 'Import failed' }] })),
}));

vi.mock('./nativeImportRunner', () => ({ createNativeImportRunner: h.createNativeImportRunner }));
vi.mock('./pandocService', () => ({ getImportRunner: h.getImportRunner }));
vi.mock('@quarto/preview-runtime', () => ({
  initWasm: h.initWasm,
  getImportFormatTable: h.getImportFormatTable,
  prepareImport: h.prepareImport,
  finishImport: h.finishImport,
  classifyImportFailure: h.classifyImportFailure,
}));
vi.mock('@quarto/quarto-sync-client', () => ({ computeSHA256: async () => 'source-sha' }));

const source = () => new File([new Uint8Array([1, 2, 3])], 'source.docx');
const success = () => ({
  ok: true as const,
  status: 0,
  output: new TextEncoder().encode('{"blocks":[]}'),
  outputPath: '/__q2_share__/import/out.json',
  collected: [],
  stderr: '',
  stdout: '',
  diagnostics: [],
  stats: {},
  notices: [],
});

beforeEach(() => {
  vi.stubEnv('VITE_LOCAL_EDITOR', '1');
  vi.stubEnv('VITE_PREVIEW_EMBED', '0');
  vi.resetModules();
  vi.clearAllMocks();
  h.getImportRunner.mockReturnValue({ run: h.run });
  h.run.mockResolvedValue(success());
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('hosted-local import runner selection', () => {
  it('lazy-loads the existing browser Pandoc runner and never constructs the native runner', async () => {
    const { getImportService } = await import('./importService');
    const service = getImportService();
    const onLoadProgress = vi.fn();

    expect(h.createNativeImportRunner).not.toHaveBeenCalled();
    expect(h.getImportRunner).not.toHaveBeenCalled();
    await expect(service.validateImportSource(source())).resolves.toEqual([]);
    expect(h.getImportRunner).not.toHaveBeenCalled();

    await expect(service.importDocument(source(), 'source.qmd', { onLoadProgress })).resolves.toMatchObject({ ok: true, qmd: '# Imported\n' });
    expect(h.getImportRunner).toHaveBeenCalledTimes(1);
    expect(h.run).toHaveBeenCalledTimes(1);
    expect(h.run.mock.calls[0][2]).toMatchObject({ onLoadProgress });
    expect(h.createNativeImportRunner).not.toHaveBeenCalled();
  });

  it('keeps a browser conversion failure on the browser path without native fallback', async () => {
    h.run.mockResolvedValue({ ok: false, kind: 'pandoc-exit', status: 1, stderr: 'boom', diagnostics: [], notices: [] });
    const { getImportService } = await import('./importService');

    await expect(getImportService().importDocument(source(), 'source.qmd')).resolves.toMatchObject({
      ok: false,
      diagnostics: [{ code: 'Q-24-3' }],
    });
    expect(h.getImportRunner).toHaveBeenCalledTimes(1);
    expect(h.run).toHaveBeenCalledTimes(1);
    expect(h.createNativeImportRunner).not.toHaveBeenCalled();
  });
});
