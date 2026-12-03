/**
 * Node-only entry (`@quarto/quarto-git-epochs/baseline`): the extension's last-synced content key (decision T). It
 * hashes synchronously with `node:crypto`; the package root stays browser-safe and does not export it.
 */
import { createHash } from 'node:crypto';
import { normalizeText } from './arrival.js';

const sha256 = (data: string | Uint8Array): string => `sha256:${createHash('sha256').update(data).digest('hex')}`;

/**
 * `sha256:` and the hex digest of the CRLF-normalized UTF-8 text, or of the raw bytes when `binary`. Never sniffs:
 * the caller takes `binary` from the document kind.
 */
export function baselineKey(bytes: Uint8Array, binary: boolean): string {
  if (binary) return sha256(bytes);
  const text = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('utf8');
  return sha256(normalizeText(text));
}

/**
 * True when the checkpoint hash (`sha256:<hex>` of a text as read, or of the bytes for a binary file) equals the hash
 * of the disk, with line endings folded: raw, CRLF folded to LF, and LF expanded to CRLF. A binary file compares raw
 * bytes only. The TypeScript twin of the hub's `disk_eq_synced`, which takes the same `binary` flag.
 */
export function diskEqSynced(disk: Uint8Array, checkpointHash: string, binary: boolean): boolean {
  if (binary) return sha256(disk) === checkpointHash;
  if (sha256(disk) === checkpointHash) return true;
  const text = Buffer.from(disk.buffer, disk.byteOffset, disk.byteLength).toString('utf8');
  const lf = normalizeText(text);
  return sha256(lf) === checkpointHash || sha256(lf.replace(/\n/g, '\r\n')) === checkpointHash;
}
