import { describe, it, expect } from 'vitest';
import { download } from './strings';

describe('the "neither" strings for the TeX family (plan 8.5b)', () => {
  it.each(['pdf', 'latex-pdf', 'latex'])('word %s for LaTeX in the browser-only host', (key) => {
    expect(download.neitherTitle(key)).toContain(key === 'latex' ? 'latex' : 'pdf');
    expect(download.neitherBody(key)).toContain('LaTeX');
    expect(download.neitherBody(key)).toContain('format: typst');
    expect(download.neitherDescription(key)).toContain('LaTeX');
    expect(download.neitherDescription(key)).toContain('format: typst');
  });

  it('keeps the generic wording for other formats', () => {
    expect(download.neitherBody('docx2')).not.toContain('LaTeX');
  });
});
