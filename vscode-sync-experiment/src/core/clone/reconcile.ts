/**
 * The one serialized per-file reconcile of clone mode (GS-12c, decision AV; design note
 * `claude-notes/designs/git-epochs-one-attachment-reconcile.md` section 1.3), modeled on the hub's
 * `sync_document_gated`. Every disk-to-document merge and every document-to-disk write of an attached, unbound file
 * passes through here, so a remote edit that reached the document since the last sync is never reverted or applied
 * twice. The merge forks at the baseline's heads with `changeAt`; the write persists an intent first (decision BO).
 * vscode-free.
 */
import { updateText } from '@automerge/automerge-repo/slim';
import { inferMimeType, isBinaryDocument, isTextDocument } from '@quarto/quarto-automerge-schema';
import type { FileDoc } from '../create-folder';
import type { Attachments } from './attachments';
import { diskBaselineKey, docTextAt, docValueKey, usableBaseline } from './baseline';
import type { DiskContent } from './clone-sync';
import type { UrlHeads } from '@automerge/automerge-repo/slim';
import { lookBack } from './recovery';

/** The look-back's bounds (decision AW): the last 50 changes, 2 seconds per file. */
const LOOK_BACK = { limit: 50, budgetMs: 2000 };

export type MergeOutcome = 'merged' | 'merged-at-current' | 'unchanged' | 'skipped-equal' | 'no-baseline' | 'backstop' | 'inapplicable';
/** `heads`: the baseline's heads after the call, when set. */
export type MergeResult = { outcome: MergeOutcome; heads?: UrlHeads };

export interface ReconcileHost {
  readDisk(rel: string): Promise<DiskContent | null>;
  /** `CloneHost.writeDoc`: the document to the file, with no own-write bookkeeping. */
  writeDoc(rel: string, doc: FileDoc): Promise<void>;
  isBound(rel: string): boolean;
  /** The disk-event backstop adapter: true when it requested a decision. GS-13b supplies the body. */
  backstop(rel: string, disk: DiskContent): boolean;
  /** Decision BF: the file participates and its attachment's blob differs from HEAD's blob for it. Synchronous. */
  staleBlob(rel: string): boolean;
  /** Request a decision for `rel` through the one request path of the backstop and its per-file latch (GS-13b). */
  requestDecision(rel: string): void;
  /** Called by `Attachments.writeWithIntent` after the write, when no buffer is open for the file. */
  noteDiskRewritten(rel: string): void;
}

/** Decision AZ: what differs between the two modes. Clone: `{ absentDisk: 'skip', warnNoBaseline: true }`. */
export interface ReconcileMode {
  /**
   * A file missing from the disk: `skip` (clone: sparse checkout, RF5) or `write` the document (mirror).
   * The `write` branch is the pinned behavior that a doc change rewrites a file that is missing on disk.
   */
  absentDisk: 'skip' | 'write';
  /** Log the no-baseline fallback (clone). A mirror has no baseline by design, so it stays silent. */
  warnNoBaseline: boolean;
}
export const CLONE_MODE: ReconcileMode = { absentDisk: 'skip', warnNoBaseline: true };
export const MIRROR_MODE: ReconcileMode = { absentDisk: 'write', warnNoBaseline: false };

export interface MergeOptions {
  message?: string;
  noBaseline?: 'merge-at-current' | 'skip';
  backstop?: boolean;
}

interface FileChain {
  running: Promise<MergeResult> | null;
  queued: { ungated: boolean; writeOnly: boolean; promise: Promise<MergeResult> } | null;
}

/** `ungated`: run while the gate is closed. `writeOnly`: a document change, so write the document and never merge the disk. */
export interface ReconcileOptions {
  ungated?: boolean;
  writeOnly?: boolean;
}

/** Raw equality of the disk and a document: text string for string, binary by key. */
function docEqualsDisk(doc: FileDoc | undefined, d: DiskContent): boolean {
  if (!doc) return false;
  if (d.kind === 'text') return isTextDocument(doc) && doc.text === d.text;
  return isBinaryDocument(doc) && docValueKey(doc) === diskBaselineKey(d);
}

const sameDisk = (a: DiskContent, b: DiskContent): boolean =>
  a.kind === 'text' ? b.kind === 'text' && a.text === b.text : b.kind === 'binary' && diskBaselineKey(a) === diskBaselineKey(b);

export class Reconciler {
  deferred: Set<string> = new Set();
  private readonly chains = new Map<string, FileChain>();

  constructor(
    private readonly d: {
      attachments: Attachments;
      host: ReconcileHost;
      gateClosed: () => boolean;
      log: (l: string) => void;
      /** Unix seconds for a change's `time` (the injected clock when there is one). */
      now?: () => number;
      /** Default: clone mode. */
      mode?: ReconcileMode;
    },
  ) {}

