import { describe, expect, it } from 'vitest';
import { strToU8, unzipSync, zipSync } from 'fflate';
import type { ImportOutcome } from '../pandoc/importService';
import { createImportRescueZip } from './importRescue';

const decoder = new TextDecoder();

describe('createImportRescueZip', () => {
  it('retains the current project and overlays every converted document and media byte', () => {
    const currentProject = zipSync({
      'index.qmd': strToU8('# Existing project\n'),
      'report.qmd': strToU8('stale in-memory contents'),
      'assets/existing.txt': strToU8('keep me'),
    });
    const outcome: Extract<ImportOutcome, { ok: true }> = {
      ok: true,
      qmd: '# Rescued\n',
      media: [
        { projectPath: 'report_media/one.png', bytes: Uint8Array.from([0, 1, 2, 255]), mimeType: 'image/png' },
        { projectPath: 'report_media/two.svg', bytes: strToU8('<svg/>'), mimeType: 'image/svg+xml' },
      ],
      diagnostics: [],
    };

    const rescued = unzipSync(createImportRescueZip(outcome, 'report.qmd', () => currentProject));

    expect(decoder.decode(rescued['index.qmd'])).toBe('# Existing project\n');
    expect(decoder.decode(rescued['assets/existing.txt'])).toBe('keep me');
    expect(decoder.decode(rescued['report.qmd'])).toBe('# Rescued\n');
    expect(Array.from(rescued['report_media/one.png'])).toEqual([0, 1, 2, 255]);
    expect(decoder.decode(rescued['report_media/two.svg'])).toBe('<svg/>');
  });
});
