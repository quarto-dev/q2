/**
 * Baseline helpers (GS-12a): the text or key of a document at given heads, and whether an attachment's recorded
 * baseline is usable. Heads are `UrlHeads` (what `handle.heads()` and `handle.view` take); `A.hasHeads` takes the hex
 * form, so the conversion lives here and nowhere else. Never calls `handle.history()` (unusably slow).
 */
import { next as A } from '@automerge/automerge/slim';
import { decodeHeads, type DocHandle, type UrlHeads } from '@automerge/automerge-repo/slim';
import { isBinaryDocument, isTextDocument } from '@quarto/quarto-automerge-schema';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import type { FileDoc } from '../create-folder';
import type { Attachment } from './attachments';
import type { DiskContent } from './clone-sync';

/** The baseline key of a document value: text keyed as CRLF-normalized text, binary by its bytes. Null for an invalid document. */
export function docValueKey(doc: FileDoc | undefined): string | null {
  if (!doc) return null;
  if (isTextDocument(doc)) return baselineKey(Buffer.from(doc.text, 'utf8'), false);
  if (isBinaryDocument(doc)) return baselineKey(doc.content, true);
  return null;
}

/** The baseline key of what a peer read from the disk: CRLF-normalized text, or a byte hash for a binary. */
export function diskBaselineKey(d: DiskContent): string {
  return d.kind === 'text' ? baselineKey(Buffer.from(d.text, 'utf8'), false) : baselineKey(d.bytes, true);
}

/** True when `heads` are all in the document's history. */
export function hasHeads(handle: DocHandle<FileDoc>, heads: UrlHeads): boolean {
  const doc = handle.doc();
  if (!doc) return false;
  try {
    return A.hasHeads(doc as never, decodeHeads(heads));
  } catch {
    return false;
  }
}

function docAt(handle: DocHandle<FileDoc>, heads: UrlHeads): FileDoc | undefined {
  try {
    return handle.view(heads).doc();
  } catch {
    return undefined;
  }
}

/** The key of the document at `heads`, or null when the heads are not in its history. */
export function docKeyAt(handle: DocHandle<FileDoc>, heads: UrlHeads): string | null {
  if (!hasHeads(handle, heads)) return null;
  return docValueKey(docAt(handle, heads));
}

/** The raw text of a text document at `heads`; null for a binary document or heads not in the history. */
export function docTextAt(handle: DocHandle<FileDoc>, heads: UrlHeads): string | null {
  if (!hasHeads(handle, heads)) return null;
  const doc = docAt(handle, heads);
  return doc && isTextDocument(doc) ? doc.text : null;
}

/** The heads are in the history and the document at them hashes to the key. */
export function usableBaseline(a: Attachment): boolean {
  if (!a.baseline || !a.handle) return false;
  return docKeyAt(a.handle, a.baseline.heads) === a.baseline.key;
}
