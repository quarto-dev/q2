/**
 * R0's recorded documents (`crates/quarto-core/tests/fixtures/pandoc-recordings`) as inputs for
 * the pandoc.wasm parity net (pandoc-host H3), for the formats the P7 goldens do not cover:
 * typst, pptx and epub. Each recording keeps its document directory under
 * `fs/__q2_doc__/` and native pandoc's output under `reference/`. Node-only.
 *
 * The document is seeded into the VFS at `/__q2_doc__`, the directory the reference was
 * produced in, so paths that reach the output (typst image paths, docx descriptions) are the
 * same on both sides; the replay directory in the references is mapped by
 * `relocateReferenceText`.
 */
import { readFileSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { RECORDINGS, relocateReferenceText } from './pandocRecordings';

export const DOC_DIR = '/__q2_doc__';
export const RECORDED_FORMATS = ['typst', 'pptx', 'epub'] as const;
export type RecordedFormat = (typeof RECORDED_FORMATS)[number];

export interface RecordedDoc {
  name: string;
  format: RecordedFormat;
  /** Document-relative path of the `.qmd`. */
  qmd: string;
  files: { path: string; bytes: Uint8Array }[];
  referencePath: string;
  /** File extension of the output (`typ`, `pptx`, `epub`). */
  outputExt: string;
}

function walk(dir: string, rel = ''): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = path.join(dir, n);
    return statSync(p).isDirectory() ? walk(p, `${rel}${n}/`) : [`${rel}${n}`];
  });
}

/**
 * The recordings a single-document Rust request can reproduce. A `synthetic` recording
 * holds an AST no qmd produces, and a project recording (a book) is a whole-project
 * render; `downloadBook.wasm.test.ts` covers books.
 */
export function recordedDocs(): RecordedDoc[] {
  const docs: RecordedDoc[] = [];
  const synthetic = new Set(
    (JSON.parse(readFileSync(path.join(RECORDINGS, 'corpus-manifest.json'), 'utf8')) as { recording: string; class: string }[])
      .filter((row) => row.class === 'synthetic')
      .map((row) => row.recording),
  );
  for (const name of readdirSync(RECORDINGS).sort()) {
    const m = /^(.+)-(typst|pptx|epub)$/.exec(name);
    if (!m) continue;
    const dir = path.join(RECORDINGS, name);
    const docDir = path.join(dir, 'fs/__q2_doc__');
    const rels = walk(docDir);
    if (synthetic.has(name) || rels.includes('_quarto.yml')) continue;
    const qmds = rels.filter((r) => r.endsWith('.qmd') && !r.includes('/'));
    if (qmds.length !== 1) throw new Error(`${name}: expected exactly one top-level .qmd, found ${qmds.join(',')}`);
    const meta = JSON.parse(readFileSync(path.join(dir, 'meta.json'), 'utf8'));
    docs.push({
      name,
      format: m[2] as RecordedFormat,
      qmd: qmds[0],
      files: rels.map((r) => {
        const b = readFileSync(path.join(docDir, r));
        return { path: r, bytes: new Uint8Array(b.buffer, b.byteOffset, b.byteLength).slice() };
      }),
      referencePath: path.join(dir, meta.reference),
      outputExt: path.extname(meta.reference).slice(1),
    });
  }
  return docs;
}

/** The reference's extraction text, with the native replay directory mapped into request layout. */
export function referenceText(doc: RecordedDoc, extractText: (file: string) => string): string {
  return relocateReferenceText(extractText(doc.referencePath), doc.name);
}

/** One document of the argv matrix (`crates/quarto-core/tests/fixtures/pandoc-argv-matrix`): `doc.qmd` plus the files it needs. */
export interface MatrixDoc {
  name: string;
  /** Case-relative paths (`doc.qmd`, `refs.bib`, ...); seed each at `${DOC_DIR}/<path>` and render `${DOC_DIR}/doc.qmd`. */
  files: { path: string; bytes: Uint8Array }[];
}

const MATRIX = fileURLToPath(new URL('../../../crates/quarto-core/tests/fixtures/pandoc-argv-matrix', import.meta.url));

/** The argv-matrix cases in name order, as `{ name, files }` (the neighbour of `recordedDocs()`). Node-only. */
export function matrixDocs(): MatrixDoc[] {
  return readdirSync(MATRIX)
    .filter((n) => statSync(path.join(MATRIX, n)).isDirectory())
    .sort()
    .map((name) => ({
      name,
      files: walk(path.join(MATRIX, name)).map((r) => {
        const b = readFileSync(path.join(MATRIX, name, r));
        return { path: r, bytes: new Uint8Array(b.buffer, b.byteOffset, b.byteLength).slice() };
      }),
    }));
}
