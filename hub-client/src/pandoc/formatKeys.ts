/**
 * The hub wasm's key for "typst compiled to a PDF" (menu row, download and preview artifact). It is not a
 * document's `format:` value: `format: typst` resolves to it.
 */
export const TYPST_PDF_KEY = 'typst-pdf' as const;

/** Formats that offer a whole-book download from a chapter. */
export const BOOK_FORMATS: readonly string[] = ['docx', 'typst', TYPST_PDF_KEY, 'epub'];

/**
 * The key for "the TeX family's PDF" (`format: pdf`, `beamer`, `context` built to a PDF). Only the native
 * render route produces it; the browser-only host reports it unavailable (D32, D48).
 */
export const LATEX_PDF_KEY = 'latex-pdf' as const;

/**
 * The key for "the TeX source" (a `format: latex` document, and the "LaTeX source (.tex)" menu row). Only the native
 * render route produces it; the browser-only host reports it unavailable (D48).
 */
export const LATEX_SOURCE_KEY = 'latex' as const;

/** The keys of the PDF artifacts, whichever compiler builds them. */
export const PDF_ARTIFACT_KEYS: readonly string[] = [TYPST_PDF_KEY, LATEX_PDF_KEY];

/** Whether `key` is a PDF artifact (`typst-pdf` or `latex-pdf`). */
export const isPdfArtifactKey = (key: string): boolean => PDF_ARTIFACT_KEYS.includes(key);
