import { describe, expect, it, vi } from 'vitest';
import type { PandocFormatInfo } from '@quarto/preview-runtime';
import { MENU_FORMATS, createPdfPreviewController, formatByKey, selectMenuFormats, withOutputExt } from './downloadService';
import { isPdfArtifactKey } from './formatKeys';
import { isPreviewEmbed } from './featureFlag';
import { getPandocFormats } from '@quarto/preview-runtime';
import { getPreviewPandocRunner } from './pandocService';

vi.mock('./featureFlag', async (importOriginal) => ({ ...(await importOriginal<typeof import('./featureFlag')>()), isPreviewEmbed: vi.fn(() => false) }));
vi.mock('@quarto/preview-runtime', async (importOriginal) => ({ ...(await importOriginal<typeof import('@quarto/preview-runtime')>()), getPandocFormats: vi.fn(() => []) }));

const row = (key: string, extra: Partial<PandocFormatInfo> = {}): PandocFormatInfo => ({
  key,
  label: key.toUpperCase(),
  extension: key === 'typst' ? 'typ' : key,
  mime: 'x/y',
  available: true,
  hidden: false,
  native_only: false,
  ...extra,
});
const TABLE = [row('docx'), row('odt'), row('pptx'), row('epub'), row('typst'), row('typst-pdf')];

describe('selectMenuFormats', () => {
  it('offers every format the Rust table has, in its order', () => {
    expect(MENU_FORMATS).toEqual(['docx', 'odt', 'pptx', 'epub', 'typst', 'typst-pdf', 'latex', 'latex-pdf']);
    expect(selectMenuFormats(TABLE, false).map((f) => f.key)).toEqual(['docx', 'odt', 'pptx', 'epub', 'typst', 'typst-pdf']);
  });

  it('keeps the Rust table order and drops hidden and unavailable rows', () => {
    const all = ['docx', 'odt', 'pptx', 'epub', 'typst', 'typst-pdf'];
    expect(selectMenuFormats(TABLE, false, all).map((f) => f.key)).toEqual(['docx', 'odt', 'pptx', 'epub', 'typst', 'typst-pdf']);
    expect(selectMenuFormats([row('docx', { available: false }), row('typst-pdf', { hidden: true })], false, all)).toEqual([]);
  });

  it('offers the embed every row the native route accepts (available, not hidden): odt, typst and PDF join', () => {
    expect(selectMenuFormats(TABLE, true).map((f) => f.key)).toEqual(['docx', 'odt', 'pptx', 'epub', 'typst', 'typst-pdf']);
    expect(selectMenuFormats([row('docx', { available: false }), row('typst-pdf', { hidden: true })], true)).toEqual([]);
  });

  it('carries the extension and mime the download uses', () => {
    expect(selectMenuFormats([row('typst')], false, ['typst'])[0]).toEqual({ key: 'typst', label: 'TYPST', extension: 'typ', mime: 'x/y' });
  });
});

describe('native-only rows (plan 8.5a)', () => {
  const LATEX = row('latex-pdf', { available: false, native_only: true, extension: 'pdf' });
  const ALL = [...MENU_FORMATS];
  const LATEX_SRC = row('latex', { available: false, native_only: true, extension: 'tex', label: 'LaTeX source (.tex)' });

  it('are left out of the menu outside the embed, even when allowed', () => {
    expect(selectMenuFormats([...TABLE, LATEX], false, ALL).map((f) => f.key)).not.toContain('latex-pdf');
  });

  it('join the embed menu when allowed, and stay out when not', () => {
    expect(selectMenuFormats([...TABLE, LATEX], true, ALL).map((f) => f.key)).toEqual([...TABLE.map((r) => r.key), 'latex-pdf']);
    expect(selectMenuFormats([...TABLE, LATEX], true, MENU_FORMATS.filter((k) => k !== 'latex-pdf')).map((f) => f.key)).toEqual(TABLE.map((r) => r.key));
  });

  // Plan 8.9 (D48): the Download-as menu offers `latex` and `latex-pdf` in the embed only, in the table's order.
  it('offers latex and latex-pdf in the embed by default, in the table order, and never in the browser-only host', () => {
    const table = [...TABLE, LATEX_SRC, LATEX];
    expect(selectMenuFormats(table, true).map((f) => f.key)).toEqual([...TABLE.map((r) => r.key), 'latex', 'latex-pdf']);
    expect(selectMenuFormats(table, false).map((f) => f.key)).toEqual(TABLE.map((r) => r.key));
    expect(selectMenuFormats(table, true).find((f) => f.key === 'latex')).toMatchObject({ extension: 'tex', label: 'LaTeX source (.tex)' });
  });

  it('finds the latex row in the embed and not in the browser-only host', () => {
    vi.mocked(getPandocFormats).mockReturnValue([...TABLE, LATEX_SRC, LATEX]);
    vi.mocked(isPreviewEmbed).mockReturnValue(true);
    expect(formatByKey('latex')?.key).toBe('latex');
    vi.mocked(isPreviewEmbed).mockReturnValue(false);
    expect(formatByKey('latex')).toBeUndefined();
  });

  it('are not offered in the embed when hidden', () => {
    expect(selectMenuFormats([{ ...LATEX, hidden: true }], true, ALL)).toEqual([]);
  });

  describe('formatByKey', () => {
    it('finds a native-only row in the embed and not in the browser-only host', () => {
      vi.mocked(getPandocFormats).mockReturnValue([...TABLE, LATEX]);
      vi.mocked(isPreviewEmbed).mockReturnValue(true);
      expect(formatByKey('latex-pdf')?.key).toBe('latex-pdf');
      vi.mocked(isPreviewEmbed).mockReturnValue(false);
      expect(formatByKey('latex-pdf')).toBeUndefined();
      expect(formatByKey('typst-pdf')?.key).toBe('typst-pdf');
    });
  });
});

