/**
 * Clone mode (GE-10): a folder that holds its own git clone follows its own checkout through the registry instead of
 * merging git's rewrites into a shared doc as if the user had typed them. Everything here is vscode-free; `ProjectSync`
 * supplies a `CloneHost` with the doc and disk operations.
 *
 * Decisions implemented: G9 (arrival), G10 (startup), G13 (removals), G14 (tracked and untracked files), G19 and G21
 * (identity re-verified at startup), G27 (detached files are inert).
 */
import { diskIsBlob } from './blob-id';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import * as path from 'node:path';
import type { DocHandle, Repo, UrlHeads } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import { isBinaryDocument, isBinaryExtension, isTextDocument } from '@quarto/quarto-automerge-schema';
import {
  ADOPT_CONFIRM,
  FILES_DETACHED,
  FILES_DETACHED_ONE,
  NOTICE_REVERT_BUFFER,
  NOTICE_STOPPED_SYNCING,
  NOTICE_STOPPED_SYNCING_ONE,
  DISCARD_CHANGE_MESSAGE,
  FILES_DETACHED_ACTIONS,
  FILES_JOINED_LIVE,
  FILES_JOINED_LIVE_ACTIONS,
  NUMBERS,
  arrive,
  arrivalCase,
  canonical,
  needsReevaluation,
  caseCollisions,
  decide as decideRow,
  plainCommits,
  formatNotice,
  liveElsewhere,
  normalizeText,
  type ArrivalCaseOutput,
  type ArrivalOutput,
  type ControllerProbe,
  type DecideOutput,
  type DecisionAction,
  type EventKind,
  type RegistryView,
} from '@quarto/quarto-git-epochs';
import type { NodeGitProbe } from '@quarto/quarto-git-epochs/probe';
import type { FileDoc } from '../create-folder';
import type { GateClock } from '../editor-gate';
import type { Notifier } from '../host';
import { type RepoIdentity, verifyIdentity } from './attach';
import { CloneGate } from './gate';
import { type PointerBatch, type PointerWriter, emptyBatch, isEmptyBatch } from './pointer-writer';
import { Attachments, isOwnWrite, type AttachHost, type Attachment, type WriteHooks } from './attachments';
import { diskBaselineKey, docTextAt } from './baseline';
import { CLONE_MODE, Reconciler, type MergeResult, type ReconcileHost } from './reconcile';
import { RecordQueue, readRecord, writeRecord } from './record';
import { RegistryClient } from './registry-client';

/** What a clone peer reads from the disk: the comparison key is CRLF-normalized text, or a byte hash. */
export type DiskContent = { kind: 'text'; text: string; key: string } | { kind: 'binary'; bytes: Uint8Array; key: string };

export type CloneEvent = Extract<EventKind, 'switched' | 'detached' | 'reattached' | 'held' | 'reset' | 'retired' | 'moved-forward' | 'seeded' | 'discarded'>;

/** The doc and disk operations clone mode needs from the sync engine. */
export interface CloneHost {
  root: string;
  repo: Repo;
  notifier: Notifier;
  log(line: string): void;
  handleOf(rel: string): DocHandle<FileDoc> | undefined;
  attachedPaths(): string[];
  /** Make `rel` follow `handle`: moved message on the old doc, untrack, track and rebind; optionally write the disk. */
  switchTo(rel: string, handle: DocHandle<FileDoc>, o: { writeDisk: boolean }): Promise<void>;
  setInert(rel: string, inert: boolean): void;
  createDoc(rel: string, disk: DiskContent): DocHandle<FileDoc>;
  readDisk(rel: string): Promise<DiskContent | null>;
  writeBytes(rel: string, bytes: Uint8Array): Promise<void>;
  /** A buffer is bound to the file (the binding and the editor's autosave own the file). */
  isBound(rel: string): boolean;
  /** Bring every open buffer up to its doc: edits that arrived while the gate was closed were dropped. */
  reconcileOpenBuffers(): void;
  /** The re-pair's splice (GS-13c-2b): the buffer's difference from the binding's mirror, into the document at the mirror's heads. */
  spliceBuffer(rel: string): Promise<void>;
  /** Bring the buffer to the document's text and reset the binding's mirror to it, even while the gate is closed (awaited). */
  resetBuffer(rel: string): Promise<void>;
  /** Set the binding's mirror to the document's current text and heads, leaving the buffer alone (an owner's row 2 merged the disk). */
  resetMirror(rel: string): void;
  /** The open buffer's text, or null when no buffer is open. */
  bufferText(rel: string): string | null;
  /** Show the editor and revert the buffer to the disk, discarding its unsaved text (GS-13c-2c; the experimental setting). */
  revertBuffer(rel: string): Promise<void>;
  /** Follow the owner's pointer for the untracked files (G14) after the tracked ones are attached. */
  followPointer(untracked: (rel: string) => boolean, attach: (rel: string, handle: DocHandle<FileDoc>) => Promise<void>): Promise<void>;
  loadDoc(docId: string, signal: AbortSignal): Promise<DocHandle<FileDoc>>;
  logEvent(event: CloneEvent, rel: string, extra: { from?: string; to?: string; reason?: string }): Promise<void>;
  /** The bound buffer's mirror (text and heads), or null when no buffer is bound to the file. */
  mirrorOf(rel: string): { text: string; heads: UrlHeads } | null;
  /** A buffer is open for the file (open, not merely bound). */
  hasBuffer(rel: string): boolean;
  /** A buffer is open and has unsaved changes. */
  isBufferDirty(rel: string): boolean;
  /** `CloneHost.writeDoc`: the intent write's disk write (the document to the file). */
  writeDoc(rel: string, doc: FileDoc): Promise<void>;
  /** The detached or superseded set changed: refresh the status bar. */
  stateChanged?(): void;
}

export interface CloneSyncOptions {
  identity?: RepoIdentity;
  probe: NodeGitProbe;
  controllerProbe?: ControllerProbe;
  clock: GateClock;
  registry: RegistryClient;
  pointer: PointerWriter;
  isIgnored(rel: string): boolean;
  /** Test seam (GS-12d): awaited around the intent write's disk write. */
  writeHooks?: WriteHooks;
  /** Which column of the decision table this peer runs. GS-17a derives it; until then it is always `'clone'`. */
  role?: 'owner' | 'clone';
  /** The experimental setting (GS-13c-2c): revert a stale dirty buffer instead of only showing `NOTICE_REVERT_BUFFER`. Default false. */
  autoRevertDiscardedBuffers?: boolean;
  /** Test seam: awaited once per arriving file, after the case is chosen and before the disk guard re-reads the file. */
  beforeArrival?: (rel: string) => void | Promise<void>;
  /** Test seam: awaited before each attach; a throw makes that attach fail before it changes anything. */
  beforeAttach?: (rel: string) => void | Promise<void>;
  /** Test seam: applied to the pure decision's result just before `applyRow` acts on it. */
  rowOverride?: (rel: string, computed: DecideOutput | null) => DecideOutput | null;
}

export type DecisionRowNumber = 1 | 2 | 3 | 4 | 5 | 6;

/** What `applyRow` and `enact` share for one candidate file. */
interface RowContext {
  blob: string;
  a: Attachment | undefined;
  disk: DiskContent;
  canon: { doc: string; gen: number } | null;
  canonHandle: DocHandle<FileDoc> | null;
  batch: PointerBatch;
  T: string | undefined;
}

export class CloneRefusedError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'CloneRefusedError';
  }
}

const sha = (b: Uint8Array) => createHash('sha256').update(b).digest('hex');

export function docKey(doc: FileDoc | undefined): string | undefined {
  if (!doc) return undefined;
  if (isTextDocument(doc)) return normalizeText(doc.text);
  if (isBinaryDocument(doc)) return doc.hash;
  return undefined;
}

export interface CloneState {
  /** Which column of the decision table this folder runs (GS-17a). */
  role: 'owner' | 'clone';
  head: string | null;
  gateClosed: boolean;
  /** Why: the gate's mode, pending flag, and markers. Diagnostics only. */
  gate: string;
  /** rel path -> attached doc id. */
  attached: Record<string, string>;
  detached: string[];
  superseded: string[];
  /** Per path, the row the latest decision returned (1 to 6), or '-' for a path that was not a candidate. */
  lastRows: Record<string, DecisionRowNumber | '-'>;
  /** Decisions completed since this engine started, the startup decision included (`lastRows` holds the latest one's rows). */
  decisions: number;
}

