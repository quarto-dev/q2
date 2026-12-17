import { describe, expect, it } from 'vitest';
import { BOOK_FORMATS } from '../pandoc/formatKeys';

describe('BOOK_FORMATS', () => {
  // D3: a TeX family format is never a whole-book format (plan 8.9).
  it('does not include the TeX family keys', () => {
    expect(BOOK_FORMATS).not.toContain('latex');
    expect(BOOK_FORMATS).not.toContain('latex-pdf');
    expect(BOOK_FORMATS).toEqual(['docx', 'typst', 'typst-pdf', 'epub']);
  });
});
