/** Startup inputs (G10; decisions BB, BQ): the version 2 record shape, its entry check, and the pure per-file inputs. */

/** One file's entry in the version 2 startup record (decisions BB and BQ). */
export interface RecordEntry {
  /** Null only in state `detached` (decision BQ): decided at this blob with nothing shared to attach to. */
  doc: string | null;
  blob: string | null;
  gen: number | null;
  state: 'attached' | 'detached' | 'removed';
  /** `heads` are the UrlHeads strings; the record reader casts them. */
  baseline: { key: string; heads: string[] } | null;
  pending: { key: string; heads: string[] } | null;
}

export interface RecordV2 {
  head: string;
  clean: boolean;
  files: Record<string, RecordEntry>;
}

const isStr = (x: unknown): x is string => typeof x === 'string';
const isKeyHeads = (x: unknown): boolean =>
  x === null || (typeof x === 'object' && isStr((x as any).key) && Array.isArray((x as any).heads) && (x as any).heads.every(isStr));

/** The loader's per-entry check: the field shapes, and `doc` non-null unless `state === 'detached'`. */
export function isValidEntry(e: unknown): e is RecordEntry {
  if (typeof e !== 'object' || e === null) return false;
  const r = e as Record<string, unknown>;
  if (r.state !== 'attached' && r.state !== 'detached' && r.state !== 'removed') return false;
  if (r.doc === null || r.doc === undefined) {
    if (r.state !== 'detached') return false;
  } else if (!isStr(r.doc)) return false;
  if (!(r.blob === null || isStr(r.blob))) return false;
  if (!(r.gen === null || typeof r.gen === 'number')) return false;
  return isKeyHeads(r.baseline) && isKeyHeads(r.pending ?? null);
}

export interface StartupFileInput {
  blobChanged: boolean;
  baseline: 'use' | 'none';
  stayDetached: boolean;
}

/**
 * The pure per-file inputs of the startup decision. `blobs` is HEAD's path-to-blob map. `checks[path].headsKnown`:
 * the I/O layer found the baseline's heads in the document's history. A corrupt or version 1 record arrives as null.
 */
export function startupInputs(
  record: RecordV2 | null,
  blobs: Record<string, string>,
  checks: Record<string, { headsKnown: boolean }>,
): { recordedHead: string | null; files: Record<string, StartupFileInput> } {
  const files: Record<string, StartupFileInput> = {};
  for (const [path, blob] of Object.entries(blobs)) {
    const e = record?.files[path];
    const blobChanged = !e || e.blob === null || e.blob !== blob;
    const use = !!e && e.baseline !== null && checks[path]?.headsKnown === true;
    files[path] = {
      blobChanged,
      baseline: use ? 'use' : 'none',
      stayDetached: !!e && e.state === 'detached' && !blobChanged,
    };
  }
  return { recordedHead: record ? record.head : null, files };
}