  /**
   * Steps 1, 3, 4, and 5 of the rule (no BF guard and no write). Defaults: `noBaseline: 'skip'` and `backstop: false`.
   * A rejected read rejects (the callers are decisions, which treat it as a read failure).
   */
  async mergeDisk(rel: string, o: MergeOptions = {}): Promise<MergeResult> {
    const a = this.d.attachments.get(rel);
    if (!a || a.state !== 'attached' || !a.handle) return { outcome: 'inapplicable' };
    const disk = await this.d.host.readDisk(rel);
    if (!disk) return { outcome: 'inapplicable' };
    if (this.d.attachments.get(rel) !== a) return { outcome: 'inapplicable' };
    return this.merge(rel, disk, { guard: false, noBaseline: o.noBaseline ?? 'skip', backstop: o.backstop ?? false, message: o.message });
  }

  /** The whole rule, serialized per file and coalesced; resolves when the pass that includes this trigger has finished. */
  reconcile(rel: string, o: ReconcileOptions = {}): Promise<MergeResult> {
    const ungated = !!o.ungated;
    const writeOnly = !!o.writeOnly;
    let c = this.chains.get(rel);
    if (!c) this.chains.set(rel, (c = { running: null, queued: null }));
    if (!c.running) return this.launch(rel, c, ungated, writeOnly);
    if (c.queued) {
      c.queued.ungated ||= ungated;
      c.queued.writeOnly &&= writeOnly; // a disk trigger in the batch makes the pass a full one
      return c.queued.promise;
    }
    const q: { ungated: boolean; writeOnly: boolean; promise: Promise<MergeResult> } = { ungated, writeOnly, promise: null as never };
    q.promise = c.running
      .catch(() => undefined)
      .then(() => {
        c!.queued = null;
        return this.launch(rel, c!, q.ungated, q.writeOnly);
      });
    c.queued = q;
    return q.promise;
  }

  private launch(rel: string, c: FileChain, ungated: boolean, writeOnly: boolean): Promise<MergeResult> {
    const p: Promise<MergeResult> = this.pass(rel, ungated, writeOnly).finally(() => {
      if (c.running === p) c.running = null;
    });
    c.running = p;
    return p;
  }

  /** The gate reopened: run the pass for every deferred file. */
  async drainDeferred(): Promise<void> {
    const rels = [...this.deferred];
    this.deferred.clear();
    await Promise.all(rels.map((rel) => this.reconcile(rel).catch((e: unknown) => this.d.log(`reconcile ${rel} failed: ${String(e)}`))));
  }

  private async pass(rel: string, ungated: boolean, writeOnly = false): Promise<MergeResult> {
    const { attachments, host } = this.d;
    const inapplicable: MergeResult = { outcome: 'inapplicable' };
    const a = attachments.get(rel);
    // A bound buffer owns its file: the binding and the editor's autosave write it, so a bound file's pass returns at once.
    // An external edit to a bound file with a dirty buffer therefore keeps the typed text (VS Code keeps a dirty buffer)
    // and the external text reaches the document by neither this pass nor a decision's reconcile: the accepted case (GS-15).
    if (!a || a.state !== 'attached' || !a.handle || host.isBound(rel)) return inapplicable;
    if (!ungated && this.d.gateClosed()) {
      this.deferred.add(rel);
      return inapplicable;
    }
    let disk: DiskContent | null;
    try {
      disk = await host.readDisk(rel);
    } catch (e) {
      this.d.log(`reconcile ${rel}: could not read the disk: ${e instanceof Error ? e.message : String(e)}`);
      return inapplicable;
    }
    if (!disk) {
      // mirror: a document change writes a missing file. A disk event never does: it may race the file's deletion.
      if (!writeOnly || this.d.mode?.absentDisk !== 'write' || attachments.get(rel) !== a) return inapplicable;
      await attachments.writeWithIntent(rel, a.handle);
      return inapplicable;
    }
    if (!ungated && this.d.gateClosed()) {
      this.deferred.add(rel);
      return inapplicable;
    }
    if (attachments.get(rel) !== a || host.isBound(rel)) return inapplicable;
    if (writeOnly) {
      // a document change: with no baseline the disk cannot be told from an older state, so merging it would revert
      // the change that just arrived; write the document over the disk instead (step 6 alone)
      await this.write(rel, a.handle, disk, ungated);
      return { outcome: 'unchanged' };
    }
    const result = await this.merge(rel, disk, {
      guard: true,
      noBaseline: ungated ? 'skip' : 'merge-at-current',
      backstop: !ungated,
      ungated,
    });
    if (result.outcome === 'inapplicable' || result.outcome === 'backstop' || result.outcome === 'no-baseline') return result;
    await this.write(rel, a.handle, disk, ungated);
    if (attachments.get(rel) === a) a.suspect = false; // the first completed pass: every later pass follows the steady-state rule
    return result;
  }