describe('isPdfArtifactKey', () => {
  it('recognizes typst-pdf and latex-pdf and nothing else', () => {
    expect(isPdfArtifactKey('typst-pdf')).toBe(true);
    expect(isPdfArtifactKey('latex-pdf')).toBe(true);
    for (const key of ['pdf', 'typst', 'latex', 'docx', 'beamer', '']) expect(isPdfArtifactKey(key)).toBe(false);
  });
});

describe('withOutputExt', () => {
  const typst = { key: 'typst', label: 'Typst source (.typ)', extension: 'typ', mime: 'text/plain' };
  const resolved = (formats: { key: string; class: 'download' | 'neither'; extension?: string; declared?: string }[]) => ({ success: true as const, source: 'document' as const, formats });

  it("names a typst source download with the document's literal output-ext", () => {
    const out = withOutputExt(typst, resolved([{ key: 'typst', class: 'download', extension: 'typst' }]));
    expect(out).toEqual({ ...typst, extension: 'typst', label: 'Typst source (.typst)' });
  });

  it('leaves the row alone when the document carries no extension, or the resolve failed', () => {
    expect(withOutputExt(typst, resolved([{ key: 'typst', class: 'download' }]))).toBe(typst);
    expect(withOutputExt(typst, resolved([{ key: 'typst-pdf', class: 'download' }]))).toBe(typst);
    expect(withOutputExt(typst, { success: false, error: 'x' })).toBe(typst);
    expect(withOutputExt(typst, null)).toBe(typst);
  });

  it("carries an extension typst format's declared key onto the pdf row", () => {
    const pdf = { key: 'typst-pdf', label: 'PDF (.pdf)', extension: 'pdf', mime: 'application/pdf' };
    const out = withOutputExt(pdf, resolved([{ key: 'typst-pdf', class: 'download', declared: 'acme-typst' }]));
    expect(out).toEqual({ ...pdf, declared: 'acme-typst' });
  });

  it('does not touch another format whose key differs', () => {
    const docx = { key: 'docx', label: 'Word (.docx)', extension: 'docx', mime: 'x' };
    expect(withOutputExt(docx, resolved([{ key: 'typst', class: 'download', extension: 'typst' }]))).toBe(docx);
  });
});

describe('createPdfPreviewController: the warm option', () => {
  it('warm takes the preview pool from the warm runner; the fresh path never touches it', () => {
    const acquire = vi.spyOn(getPreviewPandocRunner(), 'acquire').mockImplementation(() => {});
    const release = vi.spyOn(getPreviewPandocRunner(), 'release').mockImplementation(() => {});
    const fresh = createPdfPreviewController(() => {}, { warm: false });
    fresh.acquire();
    fresh.release();
    expect(acquire).not.toHaveBeenCalled();
    const warm = createPdfPreviewController(() => {}, { warm: true });
    warm.acquire();
    warm.release();
    expect(acquire).toHaveBeenCalledTimes(1);
    expect(release).toHaveBeenCalledTimes(1);
    acquire.mockRestore();
    release.mockRestore();
  });

  it('the preview\'s runners are not the app-wide ones, so a Download and a preview never share a render slot', async () => {
    const { getPandoc } = await import('./pandocService');
    const { getPreviewTypstRunner, getTypst } = await import('../typst/typstService');
    expect(getPreviewPandocRunner()).not.toBe(getPandoc().runner);
    expect(getPreviewTypstRunner()).not.toBe(getTypst().runner);
    expect(getPreviewPandocRunner()).toBe(getPreviewPandocRunner());
  });
});