export class CloneSync {
  private readonly probe: NodeGitProbe;
  private gate: CloneGate | null = null;
  private head: string | null = null;
  /** Participating (tracked, non-ignored) files and their blob ids at the last decision. */
  private blobs: Record<string, string> = {};
  readonly attachments: Attachments;
  private readonly records: RecordQueue;
  /** The HEAD of the last completed decision (null: nothing decided yet, so no record is written). */
  private decidedHead: string | null = null;
  private clean = false;
  /** The record read at startup: its entries restore the attachments, and its `clean` flag marks every file suspect when false. */
  private startRecord: Awaited<ReturnType<typeof readRecord>> = null;
  private readonly superseded = new Set<string>();
  /** Paths git removed: the doc is never written back over them (G13). */
  /** Per-file doc content at the moment the gate went pending: the "last synced" side of the classifier. */
  private snapshot = new Map<string, string>();
  /** The path whose file event is being reported to the gate and is this peer's own write (derived, not remembered). */
  private ownEvent: string | null = null;
  private readonly reconciler: Reconciler;
  /** Every per-file decision request that got through the latch, in order (a test measurement). */
  readonly decisionRequests: string[] = [];
  /** The per-file latch (GS-13b), the twin of the hub's `backstop_latch`: paths with a request outstanding until the next decision. */
  private readonly requestLatch = new Set<string>();
  private lastRows: Record<string, DecisionRowNumber | '-'> = {};
  private decisionCount = 0;
  /** The paths the latest decision's per-file loop could not act on (decision BF). */
  private dropped = new Set<string>();
  private reevalWanted = false;
  /** Paths whose detached `doc: null` entry already offered the shared version this session (GS-18b, decision BQ). */
  private readonly adoptOffered = new Set<string>();
  private deciding = false;
  /** True from the first step of the startup until its decision ends: bindings made meanwhile see a decision in progress. */
  private startingUp = false;
  private disposed = false;
  private batchNotices = { detached: new Set<string>(), joined: new Set<string>(), stopped: new Set<string>(), revert: new Set<string>() };
  /**
   * The detached paths that have seen a disk event since they detached (GS-13c-1). The reattach test runs only for
   * these, so it never runs for the rewrite that caused the detach (finding F-101). Not persisted.
   */
  private readonly eventSinceDetach = new Set<string>();
  private readonly unsubscribes: (() => void)[] = [];

  constructor(
    private readonly h: CloneHost,
    private readonly o: CloneSyncOptions,
  ) {
    this.probe = o.probe;
    this.records = new RecordQueue(
      h.root,
      () => (this.decidedHead === null ? null : { head: this.decidedHead, clean: this.clean, files: this.attachments.toRecord() }),
      (l) => h.log(l),
    );
    const host: AttachHost = {
      switchTo: (rel, handle, o) => h.switchTo(rel, handle, o),
      readDisk: (rel) => h.readDisk(rel),
      markBufferStale: (rel) => this.markBufferStale(rel),
      hasBuffer: (rel) => h.hasBuffer(rel),
      setInert: (rel, inert) => h.setInert(rel, inert),
      // `attach` marks the disk rewritten while a decision runs (git may have rewritten it). The startup decision attaches
      // every file of a first run over an untouched disk, so it does not count: only a write marks a file rewritten there.
      isDeciding: () => this.deciding && !this.startingUp,
      noteDiskRewritten: (rel) => {
        const a = this.attachments.get(rel);
        if (a) a.diskRewritten = true;
      },
    };
    // one object: the `IntentWriter` of `Attachments` and the host of the `Reconciler`
    const rhost: ReconcileHost = {
      readDisk: (rel) => h.readDisk(rel),
      writeDoc: (rel, doc) => h.writeDoc(rel, doc),
      isBound: (rel) => h.isBound(rel),
      backstop: (rel, disk) => this.backstop(rel, disk),
      staleBlob: (rel) => {
        const a = this.attachments.get(rel);
        return !!a && a.blob !== null && rel in this.blobs && a.blob !== this.blobs[rel];
      },
      requestDecision: (rel) => this.requestDecision(rel),
      noteDiskRewritten: (rel) => host.noteDiskRewritten(rel),
    };
    this.attachments = new Attachments(host, this.records, rhost, o.writeHooks);
    this.reconciler = new Reconciler({
      attachments: this.attachments,
      host: rhost,
      gateClosed: () => this.isClosed(),
      log: (l) => h.log(l),
      now: () => Math.floor(this.o.clock.now() / 1000),
      mode: CLONE_MODE,
    });
  }

  /**
   * Ask for a decision (decision S). Closes the gate; the decision runs after the quiet window. With a `rel`, the
   * request is latched per file: a second request for the same path is a no-op until the next decision, which clears
   * the latch at its start. The backstop and the stale-blob guard of decision BF both come through here.
   */
  requestDecision(rel?: string): void {
    if (!this.gate) return;
    if (rel !== undefined) {
      if (this.requestLatch.has(rel)) return;
      this.requestLatch.add(rel);
      this.decisionRequests.push(rel);
      this.h.log(`clone: a decision is requested for ${rel}`);
    }
    this.gate.requestDecision();
  }

  /**
   * The disk-event backstop (decision S, contract "Discards that leave no reflog entry"), synchronous. True when the
   * disk of an attached file is HEAD's blob while the baseline holds something else: a `git restore` or
   * `git checkout -- file` that no index stat caught. A decision is then requested (once per file) and the caller
   * skips the merge. A bound file also needs the disk text to differ from its mirror's text: a save of the blob's text
   * (the user typed back to HEAD) writes the mirror's text and must not look like a restore.
   */
  backstop(rel: string, disk: DiskContent): boolean {
    if (this.disposed || !this.gate || this.deciding || this.isClosed()) return false;
    const a = this.attachments.get(rel);
    if (!a || a.state !== 'attached' || a.blob === null || !a.baseline) return false;
    if (this.blobs[rel] !== a.blob) return false; // a stale blob is BF's guard, not the backstop's
    const bytes = disk.kind === 'text' ? Buffer.from(disk.text, 'utf8') : disk.bytes;
    if (!diskIsBlob(bytes, a.blob)) return false;
    const differs = disk.kind === 'text' ? disk.text !== (a.baselineText ?? (a.handle ? docTextAt(a.handle, a.baseline.heads) : undefined)) : diskBaselineKey(disk) !== a.baseline.key;
    if (!differs) return false;
    if (disk.kind === 'text') {
      const mirror = this.h.mirrorOf(rel);
      if (mirror && disk.text === mirror.text) return false;
    }
    this.requestDecision(rel);
    return true;
  }

  /** The disk event of a bound file: `reconcile` returns at once for it (decision V), so the backstop runs here. */
  async backstopDiskEvent(rel: string): Promise<boolean> {
    const disk = await this.h.readDisk(rel).catch(() => null);
    return !!disk && this.backstop(rel, disk);
  }

  /** True for a path marked skip-worktree (sparse checkout): a missing file there is not a deletion. */
  async isSkipWorktree(rel: string): Promise<boolean> {
    try {
      return (await this.probe.skipWorktree([rel])).has(rel);
    } catch {
      return false;
    }
  }

  reconcile(rel: string, o?: { ungated?: boolean }): Promise<MergeResult> {
    return this.reconciler.reconcile(rel, o);
  }

  mergeDisk(rel: string, o?: { message?: string; noBaseline?: 'merge-at-current' | 'skip'; backstop?: boolean }): Promise<MergeResult> {
    return this.reconciler.mergeDisk(rel, o);
  }

  /** A bound buffer was closed: pair the baseline from its mirror, then reconcile the file (it is now unbound). */
  async afterUnbind(rel: string, mirror: { text: string; heads: UrlHeads }, docId: string): Promise<void> {
    await this.pairBound(rel, { mirror, docId });
    // a version switch replaced the attachment: the new document's attach owns its own first reconcile
    if (this.disposed || this.attachments.get(rel)?.doc !== docId) return;
    await this.reconciler.reconcile(rel);
  }

