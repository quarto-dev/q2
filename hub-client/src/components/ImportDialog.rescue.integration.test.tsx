/**
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { DownloadFormat } from '../pandoc/downloadController';
import { createStubImportService, setImportServiceForTests } from '../pandoc/importService';
import type { ImportOutcome } from '../pandoc/importService';
import { download, importDoc } from '../strings';

const h = vi.hoisted(() => ({
  exportZip: vi.fn(),
  zipSync: vi.fn(),
  saveBlob: vi.fn(),
  useDownloadAs: vi.fn(),
  start: vi.fn(),
}));

vi.mock('@quarto/preview-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@quarto/preview-runtime')>()),
  exportProjectAsZip: h.exportZip,
}));

vi.mock('fflate', () => ({
  strToU8: (value: string) => new TextEncoder().encode(value),
  unzipSync: () => ({ 'index.qmd': new TextEncoder().encode('# Existing\n') }),
  zipSync: h.zipSync,
}));

vi.mock('../pandoc/saveBlob', () => ({ saveBlob: h.saveBlob }));
vi.mock('../pandoc/useDownloadAs', () => ({ useDownloadAs: h.useDownloadAs }));

import ImportDialog from './ImportDialog';

const DOCX: DownloadFormat = {
  key: 'docx',
  label: 'DOCX (.docx)',
  extension: 'docx',
  mime: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
};

const outcome: Extract<ImportOutcome, { ok: true }> = {
  ok: true,
  qmd: '# Imported\n\n![Pixel](report_media/pixel.png)\n',
  media: [{ projectPath: 'report_media/pixel.png', bytes: Uint8Array.from([1, 2, 3]), mimeType: 'image/png' }],
  diagnostics: [{ origin: 'rust', kind: 'warning', code: 'Q-24-4', title: 'Reader warning', problem: 'Check the image.' }],
};

function renderFailedFlush() {
  const service = createStubImportService();
  setImportServiceForTests({ ...service, importDocument: async () => outcome });
  const onClose = vi.fn();
  const view = render(
    <ImportDialog
      request={{ kind: 'import', file: new File(['original source'], 'report.docx'), folder: '' }}
      folders={[]}
      existingPaths={[]}
      onClose={onClose}
      commit={() => Promise.reject(new DOMException('Quota exceeded', 'QuotaExceededError'))}
    />,
  );
  return { onClose, ...view };
}

async function startImport() {
  await waitFor(() => expect((screen.getByRole('button', { name: importDoc.import }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(screen.getByRole('button', { name: importDoc.import }));
}

beforeEach(() => {
  h.exportZip.mockReturnValue(Uint8Array.from([1]));
  h.zipSync.mockReturnValue(Uint8Array.from([4, 5, 6]));
  h.useDownloadAs.mockReturnValue({
    available: true,
    formats: [DOCX],
    status: { phase: 'idle' },
    start: h.start,
    book: null,
    refreshBook: vi.fn(),
    cancel: vi.fn(),
    dismiss: vi.fn(),
  });
});

afterEach(() => {
  cleanup();
  setImportServiceForTests(undefined);
  vi.clearAllMocks();
});

describe('ImportDialog persistence rescue', () => {
  it('retains converted bytes and offers project, source, and current-document downloads after a flush failure', async () => {
    const { onClose } = renderFailedFlush();
    await startImport();

    const warning = await screen.findByRole('alert');
    expect(warning.textContent).toMatch(/not saved/i);
    expect(warning.textContent).toMatch(/download/i);
    expect(screen.getByRole('button', { name: importDoc.rescueProjectZip })).toBeTruthy();
    expect(screen.getByRole('button', { name: importDoc.rescueQmd })).toBeTruthy();
    expect(screen.getByRole('button', { name: importDoc.rescueOriginal })).toBeTruthy();
    expect(screen.getByText(/Reader warning/)).toBeTruthy();
    expect(h.useDownloadAs).toHaveBeenCalledWith('report.qmd', outcome.qmd, true);
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: importDoc.rescueProjectZip }));
    expect(h.exportZip).toHaveBeenCalledOnce();
    expect(h.zipSync).toHaveBeenCalledOnce();
    const [zipFiles, zipOptions] = h.zipSync.mock.calls[0];
    expect(Object.keys(zipFiles).sort()).toEqual(['index.qmd', 'report.qmd', 'report_media/pixel.png']);
    expect(zipFiles['report_media/pixel.png']).toEqual(outcome.media[0].bytes);
    expect(zipOptions).toEqual({ level: 6 });
    expect(h.saveBlob).toHaveBeenCalledWith(expect.any(Blob), 'project-rescue.zip');

    fireEvent.click(screen.getByRole('button', { name: download.buttonLabel }));
    fireEvent.click(screen.getByRole('menuitem', { name: DOCX.label }));
    expect(h.start).toHaveBeenCalledWith(DOCX);

    fireEvent.click(screen.getByRole('button', { name: importDoc.rescueQmd }));
    expect(h.saveBlob).toHaveBeenCalledWith(expect.any(Blob), 'report.qmd');
    const qmdBlob = h.saveBlob.mock.calls.at(-1)?.[0] as Blob;
    expect(await blobText(qmdBlob)).toBe(outcome.qmd);

    fireEvent.click(screen.getByRole('button', { name: importDoc.rescueOriginal }));
    expect(h.saveBlob).toHaveBeenCalledWith(expect.any(File), 'report.docx');
  });

  it('keeps the persistence warning and converted bytes mounted when dismissal is attempted', async () => {
    const { onClose } = renderFailedFlush();
    await startImport();
    await screen.findByRole('alert');

    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));

    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole('alert').textContent).toMatch(/not saved/i);
    expect(screen.getByRole('button', { name: importDoc.rescueProjectZip })).toBeTruthy();
  });

  it('does not turn an ordinary transactional refusal into a persistence rescue', async () => {
    const service = createStubImportService();
    setImportServiceForTests({ ...service, importDocument: async () => outcome });
    const onClose = vi.fn();
    render(
      <ImportDialog
        request={{ kind: 'import', file: new File(['source'], 'report.docx'), folder: '' }}
        folders={[]}
        existingPaths={[]}
        onClose={onClose}
        commit={async () => ({
          ok: false,
          diagnostics: [{ origin: 'host', kind: 'error', code: 'import-write-failed', message: 'A file appeared.', path: 'report.qmd' }],
        })}
      />,
    );
    await startImport();

    const report = await screen.findByTestId('import-report');
    expect(within(report).getByText(importDoc.reportFailed)).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('button', { name: importDoc.rescueProjectZip })).toBeNull();
    fireEvent.click(closeButton());
    expect(onClose).toHaveBeenCalledOnce();
  });
});

function closeButton() {
  return screen.getAllByRole('button', { name: importDoc.close }).find((button) => button.classList.contains('primary'))!;
}

function blobText(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsText(blob);
  });
}