  /** Steps 1 to 5. Returns `inapplicable` for the stale-blob guard (step 2). */
  private async merge(
    rel: string,
    disk: DiskContent,
    o: { guard: boolean; noBaseline: 'merge-at-current' | 'skip'; backstop: boolean; message?: string; ungated?: boolean },
  ): Promise<MergeResult> {
    const { attachments, host } = this.d;
    const a = attachments.get(rel)!;
    const handle = a.handle!;
    const dkey = diskBaselineKey(disk);
    const dtext = disk.kind === 'text' ? disk.text : undefined;
    // 1. the document already equals the disk
    if (docEqualsDisk(handle.doc(), disk)) {
      await attachments.setBaseline(rel, dkey, handle.heads(), dtext);
      return { outcome: 'skipped-equal', heads: handle.heads() };
    }
    // 2. decision BF: no merge, no write
    if (o.guard && host.staleBlob(rel)) {
      host.requestDecision(rel);
      return { outcome: 'inapplicable' };
    }
    // 3. the recovery look-back (GS-12d): a suspect file's plain reconcile only (decision BH: a `message` skips it).
    if (a.suspect && o.guard && !o.message && a.baseline) {
      const differsFromBaseline =
        disk.kind === 'text' ? disk.text !== (a.baselineText ?? docTextAt(handle, a.baseline.heads)) : dkey !== a.baseline.key;
      if (differsFromBaseline) {
        const heads = lookBack(handle, disk, { ...LOOK_BACK, log: (l) => this.d.log(`reconcile ${rel}: ${l}`) });
        if (heads) {
          // the disk is an earlier state of the document: the write that would have updated it never landed, so nothing merges
          await attachments.setBaseline(rel, dkey, heads, dtext);
          return { outcome: 'unchanged', heads };
        }
      }
    }
    // 4.
    if (!usableBaseline(a)) {
      if (o.noBaseline === 'skip') return { outcome: 'no-baseline' };
      if (this.d.mode?.warnNoBaseline ?? true) this.d.log(`reconcile ${rel}: no baseline, merging the disk at the document's current state`);
      this.change(handle, rel, disk, null, o.message);
      await attachments.setBaseline(rel, dkey, handle.heads(), dtext);
      return { outcome: 'merged-at-current', heads: handle.heads() };
    }
    // 5.
    const baseline = a.baseline!;
    const differs =
      disk.kind === 'text' ? disk.text !== (a.baselineText ?? docTextAt(handle, baseline.heads)) : dkey !== baseline.key;
    if (!differs) return { outcome: 'unchanged' };
    if (o.backstop && host.backstop(rel, disk)) return { outcome: 'backstop' };
    const h = this.change(handle, rel, disk, baseline.heads, o.message);
    await attachments.setBaseline(rel, dkey, h ?? baseline.heads, dtext);
    return h ? { outcome: 'merged', heads: h } : { outcome: 'unchanged', heads: baseline.heads };
  }

  /** The text or the bytes of the disk as a change on the document: at `heads` (changeAt), or at the current state when null. */
  private change(
    handle: NonNullable<ReturnType<Attachments['get']>>['handle'] & object,
    rel: string,
    disk: DiskContent,
    heads: UrlHeads | null,
    message?: string,
  ): UrlHeads | undefined {
    const fn = (doc: unknown): void => {
      if (disk.kind === 'text') updateText(doc as never, ['text'], disk.text);
      else {
        const d = doc as { content: Uint8Array; hash: string; mimeType: string };
        d.content = disk.bytes;
        d.hash = diskBaselineKey(disk);
        d.mimeType = inferMimeType(rel);
      }
    };
    const opts = message ? { message, time: this.d.now?.() ?? Math.floor(Date.now() / 1000) } : undefined;
    if (heads) return handle.changeAt(heads, fn as never, opts as never);
    handle.change(fn as never, opts as never);
    return handle.heads();
  }

  /** Step 6: write the document when it differs from the disk, behind the write intent. */
  private async write(rel: string, handle: NonNullable<ReturnType<Attachments['get']>>['handle'] & object, disk: DiskContent, ungated: boolean): Promise<void> {
    const { attachments, host } = this.d;
    // one snapshot: no await between the comparison and the intent's own snapshot of the document and heads
    const doc = handle.doc();
    if (docEqualsDisk(doc, disk) || docValueKey(doc) === null) return;
    this.d.log(`reconcile ${rel}: writing the document over the disk (${disk.kind === 'text' ? JSON.stringify(disk.text.slice(0, 30)) : 'binary'} -> ${JSON.stringify((doc as { text?: string }).text?.slice(0, 30))})`);
    const wrote = await attachments
      .writeWithIntent(rel, handle, {
        recheck: async () => {
          if (!ungated && this.d.gateClosed()) return false;
          const again = await host.readDisk(rel).catch(() => null);
          return !!again && sameDisk(again, disk);
        },
      })
      .catch((e: unknown) => {
        this.d.log(`reconcile ${rel}: write failed: ${e instanceof Error ? e.message : String(e)}`);
        return true;
      });
    if (!wrote) this.deferred.add(rel);
  }
}