  /**
   * The third observer of the baseline (GS-12b): a bound file at a save (no `o`) or at an unbind (`o` carries the
   * disposed binding's mirror and document id). The baseline pairs the disk text with the mirror's heads only when the
   * disk text equals the mirror's text; an unbind with a differing disk drops a baseline whose key is not the disk's
   * (decision BI: when the key equals the disk's, the baseline stays).
   */
  async pairBound(rel: string, o?: { mirror: { text: string; heads: UrlHeads }; docId: string }): Promise<void> {
    if (this.disposed) return;
    const a = this.attachments.get(rel);
    if (!a || a.state !== 'attached') return;
    const mirror = o?.mirror ?? this.h.mirrorOf(rel);
    const disk = await this.h.readDisk(rel);
    // a version switch replaces the attachment (untrack, then attach): never write the old document's heads into the new one
    if (this.disposed || this.attachments.get(rel) !== a || (o && a.doc !== o.docId)) return;
    if (!disk || disk.kind !== 'text') {
      if (o && a.baseline) await this.attachments.clearBaseline(rel);
      return;
    }
    const k = baselineKey(Buffer.from(disk.text, 'utf8'), false);
    if (mirror && disk.text === mirror.text) {
      await this.attachments.setBaseline(rel, k, mirror.heads, disk.text);
      return;
    }
    if (o && (!a.baseline || a.baseline.key !== k)) await this.attachments.clearBaseline(rel);
  }

  /** The record queue's completed-write count (a test measurement). */
  recordWrites(): number {
    return this.records.writes;
  }

  // --- queries ----------------------------------------------------------------------------------------------

  isClosed(): boolean {
    return this.gate?.isClosed() ?? false;
  }
  /** The file is detached (the attachment's state). Not the binding's inertness: see `attachmentInert`. */
  isDetached(rel: string): boolean {
    return this.attachments.get(rel)?.state === 'detached';
  }
  /** The binding for `rel` must neither send edits nor receive the document: detached, or its buffer is stale (GS-13c-2a). */
  attachmentInert(rel: string): boolean {
    const a = this.attachments.get(rel);
    return !!a && (a.state === 'detached' || a.bufferStale);
  }
  /** True while the doc for `rel` may be written to disk (not detached, not held, not absent from HEAD). */
  mayWriteDisk(rel: string): boolean {
    const st = this.attachments.get(rel)?.state;
    return st !== 'detached' && st !== 'removed' && !this.isClosed();
  }
  isTracked(rel: string): boolean {
    return rel in this.blobs;
  }
  isRemoved(rel: string): boolean {
    return this.attachments.get(rel)?.state === 'removed';
  }
  state(): CloneState {
    const attached: Record<string, string> = {};
    for (const rel of this.h.attachedPaths()) attached[rel] = this.h.handleOf(rel)!.documentId;
    return {
      role: this.o.role ?? 'clone',
      head: this.head,
      gateClosed: this.isClosed(),
      gate: this.gate?.describe() ?? 'not started',
      attached,
      detached: this.attachments
        .paths()
        .filter((r) => this.attachments.get(r)!.state === 'detached')
        .sort(),
      superseded: [...this.superseded].sort(),
      lastRows: { ...this.lastRows },
      decisions: this.decisionCount,
    };
  }
  registryView(): RegistryView {
    return this.o.registry.view();
  }
  /** The paths the latest decision could not act on; `reconcileAll(dropped)` takes it as input. */
  lastDropped(): ReadonlySet<string> {
    return new Set(this.dropped);
  }
  /** The blob id `rel` had at the last decision. */
  blobOf(rel: string): string | undefined {
    return this.blobs[rel];
  }

  /** A file system event for `rel` (a project file, never `.git` or `.quarto-hub`). */
  async noteFsEvent(rel: string): Promise<void> {
    if (!this.gate) return;
    const a = this.attachments.get(rel);
    if (a?.state === 'detached') this.eventSinceDetach.add(rel); // before any await: the reattach test at the reopen reads it
    if (a && (a.baseline || a.pending)) {
      // the hub's rule (context.rs): an event whose disk is the baseline's or the pending write's key is this peer's own write
      const disk = await this.h.readDisk(rel).catch(() => null);
      if (disk && isOwnWrite(a, diskBaselineKey(disk))) {
        this.ownEvent = rel;
        this.gate?.noteActivity(rel);
        this.ownEvent = null;
        return;
      }
    }
    this.gate.noteActivity(rel);
  }

  // --- startup (G10, G19) ------------------------------------------------------------------------------------

  async start(): Promise<void> {
    const { probe } = this;
    try {
      await probe.ready();
    } catch {
      throw new CloneRefusedError('This folder is not inside a git repository; clone mode needs one.');
    }
    this.head = await probe.headSha();
    if (this.head === null) throw new CloneRefusedError('The repository has no commits yet.');
    // Follow the index key before the sidecar exists, so another peer's concurrent creation cannot slip past between
    // our own write and our subscription.
    this.unsubscribes.push(this.o.registry.follow());
    await this.o.registry.ensure();
    if (this.o.identity) {
      const v = await verifyIdentity(
        probe,
        this.o.identity,
        this.o.registry.view().entries.map((e) => ({ path: e.path, blob: e.blob })),
      );
      if (!v.ok) throw new CloneRefusedError(`${v.message} Rebind the folder to start over.`);
    }
    this.o.registry.onSidecarSwitched = () => void this.onSidecarSwitched();
    this.unsubscribes.push(this.o.registry.onChange(() => void this.reevaluate()));

    // Restore order (design note section 4): the registry subscription above exists before any attachment is restored, so a
    // sidecar change during the restore is seen; a re-evaluation that arrives before the gate opens sets `reevalWanted`.
    const record = await readRecord(this.h.root);
    this.startRecord = record;
    this.startingUp = true;
    try {
      // 1. write clean: false with every old entry unchanged (the queue's snapshot is empty until the restore ends)
      if (record) {
        await writeRecord(this.h.root, { head: record.head, clean: false, files: record.files }).catch((e) => this.h.log(`could not write the record: ${String(e)}`));
        this.decidedHead = record.head;
        this.clean = false;
      }
      // 2 and 3. load each recorded document, restore the attachment
      if (record) await this.restoreAttachments(record);
      this.blobs = Object.fromEntries(
        this.attachments.paths().flatMap((p) => {
          const b = this.attachments.get(p)!.blob;
          return b === null ? [] : [[p, b]];
        }),
      );
      // 4. the decision for every participating file, always; it ends with the ungated reconcile of every attached unbound file
      let reflog: string[] | null = null;
      if (record && record.head !== this.head) {
        const slice = await probe.reflogSince({ sha: record.head }).catch(() => null);
        reflog = slice && slice.markFound ? slice.subjects : null;
      }
      await this.decide({ type: 'decision', head: this.head, reflog, held: [], capped: false });
      await this.h.followPointer(
        (rel) => !(rel in this.blobs),
        async (rel, handle) => {
          await this.attachFile(rel, handle, { blob: null, gen: null, write: false, deferPersist: true });
          await this.reconciler.reconcile(rel);
        },
      );
    } finally {
      this.startingUp = false;
    }
    this.decidedHead = this.head;
    await this.persist();
    await this.records.flush();

    this.gate = new CloneGate({
      probe: this.o.controllerProbe ?? probe,
      clock: this.o.clock,
      log: (l) => this.h.log(l),
      diskDiffersFromSynced: () => this.snapshotAtTrigger(),
      isOwnWrite: (p) => this.ownEvent === p,
      onDecision: (a) => this.decide(a),
      onReopen: () => {
        this.retryReattach();
        void this.leaveInertForAll().then(() => this.h.reconcileOpenBuffers());
        void this.reconciler.drainDeferred();
        if (this.reevalWanted) void this.reevaluate(); // the repair and re-evaluation deferred while the gate was closed
      },
    });
    await this.gate.start();
  }

