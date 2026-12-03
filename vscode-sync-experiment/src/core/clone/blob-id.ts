/**
 * Git blob ids for the disk-event backstop (GS-13b, decision S): the twin of the hub's `disk_is_blob`
 * (`crates/quarto-hub/src/git_epochs.rs`). vscode-free and synchronous, so `reconcile` step 5 can call it without an await.
 */
import { createHash } from 'node:crypto';

/** SHA-1 of `blob <length>\0` plus the bytes, in hex: what `git hash-object --no-filters` prints. */
export function gitBlobId(bytes: Uint8Array): string {
  return createHash('sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
}

/**
 * True when the bytes are the blob. A CRLF variant of an LF blob also counts (finding F-107: a checkout with
 * `core.autocrlf` writes CRLF for an LF blob); the reverse does not.
 */
export function diskIsBlob(bytes: Uint8Array, blob: string): boolean {
  if (gitBlobId(bytes) === blob) return true;
  const folded: number[] = [];
  let changed = false;
  for (let i = 0; i < bytes.length; i++) {
    if (bytes[i] === 0x0d && bytes[i + 1] === 0x0a) {
      changed = true;
      continue;
    }
    folded.push(bytes[i]!);
  }
  return changed && gitBlobId(Uint8Array.from(folded)) === blob;
}
