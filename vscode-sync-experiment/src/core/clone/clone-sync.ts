/**
 * Clone mode (GE-10): a folder that holds its own git clone follows its own checkout through the registry instead of
 * merging git's rewrites into a shared doc as if the user had typed them. Everything here is vscode-free; `ProjectSync`
 * supplies a `CloneHost` with the doc and disk operations.
 *
 * Decisions implemented: G9 (arrival), G10 (startup), G13 (removals), G14 (tracked and untracked files), G19 and G21
 * (identity re-verified at startup), G27 (detached files are inert).
 */
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import * as path from 'node:path';
import type { DocHandle, Repo, UrlHeads } from '@automerge/automerge-repo/slim';
import { baselineKey } from '@quarto/quarto-git-epochs/baseline';
import { isBinaryDocument, isBinaryExtension, isTextDocument } from '@quarto/quarto-automerge-schema';
import {
  ADOPT_CONFIRM,
  FILES_DETACHED,
  DISCARD_CHANGE_MESSAGE,
  FILES_DETACHED_ACTIONS,
  FILES_JOINED_LIVE,
  FILES_JOINED_LIVE_ACTIONS,
  NUMBERS,
  arrive,
  arrivalCase,
  canonical,
  caseCollisions,
  decide as decideRow,
  plainCommits,
  formatNotice,
  liveElsewhere,
  normalizeText,
  startupDecision,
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
import { diskBaselineKey } from './baseline';
import { CLONE_MODE, Reconciler, type MergeResult, type ReconcileHost } from './reconcile';
import { RecordQueue, readRecord } from './record';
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
  /** Follow the owner's pointer for the untracked files (G14) after the tracked ones are attached. */
  followPointer(untracked: (rel: string) => boolean, attach: (rel: string, handle: DocHandle<FileDoc>) => Promise<void>): Promise<void>;
  loadDoc(docId: string, signal: AbortSignal): Promise<DocHandle<FileDoc>>;
  logEvent(event: CloneEvent, rel: string, extra: { from?: string; to?: string; reason?: string }): Promise<void>;
  /** The bound buffer's mirror (text and heads), or null when no buffer is bound to the file. */
  mirrorOf(rel: string): { text: string; heads: UrlHeads } | null;
  /** A buffer is open for the file (open, not merely bound). */
  hasBuffer(rel: string): boolean;
  /** The body is GS-13c-2a's: a dirty buffer met a rewrite. A no-op until then. */
  markBufferStale(rel: string): void;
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
  /** Decisions requested by the stale-blob guard; GS-13b replaces the stub with the real request path and latch. */
  readonly decisionRequests: string[] = [];
  private lastRows: Record<string, DecisionRowNumber | '-'> = {};
  /** The paths the latest decision's per-file loop could not act on (decision BF). */
  private dropped = new Set<string>();
  private reevalWanted = false;
  private deciding = false;
  private disposed = false;
  private batchNotices = { detached: new Set<string>(), joined: new Set<string>() };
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
      markBufferStale: (rel) => h.markBufferStale(rel),
      hasBuffer: (rel) => h.hasBuffer(rel),
      setInert: (rel, inert) => h.setInert(rel, inert),
      isDeciding: () => this.deciding,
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
      backstop: () => false, // GS-13b supplies the body
      staleBlob: (rel) => {
        const a = this.attachments.get(rel);
        return !!a && a.blob !== null && rel in this.blobs && a.blob !== this.blobs[rel];
      },
      requestDecision: (rel) => {
        this.decisionRequests.push(rel); // GS-13b: the real request path and its per-file latch
        h.log(`clone: a decision is wanted for ${rel} (its attachment's blob is not HEAD's)`);
      },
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
  isInert(rel: string): boolean {
    return this.attachments.get(rel)?.state === 'detached';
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

    const { blobs: tree } = await this.participating();
    const record = await readRecord(this.h.root);
    this.startRecord = record;
    // Until GS-16 replaces the call: the old startup rule reads an adapter built from the version 2 record.
    const old = record
      ? {
          head: record.head,
          blobs: Object.fromEntries(Object.entries(record.files).flatMap(([p, e]) => (e.blob === null ? [] : [[p, e.blob]]))),
          detached: Object.entries(record.files)
            .filter(([, e]) => e.state === 'detached')
            .map(([p]) => p),
        }
      : null;
    this.decidedHead = record?.head ?? null;
    const plan = startupDecision({ record: old, head: this.head, blobs: tree });
    this.blobs = tree;
    const batch = emptyBatch();
    const blobContent = await this.blobKeys(Object.keys(tree).filter((p) => plan.files[p] === 'arrive').map((p) => tree[p]!));
    for (const [rel, blob] of Object.entries(tree)) {
      try {
        const step = plan.files[rel];
        if (step === 'arrive') await this.arriveFile(rel, blob, batch, blobContent);
        else await this.startupAttach(rel, blob, step === 'stay-detached', batch, blobContent);
      } catch (err) {
        this.h.log(`clone startup failed for ${rel}, falling back to ordinary sync: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
    await this.h.followPointer(
      (rel) => !(rel in this.blobs),
      async (rel, handle) => {
        await this.attachFile(rel, handle, { blob: null, gen: null, write: false });
        await this.reconciler.reconcile(rel);
      },
    );
    this.decidedHead = this.head;
    await this.persist();
    await this.o.pointer.applyDecision(batch).catch((e) => this.h.log(`pointer writer failed: ${String(e)}`));
    await this.flushNotices();

    this.gate = new CloneGate({
      probe: this.o.controllerProbe ?? probe,
      clock: this.o.clock,
      log: (l) => this.h.log(l),
      diskDiffersFromSynced: () => this.snapshotAtTrigger(),
      isOwnWrite: (p) => this.ownEvent === p,
      onDecision: (a) => this.decide(a),
      onReopen: () => {
        this.h.reconcileOpenBuffers();
        void this.reconciler.drainDeferred();
      },
    });
    await this.gate.start();
  }

  /** Reconcile (or stay detached) a file whose blob is unchanged since the record. */
  private async startupAttach(rel: string, blob: string, stayDetached: boolean, batch: PointerBatch, blobs: Map<string, string>): Promise<void> {
    const canon = this.o.registry.canonical(rel, blob);
    if (!canon) return this.arriveFile(rel, blob, batch, blobs);
    const handle = await this.loadCanonical(canon.doc);
    if (!handle) return this.arriveFile(rel, blob, batch, blobs);
    const entry = this.startRecord?.files[rel];
    if (entry && entry.doc === handle.documentId) {
      // GS-12d: the record's attachment for this very document: restore it (baseline, write intent, suspect), do not re-seed it
      const disk = await this.h.readDisk(rel).catch(() => null);
      await this.attachments.restore(rel, { ...entry, blob, gen: canon.gen }, handle, {
        diskKey: disk ? diskBaselineKey(disk) : null,
        clean: this.startRecord!.clean,
      });
      if (stayDetached) {
        await this.attachments.detach(rel);
        return;
      }
      await this.reconciler.reconcile(rel, { ungated: true });
      return;
    }
    await this.attachFile(rel, handle, { blob, gen: canon.gen, write: false, deferPersist: true });
    if (stayDetached) {
      await this.attachments.detach(rel);
      return;
    }
    await this.reconciler.reconcile(rel);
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
      if (this.isInert(rel)) continue;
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
    this.deciding = true;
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
        let disk: DiskContent | null;
        try {
          disk = await this.h.readDisk(rel);
        } catch (err) {
          this.dropFile(rel, 'could not read the disk', err);
          continue;
        }
        if (!disk) continue; // absent: skipped, the attachment untouched, so a blob that changed meanwhile is seen when it returns
        // a detached or removed file whose blob changed has no usable baseline: it is decided as row 5 or 6, never 3 or 4
        const usable = !!a && a.state === 'attached' && !blobChanged && a.baseline !== null;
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
      this.lastRows = rows;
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
    this.retryReattach();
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
   * there is no ephemeral message. A bound buffer owns its file (GS-15 covers that case).
   */
  private async discardRow(rel: string): Promise<void> {
    if (this.h.isBound(rel)) return;
    const r = await this.mergeDisk(rel, { message: DISCARD_CHANGE_MESSAGE });
    if (r.outcome === 'merged') await this.h.logEvent('discarded', rel, { reason: 'the file went back to the commit' });
    else if (r.outcome === 'no-baseline') this.h.log(`clone decision: ${rel}: discard has no baseline; left for the next decision`);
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

  /** A re-attach skipped while the gate was closed gets another look once git is quiet. */
  private retryReattach(): void {
    for (const rel of this.attachments.paths()) if (this.isInert(rel)) void this.maybeReattach(rel);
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
    await this.attachments.attach(rel, handle, a);
  }

  /** `CloneSync.detachFile`: every detach goes through here (GS-13c-1 clears its `eventSinceDetach` set in this one place). */
  async detachFile(rel: string): Promise<void> {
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
    if (this.isInert(rel)) await this.persist();
  }

  /** The file's text equals the shared doc's again: attach without asking. */
  async maybeReattach(rel: string): Promise<void> {
    if (!this.isInert(rel) || this.isClosed() || this.deciding) return;
    const blob = this.blobs[rel];
    const disk = await this.h.readDisk(rel);
    if (blob === undefined || !disk) return;
    const canon = this.o.registry.canonical(rel, blob);
    if (!canon) return;
    const handle = await this.loadCanonical(canon.doc);
    if (!handle || docKey(handle.doc()) !== disk.key) return;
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
    await this.h.writeBytes(rel, bytes);
    await this.persist();
    await this.h.logEvent('detached', rel, { reason: 'use my checkout instead' });
  }

  // --- the registry changed (G7) --------------------------------------------------------------------------------------

  private async onSidecarSwitched(): Promise<void> {
    for (const rel of this.h.attachedPaths()) {
      const h = this.h.handleOf(rel);
      const blob = this.blobs[rel];
      if (h && blob !== undefined && !this.isInert(rel)) {
        this.o.registry.repair({ path: rel, doc: h.documentId, gen: this.attachments.get(rel)?.gen ?? 0 }, blob);
      }
    }
    await this.reevaluate();
  }

  /** After a sidecar change: repair, then re-evaluate every attached file against its canonical doc. */
  async reevaluate(): Promise<void> {
    if (this.disposed) return;
    if (this.deciding || this.isClosed()) {
      this.reevalWanted = true;
      return;
    }
    this.reevalWanted = false;
    const batch = emptyBatch();
    for (const rel of [...this.h.attachedPaths()]) {
      const handle = this.h.handleOf(rel);
      const blob = this.blobs[rel];
      if (!handle || blob === undefined || this.isInert(rel)) continue;
      const view = this.o.registry.view();
      if (view.retired.some((r) => r.path === rel && r.doc === handle.documentId)) {
        this.superseded.add(rel);
        continue;
      }
      if (!view.entries.some((e) => e.path === rel && e.doc === handle.documentId)) {
        this.o.registry.repair({ path: rel, doc: handle.documentId, gen: this.attachments.get(rel)?.gen ?? 0 }, blob);
        continue;
      }
      const canon = canonical(this.o.registry.view(), rel, blob);
      if (!canon || canon.doc === handle.documentId) continue;
      try {
        await this.arriveFile(rel, blob, batch, new Map());
      } catch (err) {
        this.h.log(`clone re-evaluation failed for ${rel}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }
    if (!isEmptyBatch(batch)) await this.o.pointer.applyDecision(batch).catch(() => {});
    await this.persist();
    await this.flushNotices();
  }

  // --- notices and the record ------------------------------------------------------------------------------------------

  /** One message per kind per batch. The choice is handled when it arrives; the gate never waits for the user. */
  private async flushNotices(): Promise<void> {
    const { detached, joined } = this.batchNotices;
    this.batchNotices = { detached: new Set(), joined: new Set() };
    if (detached.size > 0) {
      void this.h.notifier.warn(formatNotice(FILES_DETACHED, { n: detached.size }), ...FILES_DETACHED_ACTIONS).then(async (choice) => {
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