  /** Steps 2 and 3 of the startup: load each recorded document and restore its attachment (baseline check, `pending`, `suspect`). */
  private async restoreAttachments(record: NonNullable<typeof this.startRecord>): Promise<void> {
    for (const [rel, entry] of Object.entries(record.files)) {
      try {
        if (entry.doc === null) {
          await this.attachments.restore(rel, entry, null, { diskKey: null, clean: record.clean });
          continue;
        }
        const handle = await this.loadCanonical(entry.doc);
        if (!handle) continue; // rule H: a document that does not load leaves no attachment
        const disk = await this.h.readDisk(rel).catch(() => null);
        await this.attachments.restore(rel, entry, handle, { diskKey: disk ? diskBaselineKey(disk) : null, clean: record.clean });
      } catch (err) {
        this.h.log(`clone startup: could not restore ${rel}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
  }

  /**
   * Tracked regular files under the project that the sync covers. `tracked` is the unfiltered tree (minus ignored
   * paths); `blobs` is `tracked` minus the files a filter, ident, or working-tree-encoding attribute excludes (R1),
   * each with its HEAD blob. Removals come from `tracked`: a file that only gained an excluding attribute leaves
   * `blobs` without being removed from git.
   */
  private async participating(): Promise<{ blobs: Record<string, string>; tracked: Set<string> }> {
    const files = (await this.probe.lsTree()).filter((f) => !this.o.isIgnored(f.path));
    const excluded = await this.probe.filterAttributes(files.map((f) => f.path));
    const blobs: Record<string, string> = {};
    for (const f of files) if (!excluded.has(f.path)) blobs[f.path] = f.blob;
    return { blobs, tracked: new Set(files.map((f) => f.path)) };
  }

  private async loadCanonical(docId: string): Promise<DocHandle<FileDoc> | null> {
    try {
      return await this.h.loadDoc(docId, AbortSignal.timeout(NUMBERS.unavailableCanonicalMs));
    } catch {
      return null; // unavailable for the whole window: treated as absent for this arrival (G11)
    }
  }

  private async blobKeys(ids: string[]): Promise<Map<string, string>> {
    const out = new Map<string, string>();
    if (ids.length === 0) return out;
    const bytes = await this.probe.catBlobs([...new Set(ids)]);
    // The key depends on the path (text or binary), so keep the raw bytes and key lazily.
    for (const [id, b] of bytes) out.set(id, Buffer.from(b).toString('base64'));
    return out;
  }

  private blobKey(rel: string, blob: string, raw: Map<string, string>): string | undefined {
    const b64 = raw.get(blob);
    if (b64 === undefined) return undefined;
    const bytes = Buffer.from(b64, 'base64');
    return isBinaryExtension(rel) ? sha(bytes) : normalizeText(bytes.toString('utf8'));
  }

  // --- the controller's decision (G2, G9) -----------------------------------------------------------------------

  /** Part of the old `held` concept: `decide()` no longer reads its result (GS-13a). Dead until GS-23a and GS-23b remove it. */
  private snapshotAtTrigger(): string[] {
    this.h.log(`clone gate went pending (reflog ${JSON.stringify(this.probe.cheapState().reflog)}, markers ${this.probe.cheapState().markers.map((m) => m.name).join(',')})`);
    this.snapshot = new Map();
    const held: string[] = [];
    for (const rel of this.h.attachedPaths()) {
      if (this.isDetached(rel)) continue;
      const key = docKey(this.h.handleOf(rel)?.doc());
      if (key === undefined) continue;
      this.snapshot.set(rel, key);
      let disk: string | null = null;
      try {
        const buf = readFileSync(path.join(this.h.root, rel));
        disk = isBinaryExtension(rel) ? sha(buf) : normalizeText(buf.toString('utf8'));
      } catch {
        disk = null;
      }
      if (disk !== key) held.push(rel);
    }
    return held;
  }

  /**
   * One decision (contract: "The decision"): each candidate file is decided once, against its attachment, by the pure
   * `decide`; `applyRow` acts on the row. A file whose disk read, blob read, or action fails keeps its attachment as it
   * was and lands in `dropped`, so the next decision sees it again (decision AU, BF).
   */
  private async decide(action: DecisionAction): Promise<void> {
    if (this.disposed) return;
    await this.leaveInertForAll();
    this.deciding = true;
    this.requestLatch.clear(); // a request made from here on asks for the next decision
    const batch = emptyBatch();
    try {
      this.dropped = new Set();
      const { blobs: tree, tracked } = await this.participating();
      const head = action.head;
      const jj = this.probe.isColocatedJj();
      // action.held and the snapshot are the old `held` concept: dead until GS-23a and GS-23b remove them
      const plain = plainCommits(jj ? null : action.reflog);
      const role = this.o.role ?? 'clone';

      // 1. what the disk says about every file that is not inert (one read per file; a rejected read drops the file)
      type Probe = { rel: string; blob: string; a: Attachment | undefined; blobChanged: boolean; stayDetached: boolean; disk: DiskContent; diskEqSynced: boolean };
      const probes: Probe[] = [];
      const rows: Record<string, DecisionRowNumber | '-'> = {};
      for (const [rel, blob] of Object.entries(tree)) {
        rows[rel] = '-';
        const a = this.attachments.get(rel);
        const blobChanged = !a || a.blob !== blob || a.state === 'removed';
        const stayDetached = a?.state === 'detached' && !blobChanged;
        if (stayDetached) continue;
        // a suspect file (an unclean start) may hold this peer's own interrupted write, so its disk is not read as git's:
        // the plain reconcile's look-back decides it (GS-12d), never row 2
        if (a?.suspect && a.state === 'attached' && !blobChanged) continue;
        let disk: DiskContent | null;
        try {
          disk = await this.h.readDisk(rel);
        } catch (err) {
          this.dropFile(rel, 'could not read the disk', err);
          continue;
        }
        if (!disk) continue; // absent: skipped, the attachment untouched, so a blob that changed meanwhile is seen when it returns
        // a detached or removed file whose blob changed has no usable baseline: it is decided as row 5 or 6, never 3 or 4
        // (a changed blob does not make the baseline unusable: rows 3 and 4 are exactly a changed blob with a baseline; GS-15)
        const usable = !!a && a.state === 'attached' && a.baseline !== null;
        const diskEqSynced = usable && diskBaselineKey(disk) === a!.baseline!.key;
        if (!blobChanged && diskEqSynced) continue;
        probes.push({ rel, blob, a, blobChanged, stayDetached, disk, diskEqSynced });
      }

      // 2. the blobs of the candidates: one call, then one per path when it fails
      const raw = new Map<string, string>();
      const ids = [...new Set(probes.map((p) => p.blob))];
      try {
        for (const [id, b64] of await this.blobKeys(ids)) raw.set(id, b64);
      } catch {
        for (const id of ids) {
          try {
            for (const [k, v] of await this.blobKeys([id])) raw.set(k, v);
          } catch (err) {
            for (const p of probes) if (p.blob === id) this.dropFile(p.rel, 'could not read the blob', err);
          }
        }
      }

      // 3. the table, then the action for each row
      const oldBlobs = this.blobs;
      this.head = head;
      this.blobs = tree;
      const removedNow = Object.keys(oldBlobs).filter((p) => !tracked.has(p));
      for (const rel of removedNow) {
        if (!this.attachments.get(rel)) continue;
        await this.attachments.markRemoved(rel);
        batch.removals.push(rel);
      }
      for (const p of probes) {
        if (this.dropped.has(p.rel)) continue;
        const blobKey = this.blobKey(p.rel, p.blob, raw);
        if (blobKey === undefined) {
          this.dropFile(p.rel, 'its blob was not returned', undefined);
          continue;
        }
        const diskEqBlob = p.disk.key === blobKey;
        const computed = decideRow({
          peer: 'extension',
          role,
          jj,
          blobChanged: p.blobChanged,
          plainCommits: p.blobChanged && !!p.a && p.a.state === 'attached' && plain,
          diskEqSynced: p.diskEqSynced,
          diskEqBlob,
          stayDetached: p.stayDetached,
        });
        const out = this.o.rowOverride ? this.o.rowOverride(p.rel, computed) : computed;
        if (!out) continue;
        rows[p.rel] = out.row;
        const wasRemoved = p.a?.state === 'removed';
        try {
          await this.applyRow(p.rel, out, { blob: p.blob, a: p.a, disk: p.disk, canon: null, canonHandle: null, batch, T: undefined });
          if (wasRemoved) {
            const d = this.h.handleOf(p.rel)?.documentId;
            if (d) batch.relists.push({ path: p.rel, docId: d });
          }
        } catch (err) {
          this.dropFile(p.rel, 'its action failed, falling back to ordinary sync', err);
        }
      }
      await this.keepTyping(rows, role);
      await this.flushReverts(); // every attach of this decision is done, so the stale buffers are bound and inert
      this.lastRows = rows;
      this.decisionCount++;
      this.snapshot.clear();
      this.decidedHead = head;
      await this.reconcileAll(this.lastDropped());
      await this.persist();
      if (!isEmptyBatch(batch)) await this.o.pointer.applyDecision(batch).catch((e) => this.h.log(`pointer writer failed: ${String(e)}`));
      await this.flushNotices();
    } finally {
      this.deciding = false;
    }
    if (this.reevalWanted) void this.reevaluate();
  }

  /**
   * Step 5 of "After a decision" (GS-15, V4): keystrokes typed while the gate was closed were dropped by the binding, so
   * the buffer differs from the mirror. For each bound text file in that state, splice the difference into the document
   * at the mirror's heads, bring the buffer to the document (awaited, so the mirror equals the document), and pair the
   * baseline. Rows 1, 3, 4, and `-` (a file that is not a candidate) are treated alike. Skipped: a clone's row 2 (the
   * file detached), row 5 (the file moved or was reset by the arrival; a clean buffer's reload is kept out of the
   * document, a dirty one is stale), row 6, and a stale or detached file (its binding is inert).
   */
  private async keepTyping(rows: Record<string, DecisionRowNumber | '-'>, role: 'owner' | 'clone'): Promise<void> {
    for (const rel of this.attachments.paths()) {
      const a = this.attachments.get(rel);
      if (!a || a.state !== 'attached' || a.bufferStale || this.dropped.has(rel) || !this.h.isBound(rel)) continue;
      const row = rows[rel] ?? '-';
      if (row === 5 || row === 6 || (row === 2 && role === 'clone')) continue;
      const buffer = this.h.bufferText(rel);
      const mirror = this.h.mirrorOf(rel);
      if (buffer === null || !mirror || buffer === mirror.text) continue;
      try {
        await this.h.spliceBuffer(rel);
        await this.h.resetBuffer(rel);
        await this.pairBound(rel);
      } catch (err) {
        this.h.log(`clone decision: ${rel}: keeping the typing failed: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
  }

  /**
   * The catch-up (GS-14, decision AV): reconcile every attached file the decision did not drop, ungated. A file with a
   * bound buffer returns at once inside `reconcile`; a file with no usable baseline is left unchanged.
   */
  private async reconcileAll(dropped: ReadonlySet<string>): Promise<void> {
    for (const rel of this.attachments.paths()) {
      if (dropped.has(rel) || this.attachments.get(rel)?.state !== 'attached') continue;
      try {
        await this.reconcile(rel, { ungated: true });
      } catch (err) {
        this.h.log(`clone decision: ${rel}: ungated reconcile failed: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
  }

  private dropFile(rel: string, why: string, err: unknown): void {
    this.dropped.add(rel);
    this.h.log(`clone decision: ${rel}: ${why}${err === undefined ? '' : `: ${err instanceof Error ? err.message : String(err)}`}`);
  }

  /** The one switch over a row's action. The owner's `create-flip-seeded` is GS-17a's. */
  private async applyRow(rel: string, out: DecideOutput, c: RowContext): Promise<void> {
    const { blob, a } = c;
    switch (out.action) {
      case 'ordinary-sync':
        if (out.event === 'discarded') return this.discardRow(rel);
        return;
      case 'create-flip-seeded':
        return this.seedRow(rel, c);
      case 'relabel': {
        const handle = this.h.handleOf(rel);
        const oldBlob = a?.blob;
        const canonNew = canonical(this.o.registry.view(), rel, blob);
        const otherCanonical = !!canonNew && !!handle && canonNew.doc !== handle.documentId;
        // a detached file whose blob changed never relabels (decision BN): it arrives like row 5
        const mayRelabel = !!a && a.state === 'attached' && !!handle && oldBlob !== undefined && oldBlob !== null;
        if (!mayRelabel || (out.arriveIfCanonicalElsewhere && otherCanonical)) return this.arrivePath(rel, c);
        const gen = this.o.registry.moveForward({ path: rel, oldBlob: oldBlob!, newBlob: blob, doc: handle!.documentId });
        await this.attachments.relabeled(rel, blob, gen);
        await this.h.logEvent('moved-forward', rel, { to: handle!.documentId });
        return;
      }
      case 'arrive':
        return this.arrivePath(rel, c);
      case 'detach-notice':
        await this.detachFile(rel);
        this.batchNotices.stopped.add(rel);
        await this.h.logEvent('detached', rel, { reason: 'the file went back to the commit while it had local changes' });
        return;
      case 'detach-ask':
        return this.rowSix(rel, c);
      default:
        this.h.log(`clone: unhandled decision action ${out.action} for ${rel}`);
    }
  }

  /**
   * Row 2 for the owner (R2, decision AX): the disk went back to the commit, so the deletion merges into the same
   * document as an ordinary edit at the baseline, carrying the `git:discarded` change message. Followers announce it;
   * there is no ephemeral message.
   *
   * A bound file takes the same merge, at the **baseline's** heads (never the mirror's, which includes unsaved typing):
   * `reconcile` returns at once for a bound file, so the decision calls `mergeDisk` itself (GS-15, decisions AC, AJ).
   * The mirror then takes the document's state, and a dirty buffer, which git rewrote under the user, is stale (the
   * dirty-buffer rule); a clean buffer follows the document when the gate reopens.
   */
  private async discardRow(rel: string): Promise<void> {
    const bound = this.h.isBound(rel);
    const r = await this.mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE });
    if (r.outcome === 'merged') await this.h.logEvent('discarded', rel, { reason: 'the file went back to the commit' });
    else if (r.outcome === 'no-baseline') this.h.log(`clone decision: ${rel}: discard has no baseline; left for the next decision`);
    if (!bound) return;
    if (r.outcome === 'merged') this.h.resetMirror(rel);
    if (this.h.isBufferDirty(rel)) this.markBufferStale(rel);
  }

  /**
   * Row 6 for the owner (R2, decisions BB and AE): a document from the disk text, attached unregistered with a
   * baseline (`attach` records it because the document was created from the disk), and the pointer flips to it.
   * `enact`'s disk guard sends a file that changed since the decision read it here with its fresh disk.
   */
  private async seedRow(rel: string, c: RowContext): Promise<void> {
    const disk = (await this.h.readDisk(rel)) ?? c.disk;
    const from = this.h.handleOf(rel)?.documentId;
    const fresh = this.h.createDoc(rel, disk);
    await this.attachFile(rel, fresh, { blob: c.blob, gen: null, write: false });
    this.superseded.delete(rel);
    c.batch.flips.push({ path: rel, docId: fresh.documentId });
    await this.h.logEvent('seeded', rel, { from, to: fresh.documentId, reason: 'the file differs from the commit and from the shared version' });
  }

  /** Row 5: the canonical document, the case, and the arrival (decision X). */
  private async arrivePath(rel: string, c: RowContext): Promise<void> {
    const { blob, disk } = c;
    const raw = await this.blobKeys([blob]);
    const blobKey = this.blobKey(rel, blob, raw) ?? '';
    void blobKey;
    const view = this.o.registry.view();
    const canon = canonical(view, rel, blob);
    const attachedHandle = this.h.handleOf(rel);
    let canonHandle: DocHandle<FileDoc> | null = null;
    if (canon) canonHandle = await this.loadCanonical(canon.doc);
    const T = docKey(canonHandle?.doc());
    const attached: 'none' | 'canonical' | 'other' = !attachedHandle ? 'none' : canon && attachedHandle.documentId === canon.doc ? 'canonical' : 'other';
    const out = arrivalCase({
      peer: 'extension',
      role: this.o.role ?? 'clone',
      kind: isBinaryExtension(rel) ? 'binary' : 'text',
      disk: disk.key,
      doc: T,
      attached,
      canonicalUnavailable: !!canon && canonHandle === null,
      liveUnderOtherPath: !!canon && liveElsewhere(view, canon.doc, rel),
      caseCollision: caseCollisions(view).has(rel),
    });
    await this.enact(rel, out, { ...c, canon, canonHandle, T });
  }

  /**
   * The arrival's outcome (create, attach, join), after the disk guard of decision AQ: the disk is read again right
   * before anything is created, written, or registered, and the table applies only while it still equals the key the
   * decision used. Otherwise the file takes the row 6 action.
   */
  private async enact(rel: string, out: ArrivalCaseOutput, c: RowContext): Promise<void> {
    const { blob, batch } = c;
    const reg = this.o.registry;
    const reason = `${out.case}: ${out.action}`;
    if (out.action === 'ordinary-sync') {
      // a case collision: the blob advances so the stale-blob guard (decision BF) stays quiet; no registry write
      if (c.a) await this.attachments.relabeled(rel, blob, c.a.gen);
      return;
    }
    await this.o.beforeArrival?.(rel);
    const disk = await this.h.readDisk(rel);
    if (!disk) return; // gone since the decision read it
    if (disk.key !== c.disk.key) return this.rowSix(rel, { ...c, disk });
    const a = c.a;
    const from = this.h.handleOf(rel)?.documentId;
    switch (out.action) {
      case 'create-from-disk':
      case 'wait-5s-then-create': {
        const fresh = this.h.createDoc(rel, disk);
        const gen = reg.nextGeneration(rel);
        reg.register({ path: rel, blob, doc: fresh.documentId, gen });
        await this.attachFile(rel, fresh, { blob, gen, write: false });
        this.superseded.delete(rel);
        batch.flips.push({ path: rel, docId: fresh.documentId });
        if (!c.canon && !from && !a?.doc) batch.additions.push(rel);
        await this.h.logEvent('switched', rel, { from, to: fresh.documentId, reason });
        return;
      }
      case 'attach-silently':
      case 'join-with-notice': {
        const doc = c.canonHandle!;
        await this.attachFile(rel, doc, { blob, gen: c.canon!.gen, write: out.action === 'join-with-notice' });
        this.superseded.delete(rel);
        if (out.action === 'join-with-notice') this.batchNotices.joined.add(rel);
        batch.flips.push({ path: rel, docId: doc.documentId });
        await this.h.logEvent('switched', rel, { from, to: doc.documentId, reason });
        return;
      }
      case 'fork-then-attach':
      case 'create-from-content-no-history': {
        const source = c.canonHandle!;
        const forked =
          out.action === 'fork-then-attach'
            ? (this.h.repo.clone(source) as DocHandle<FileDoc>)
            : this.h.createDoc(rel, { kind: 'text', text: (source.doc() as { text: string }).text, key: c.T ?? '' });
        const gen = reg.nextGeneration(rel);
        reg.register({ path: rel, blob, doc: forked.documentId, gen });
        await this.attachFile(rel, forked, { blob, gen, write: false });
        this.superseded.delete(rel);
        batch.flips.push({ path: rel, docId: forked.documentId });
        await this.h.logEvent('switched', rel, { from, to: forked.documentId, reason });
        return;
      }
      default:
        this.h.log(`clone: unhandled arrival action ${out.action} for ${rel}`);
    }
  }

  /** Row 6 for a clone peer (decision BQ): detach and ask; with no attachment, attach the canonical document first or record a detached entry with none. */
  private async rowSix(rel: string, c: RowContext): Promise<void> {
    const { blob } = c;
    if (!this.attachments.get(rel)) {
      const canon = c.canon ?? canonical(this.o.registry.view(), rel, blob);
      const handle = c.canonHandle ?? (canon ? await this.loadCanonical(canon.doc) : null);
      if (canon && handle) await this.attachFile(rel, handle, { blob, gen: canon.gen, write: false });
      else await this.attachments.detachNoDoc(rel, blob);
    }
    await this.detachFile(rel);
    await this.attachments.relabeled(rel, blob, null);
    this.batchNotices.detached.add(rel);
    const a = this.attachments.get(rel);
    if (a) a.noticed = true;
    await this.h.logEvent('detached', rel, { to: a?.doc ?? undefined, reason: 'the file differs from the commit and from the shared version' });
  }

  /**
   * A read that rejects is a read failure, the same as an absent file: the file is dropped from this decision (its
   * attachment keeps its old blob, so it is a candidate again) and the decision goes on with the other files.
   */
  private async readDiskOrDrop(rel: string): Promise<DiskContent | null> {
    try {
      return await this.h.readDisk(rel);
    } catch (err) {
      this.h.log(`clone decision: could not read ${rel}, dropping it from this decision: ${err instanceof Error ? err.message : String(err)}`);
      return null;
    }
  }

  /**
   * The gate reopened (once per closed episode, no decision running): a detached file that saw a disk event since it
   * detached gets its reattach test now. The event itself was dropped while the gate was closed.
   */
  private retryReattach(): void {
    for (const rel of [...this.eventSinceDetach]) {
      if (this.isDetached(rel)) void this.maybeReattach(rel, { notify: true });
      else this.eventSinceDetach.delete(rel);
    }
  }

  // --- arrival for one file (G9) ----------------------------------------------------------------------------------

  private async arriveFile(rel: string, blob: string, batch: PointerBatch, raw: Map<string, string>, diskIn?: DiskContent): Promise<void> {
    const kind = isBinaryExtension(rel) ? 'binary' : 'text';
    const disk = diskIn ?? (await this.h.readDisk(rel));
    if (!disk) return; // the file is absent: nothing to attach to (G14: never create a file the clone lacks)
    let blobKey = this.blobKey(rel, blob, raw);
    if (blobKey === undefined) {
      const fetched = await this.blobKeys([blob]);
      blobKey = this.blobKey(rel, blob, fetched) ?? '';
    }
    const view = this.o.registry.view();
    const canon = canonical(view, rel, blob);
    const attachedHandle = this.h.handleOf(rel);
    let canonHandle: DocHandle<FileDoc> | null = null;
    let unavailable = false;
    if (canon) {
      canonHandle = await this.loadCanonical(canon.doc);
      unavailable = canonHandle === null;
    }
    const T = docKey(canonHandle?.doc());
    const attached: 'none' | 'canonical' | 'other' = !attachedHandle ? 'none' : canon && attachedHandle.documentId === canon.doc ? 'canonical' : 'other';
    const retiredByOther = !!attachedHandle && view.retired.some((r) => r.path === rel && r.doc === attachedHandle.documentId);
    const out = arrive({
      peer: 'extension',
      kind,
      disk: disk.key,
      doc: T,
      blob: blobKey,
      attached,
      retiredByOther,
      jj: this.probe.isColocatedJj(),
      canonicalUnavailable: unavailable,
      liveUnderOtherPath: !!canon && liveElsewhere(view, canon.doc, rel),
      caseCollision: caseCollisions(view).has(rel),
    });
    await this.enactLegacy(out, { rel, blob, disk, canon, canonHandle, attachedHandle, batch, T });
  }

  /** Startup and `reevaluate` still arrive through the old steps (GS-16, GS-18b move them); its retire branch is unreachable from a decision and stays until GS-23a. */
  private async enactLegacy(
    out: ArrivalOutput,
    c: {
      rel: string;
      blob: string;
      disk: DiskContent;
      canon: { doc: string; gen: number } | null;
      canonHandle: DocHandle<FileDoc> | null;
      attachedHandle: DocHandle<FileDoc> | undefined;
      batch: PointerBatch;
      T: string | undefined;
    },
  ): Promise<void> {
    const { rel, blob, disk, batch } = c;
    const reg = this.o.registry;
    const reason = `step ${out.step}: ${out.action}`;
    switch (out.action) {
      case 'ordinary-sync':
        return;
      case 'stay-live':
        this.superseded.add(rel);
        return;
      case 're-baseline':
        this.attachedClean(rel);
        return;
      case 'retire-create-flip': {
        const old = c.attachedHandle!;
        reg.retire({ path: rel, blob, doc: old.documentId });
        const fresh = this.h.createDoc(rel, disk);
        const gen = reg.nextGeneration(rel);
        reg.register({ path: rel, blob, doc: fresh.documentId, gen });
        await this.attachFile(rel, fresh, { blob, gen, write: false });
        this.superseded.delete(rel);
        batch.resets.push({ path: rel, retiredDocId: old.documentId, newDocId: fresh.documentId, discarded: out.discarded ?? 0 });
        await this.h.logEvent('retired', rel, { from: old.documentId, reason });
        await this.h.logEvent('reset', rel, { from: old.documentId, to: fresh.documentId, reason });
        return;
      }
      case 'create-from-disk':
      case 'wait-5s-then-create': {
        const fresh = this.h.createDoc(rel, disk);
        const gen = reg.nextGeneration(rel);
        reg.register({ path: rel, blob, doc: fresh.documentId, gen });
        const from = c.attachedHandle?.documentId;
        await this.attachFile(rel, fresh, { blob, gen, write: false });
        this.superseded.delete(rel);
        batch.flips.push({ path: rel, docId: fresh.documentId });
        if (!c.canon && !from) batch.additions.push(rel);
        await this.h.logEvent('switched', rel, { from, to: fresh.documentId, reason });
        return;
      }
      case 'attach-silently':
      case 'join-with-notice': {
        const doc = c.canonHandle!;
        const from = c.attachedHandle?.documentId;
        await this.attachFile(rel, doc, { blob, gen: c.canon!.gen, write: out.action === 'join-with-notice' });
        this.superseded.delete(rel);
        if (out.action === 'join-with-notice') this.batchNotices.joined.add(rel);
        batch.flips.push({ path: rel, docId: doc.documentId });
        await this.h.logEvent('switched', rel, { from, to: doc.documentId, reason });
        return;
      }
      case 'fork-then-attach':
      case 'create-from-content-no-history': {
        const source = c.canonHandle!;
        const forked =
          out.action === 'fork-then-attach'
            ? (this.h.repo.clone(source) as DocHandle<FileDoc>)
            : this.h.createDoc(rel, { kind: 'text', text: (source.doc() as { text: string }).text, key: c.T ?? '' });
        const gen = reg.nextGeneration(rel);
        reg.register({ path: rel, blob, doc: forked.documentId, gen });
        await this.attachFile(rel, forked, { blob, gen, write: false });
        this.superseded.delete(rel);
        batch.flips.push({ path: rel, docId: forked.documentId });
        await this.h.logEvent('switched', rel, { from: c.attachedHandle?.documentId, to: forked.documentId, reason });
        return;
      }
      case 'detach-and-ask': {
        if (!c.attachedHandle && c.canonHandle) await this.attachFile(rel, c.canonHandle, { blob, gen: c.canon!.gen, write: false });
        await this.detach(rel, blob);
        this.batchNotices.detached.add(rel);
        const detachedAtArrival = this.attachments.get(rel);
        if (detachedAtArrival) detachedAtArrival.noticed = true; // the batch shows NOTICE_DETACHED now
        await this.h.logEvent('detached', rel, { to: c.canonHandle?.documentId, reason });
        return;
      }
      default:
        this.h.log(`clone: unhandled arrival action ${out.action} for ${rel}`);
    }
  }

  /** The one route to `Attachments.attach`; the test seam `beforeAttach` runs first, and a throw fails the attach before it changes anything. */
  private async attachFile(
    rel: string,
    handle: DocHandle<FileDoc>,
    a: { blob: string | null; gen: number | null; write: boolean; deferPersist?: boolean },
  ): Promise<void> {
    await this.o.beforeAttach?.(rel);
    // the startup writes the record once, after its decision (GS-12a's test 12)
    await this.attachments.attach(rel, handle, this.startingUp ? { ...a, deferPersist: true } : a);
  }

  /** `CloneSync.detachFile`: every detach goes through here; a new detach has seen no disk event (`eventSinceDetach`). */
  async detachFile(rel: string): Promise<void> {
    this.eventSinceDetach.delete(rel);
    await this.attachments.detach(rel);
  }

  /** `re-baseline` (arrival step 2a, removed by GS-13a): the file is attached again and no longer superseded. */
  private attachedClean(rel: string): void {
    this.superseded.delete(rel);
    const a = this.attachments.get(rel);
    if (a && a.state === 'detached') a.state = 'attached';
    this.h.setInert(rel, false);
  }

  /** Detach `rel`; a file with no attachment is recorded as decided at `blob` with nothing shared (decision BQ). */
  private async detach(rel: string, blob: string): Promise<void> {
    this.eventSinceDetach.delete(rel);
    if (this.attachments.get(rel)) await this.attachments.detach(rel);
    else await this.attachments.detachNoDoc(rel, blob);
  }

  // --- detached files: adopt, stay, re-attach, use my checkout ---------------------------------------------------------

  /** Replace a detached file with the shared version, asking first when the file differs from its blob. */
  async adopt(rel: string): Promise<boolean> {
    const blob = this.blobs[rel];
    if (blob === undefined) return false;
    const disk = await this.h.readDisk(rel);
    const raw = await this.blobKeys([blob]);
    if (disk && disk.key !== this.blobKey(rel, blob, raw)) {
      const choice = await this.h.notifier.warn(ADOPT_CONFIRM, 'Replace');
      if (choice !== 'Replace') return false;
    }
    const canon = this.o.registry.canonical(rel, blob);
    if (!canon) return false;
    const handle = await this.loadCanonical(canon.doc);
    if (!handle) return false;
    await this.attachFile(rel, handle, { blob, gen: canon.gen, write: true });
    this.superseded.delete(rel);
    await this.persist();
    await this.h.logEvent('reattached', rel, { to: handle.documentId, reason: 'adopted the shared version' });
    return true;
  }

  async stayDetached(rel: string): Promise<void> {
    if (!this.isDetached(rel)) return;
    const a = this.attachments.get(rel);
    if (a) a.noticed = true; // the choice ends the notices
    await this.persist();
  }

  /**
   * The file's text equals the shared doc's again: attach without asking (`attach()` sets the baseline, the state, and
   * `noticed = false`). A failed test shows `NOTICE_DETACHED` once, when `notify` says a disk event asked for it and
   * the file has not shown a notice since it detached (decision O).
   */
  async maybeReattach(rel: string, o: { notify?: boolean } = {}): Promise<void> {
    if (!this.isDetached(rel) || this.isClosed() || this.deciding) return;
    const blob = this.blobs[rel];
    const disk = await this.h.readDisk(rel);
    if (blob === undefined || !disk) return;
    const canon = this.o.registry.canonical(rel, blob);
    if (!canon) return;
    const handle = await this.loadCanonical(canon.doc);
    if (!handle || docKey(handle.doc()) !== disk.key) {
      const a = this.attachments.get(rel);
      if (o.notify && a && a.state === 'detached' && !a.noticed) {
        this.batchNotices.detached.add(rel);
        a.noticed = true;
        await this.flushNotices();
      }
      return;
    }
    this.eventSinceDetach.delete(rel);
    await this.attachFile(rel, handle, { blob, gen: canon.gen, write: false });
    this.superseded.delete(rel);
    await this.persist();
    await this.h.logEvent('reattached', rel, { to: handle.documentId, reason: 'contents became equal' });
  }

  /** "Use my checkout instead": write the blob's content back (no filters) and detach; never creates a second doc. */
  async useMyCheckout(rel: string): Promise<void> {
    const blob = this.blobs[rel];
    if (blob === undefined) return;
    const bytes = (await this.probe.catBlobs([blob])).get(blob);
    if (!bytes) return;
    await this.detach(rel, blob);
    const a = this.attachments.get(rel);
    if (a) a.noticed = true;
    await this.h.writeBytes(rel, bytes);
    await this.persist();
    await this.h.logEvent('detached', rel, { reason: 'use my checkout instead' });
  }

  // --- the registry changed (G7) --------------------------------------------------------------------------------------

  /** The index key resolved to another sidecar: the same pass as any sidecar change (repair and re-evaluation together). */
  private async onSidecarSwitched(): Promise<void> {
    await this.reevaluate();
  }

  /**
   * After a sidecar change (GS-18b; contract "Re-evaluation" and "Registry operations"). Reads the attachment only. A
   * registered document that lost the canonical tie runs arrival; any other attached file with a generation is repaired
   * when its key is gone and its blob is still HEAD's. A file with `gen === null` (an owner's row 6 document) is never
   * registered. Defers while a decision runs or the gate is closed; the gate's reopen runs the deferred pass.
   */
  async reevaluate(): Promise<void> {
    if (this.disposed) return;
    if (this.deciding || this.isClosed()) {
      this.reevalWanted = true;
      return;
    }
    this.reevalWanted = false;
    const batch = emptyBatch();
    for (const rel of this.attachments.paths()) {
      const a = this.attachments.get(rel);
      if (!a || a.state !== 'attached' || a.doc === null || a.blob === null) continue;
      if (needsReevaluation(this.o.registry.view(), { path: rel, attachedDoc: a.doc, blob: a.blob })) {
        try {
          await this.arriveFile(rel, a.blob, batch, new Map());
        } catch (err) {
          this.h.log(`clone re-evaluation failed for ${rel}: ${err instanceof Error ? err.message : String(err)}`);
        }
        continue;
      }
      const head = this.blobs[rel];
      if (a.gen !== null && head !== undefined && head === a.blob) {
        this.o.registry.repairAttached({ path: rel, doc: a.doc, gen: a.gen, attachBlob: a.blob, headBlob: head });
      }
    }
    // A detached entry with no document (decision BQ) watches the registry: once some document is registered at its
    // blob, the ordinary detach notice offers to adopt it, once per session. The entry itself does not change.
    for (const rel of this.attachments.paths()) {
      const a = this.attachments.get(rel);
      if (!a || a.state !== 'detached' || a.doc !== null || a.blob === null || this.adoptOffered.has(rel)) continue;
      if (!this.o.registry.canonical(rel, a.blob)) continue;
      this.adoptOffered.add(rel);
      this.batchNotices.detached.add(rel);
    }
    if (!isEmptyBatch(batch)) await this.o.pointer.applyDecision(batch).catch(() => {});
    await this.persist();
    await this.flushNotices();
  }

  /**
   * A dirty buffer met a rewrite (decision AC): the buffer goes inert and `NOTICE_REVERT_BUFFER` shows once per
   * decision. Stale when the buffer is dirty and the file is detached or a decision is in progress. Only the
   * false-to-true transition adds the path to the notice batch.
   */
  /**
   * Leaving inert and the re-pair (GS-13c-2b; decisions AJ, BG, AU, AV). Does nothing unless the file is attached, its
   * buffer is stale, and the host reports the buffer clean (a clean buffer equals the disk, so its text is the user's
   * truth). Then: clear `bufferStale`, splice the buffer's difference from the mirror into the document at the mirror's
   * heads, bring the buffer to the document, and pair the baseline. It never merges the disk at a baseline. A call
   * during a run makes one rerun.
   */
  async leaveInertIfClean(rel: string): Promise<void> {
    if (this.disposed) return;
    if (this.leaving.has(rel)) {
      this.leaveAgain.add(rel);
      return;
    }
    this.leaving.add(rel);
    try {
      do {
        this.leaveAgain.delete(rel);
        const a = this.attachments.get(rel);
        if (!a || a.state !== 'attached' || !a.bufferStale || this.h.isBufferDirty(rel)) continue;
        a.bufferStale = false;
        await this.h.spliceBuffer(rel);
        await this.h.resetBuffer(rel);
        await this.pairBound(rel);
      } while (this.leaveAgain.has(rel) && !this.disposed);
    } finally {
      this.leaving.delete(rel);
      this.leaveAgain.delete(rel);
    }
  }

  /** `leaveInertIfClean` for every stale path (a gate reopen, the start of a decision). */
  async leaveInertForAll(): Promise<void> {
    for (const rel of this.attachments.paths()) if (this.attachments.get(rel)?.bufferStale) await this.leaveInertIfClean(rel);
  }
  /** A re-pair is running for `rel`: a save event must queue behind it, not pair against a mirror it has not reset yet. */
  isLeaving(rel: string): boolean {
    return this.leaving.has(rel);
  }
  private readonly leaving = new Set<string>();
  private readonly leaveAgain = new Set<string>();

  markBufferStale(rel: string): void {
    const a = this.attachments.get(rel);
    if (!a || a.bufferStale || !this.h.isBufferDirty(rel)) return;
    if (a.state !== 'detached' && !this.deciding && !this.startingUp) return;
    a.bufferStale = true;
    this.batchNotices.revert.add(rel);
    this.queueRevert(rel);
  }

  /** The stale paths waiting for `flushReverts` (GS-13c-2c). Queued, never reverted inside `markBufferStale`: no binding exists yet there. */
  private readonly pendingReverts = new Set<string>();
  private queueRevert(rel: string): void {
    if (this.o.autoRevertDiscardedBuffers) this.pendingReverts.add(rel);
  }

  /**
   * Revert the queued stale buffers, one at a time (each call shows an editor). Called once a binding exists: at the end
   * of a decision's per-file loop and right after `ProjectSync.bind` stores a binding. The revert's change event reaches
   * the inert binding, and `leaveInertIfClean` (GS-13c-2b) re-pairs. A path that is no longer stale or dirty is skipped.
   */
  async flushReverts(): Promise<void> {
    if (this.pendingReverts.size === 0) return;
    const paths = [...this.pendingReverts];
    this.pendingReverts.clear();
    for (const rel of paths) {
      if (this.disposed) return;
      const a = this.attachments.get(rel);
      if (!a?.bufferStale || !this.h.isBound(rel) || !this.h.isBufferDirty(rel)) continue;
      try {
        await this.h.revertBuffer(rel);
      } catch (err) {
        this.h.log(`auto-revert of ${rel} failed: ${String(err)}`);
      }
    }
  }

  /**
   * A buffer is about to be bound (decision BD): stale when the file's disk was rewritten with no buffer bound and the
   * buffer is dirty. Clears `diskRewritten`; never clears `bufferStale`.
   */
  bufferBound(rel: string): void {
    const a = this.attachments.get(rel);
    if (!a) return;
    const stale = a.diskRewritten && this.h.isBufferDirty(rel);
    a.diskRewritten = false;
    if (stale && !a.bufferStale) {
      a.bufferStale = true;
      this.batchNotices.revert.add(rel);
      this.queueRevert(rel);
      void this.flushNotices();
    }
  }

  // --- notices and the record ------------------------------------------------------------------------------------------

  /** One message per kind per batch. The choice is handled when it arrives; the gate never waits for the user. */
  private async flushNotices(): Promise<void> {
    const { detached, joined, stopped, revert } = this.batchNotices;
    this.batchNotices = { detached: new Set(), joined: new Set(), stopped: new Set(), revert: new Set() };
    if (revert.size > 0) void this.h.notifier.warn(NOTICE_REVERT_BUFFER);
    if (stopped.size > 0) {
      const text = stopped.size === 1 ? NOTICE_STOPPED_SYNCING_ONE : formatNotice(NOTICE_STOPPED_SYNCING, { n: stopped.size });
      void this.h.notifier.warn(text);
    }
    if (detached.size > 0) {
      const text = detached.size === 1 ? FILES_DETACHED_ONE : formatNotice(FILES_DETACHED, { n: detached.size });
      void this.h.notifier.warn(text, ...FILES_DETACHED_ACTIONS).then(async (choice) => {
        if (choice === FILES_DETACHED_ACTIONS[0]) for (const rel of detached) await this.adopt(rel);
      });
    }
    if (joined.size > 0) {
      void this.h.notifier.warn(formatNotice(FILES_JOINED_LIVE, { n: joined.size }), ...FILES_JOINED_LIVE_ACTIONS).then(async (choice) => {
        if (choice === FILES_JOINED_LIVE_ACTIONS[0]) for (const rel of joined) await this.useMyCheckout(rel);
      });
    }
  }

  async persist(): Promise<void> {
    this.h.stateChanged?.();
    await this.records.request();
  }

  /** The flush-then-flag order matters: a `clean: true` written before the flush would claim a clean shutdown while the store lacks the heads. */
  async dispose(): Promise<void> {
    this.disposed = true;
    this.gate?.dispose();
    this.unsubscribes.splice(0).forEach((u) => u());
    this.o.registry.dispose();
    await this.h.repo.flush().catch(() => {});
    this.clean = true;
    await this.persist();
    await this.records.flush();
  }

  /** Test only: a process kill. No persist, no `clean: true`; the queue drops further writes. */
  abort(): void {
    this.disposed = true;
    this.records.kill();
    this.gate?.dispose();
    this.unsubscribes.splice(0).forEach((u) => u());
    this.o.registry.dispose();
  }
}
