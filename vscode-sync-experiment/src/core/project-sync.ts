/**
 * Project mode: a real folder on disk mirrored from a Quarto Hub project.
 *
 * Ownership rule: the editor owns files that are open in a buffer (they get a
 * binding, and the editor's autosave writes them to disk); this module owns
 * every other file and writes remote changes straight to disk.
 *
 * `.quarto-hub/` holds device-local state and is never synced:
 *   project.json   index doc id + sync server
 *   automerge/     automerge-repo storage: the index and every file document,
 *                  with full history. This is what makes startup reconciliation
 *                  a proper merge: edits made on disk while offline are applied
 *                  as changes on top of the last-synced document state, so they
 *                  merge with whatever collaborators did meanwhile.
 *   events.jsonl   append-only log of file creation/deletion (hub or local)
 *
 * Nothing else is written into the project (no .gitignore etc.): any file we
 * add outside the ignore list would itself be synced to the hub.
 *
 * This is the vscode-free core (GE-8): the host supplies the file watcher, the
 * open buffers, a notifier, and a logger (see host.ts).
 */
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { createHash } from 'node:crypto';
import type { DocHandle, Repo, StorageAdapterInterface } from '@automerge/automerge-repo/slim';
import { Attachments, type Attachment, type AttachHost, type IntentWriter } from './clone/attachments';
import { MIRROR_MODE, Reconciler, type ReconcileHost } from './clone/reconcile';
import { NO_RECORDS } from './clone/record';
import {
  isBinaryExtension,
  isTextDocument,
  inferMimeType,
  type IndexDocument,
} from '@quarto/quarto-automerge-schema';
import { writeFileDoc, type FileDoc } from './create-folder';
import { excludeMetaDir } from './git-exclude';
import { EditorGate, type GateBuffer, type GateClock } from './editor-gate';
import { Follower, type Clock } from './follower';
import type { BufferBinding, SyncHost } from './host';
import { META_DIR, isIgnoredPath } from './ignore';
import { META_FILE, type ProjectMeta, type ProjectMode } from './meta';
import type { Identity } from './presence';
import { next as A } from '@automerge/automerge';
import { asString, createDiscardAggregator, discardMarkers, discardNotice, movedNotice, readIndexFields, normalizeText, type ControllerProbe, type DecideOutput } from '@quarto/quarto-git-epochs';
import type { NodeGitProbe } from '@quarto/quarto-git-epochs/probe';
import { CloneRefusedError, CloneSync, docKey, type CloneEvent, type CloneState, type DiskContent } from './clone/clone-sync';
import { NOOP_POINTER_WRITER, type PointerWriter } from './clone/pointer-writer';
import { OwnerPointerWriter } from './origination/owner-writer';
import { RegistryClient } from './clone/registry-client';
import type { RegistryView } from '@quarto/quarto-git-epochs';
import { verifyIdentity } from './clone/attach';
import { projectRootMatches } from './join';
import { findDoc, makeRepo, webSocketAdapter } from './repo';
import { UnsafePathError, safeJoin } from './safe-path';
import type { TextDoc } from './text-binding';

const MODE_LABEL = { mirror: 'Quarto Hub: mirror', 'editor-only': 'Quarto Hub: editor only', clone: 'Quarto Hub: clone' } as const;

/** Knobs the tests (and later plans) turn; every one has a product default. */
export interface SyncOptions {
  /** Test only: wraps the project's storage adapter (the harness's kill seam: a wrapper that drops or holds saves). */
  storageWrap?: (a: StorageAdapterInterface) => StorageAdapterInterface;
  /** How long a follower swap may wait for the new doc before it reports `unavailable` (G32: 5000). */
  swapTimeoutMs?: number;
  /** Timers for the swap coordinator and the discard aggregator; default: the real ones. */
  clock?: Clock;
  /** The wall clock for the discard marker's age cutoff (GS-17b); default: `Date.now`. Tests set it. */
  now?: () => number;
  /**
   * Editor-only mode: the git gate's probe and clock. Default: a real git probe on the project
   * directory (no gate when it is not inside a git repository) and the real clock.
   */
  gate?: { probe: ControllerProbe; clock: GateClock; flipWaitMs?: number };
  /** Editor-only: how long to wait for the hub's flip after the gate reopens when `gate` is not given (G32: 10 000). */
  flipWaitMs?: number;
  /** Clone mode, experimental (GS-13c-2c): revert a dirty buffer that git rewrote instead of only showing the notice. Default false. */
  autoRevertDiscardedBuffers?: boolean;
  /** Clone mode: the controller's clock and probe (default: real ones) and the owner hook (default: none). */
  clone?: { clock?: GateClock; probe?: ControllerProbe; pointer?: PointerWriter;
    /** Test only: awaited at the start of the clone host's `readDisk`. */
    beforeReadDisk?: (rel: string) => Promise<void>;
    /** Test only (GS-12d): awaited around the intent write's disk write. */
    writeHooks?: import('./clone/attachments').WriteHooks;
    /** Test only: awaited once per arriving file, after the case is chosen and before the disk guard re-reads the file. */
    beforeArrival?: (rel: string) => void | Promise<void>;
    /** Test only: awaited before each attach (a throw makes that attach fail before it changes anything). */
    beforeAttach?: (rel: string) => void | Promise<void>;
    /** Test only: wraps the real git probe (the clone and, unless `probe` is set, its gate), to make any call fail or lie. */
    gitProbe?: (real: NodeGitProbe) => NodeGitProbe;
    /** Test only: replaces a decision's computed outcome just before it is applied. */
    rowOverride?: (rel: string, computed: DecideOutput | null) => DecideOutput | null;
  };
}

/** Editor-only start refused: the folder is not the hub's own checkout (GS-21). The notifier has already shown why. */
export class EditorOnlyRefusedError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'EditorOnlyRefusedError';
  }
}

export class ProjectSync {
  readonly mode: ProjectMode;
  private clone: CloneSync | null = null;
  /** Mirror mode (GS-12e): the same store and reconcile rule as the clone, with no baselines, no record, and no gate. */
  private mirror: { attachments: Attachments; reconciler: Reconciler } | null = null;
  private mirrorHostObj: (AttachHost & ReconcileHost & IntentWriter) | null = null;
  /** The clone's startup has finished: `syncIndex` must not run before it (it would write shared docs over files the startup has yet to decide, since `isTracked` is empty until then). */
  private cloneReady = false;
  /** The content key last written to each path by this engine (the clone gate ignores the file's own event). */
  private follower!: Follower;
  private gate: EditorGate | null = null;
  private repo!: Repo;
  private index!: DocHandle<IndexDocument>;
  private readonly handles = new Map<string, DocHandle<FileDoc>>(); // rel path -> handle
  private readonly fileListeners = new Map<string, () => void>();
  /** Open buffers bound to a doc: absolute path -> binding. */
  private readonly bound = new Map<string, BufferBinding>();
  /** Explicit (empty) folders last seen in the index, for hub-side removals. */
  private knownFolders = new Set<string>();
  /** Subfolders with their own `.quarto-hub/project.json`: not part of this project (G23). */
  private readonly boundSubfolders = new Set<string>();
  private readonly cleanups: (() => void)[] = [];
  /** Rejected keys already reported, so each index pass does not repeat the log lines. */
  private readonly reportedRejects = new Set<string>();
  /** The discard-marker recipe (GS-17b): the heads each tracked doc had when last read, and the aggregate notice. */
  private readonly discardSeen = new Map<string, A.Heads>();
  private readonly discardDocs = new Map<string, string>(); // rel -> document id, for `discardWatched`
  private readonly discards;

  constructor(
    readonly root: string,
    private readonly meta: ProjectMeta,
    private readonly identity: Identity,
    private readonly host: SyncHost,
    private readonly options: SyncOptions = {},
  ) {
    this.mode = meta.mode ?? 'mirror';
    // Created here, not beside the follower: `track()` first runs in `start()`'s offline phase, before the follower exists.
    this.discards = createDiscardAggregator({
      onBatch: (b) => void this.host.notifier.info(discardNotice(b.documentIds)),
      clock: this.options.clock ?? { setTimeout, clearTimeout },
    });
  }

  private get writesDisk(): boolean {
    return this.mode === 'mirror' || this.mode === 'clone';
  }

  private get log() {
    return this.host.log;
  }

  async start(): Promise<void> {
    // Phase 1, offline: load the last-synced state from local storage and
    // fold in whatever changed on disk since. Doing this before going online
    // means offline edits become changes rooted at the state the disk
    // actually reflected, which is what lets Automerge merge them properly.
    // A freshly attached clone has no local store yet, so it starts online; its startup rule never merges disk into a
    // doc without the registry's answer anyway (G10).
    this.repo = makeRepo(this.root, this.mode === 'clone' ? this.meta.syncServer : null, this.options.storageWrap);
    this.index = await findDoc<IndexDocument>(this.repo, this.meta.indexDocId);
    if (this.mode === 'editor-only') {
      const refusal = await this.verifyEditorOnlyFolder();
      if (refusal) {
        await this.repo.shutdown().catch(() => {});
        this.host.notifier.error(refusal);
        throw new EditorOnlyRefusedError(refusal);
      }
    }
    if (this.mode === 'mirror') this.mirror = this.makeMirror();
    if (this.mode !== 'clone') {
      for (const [rel, docId] of Object.entries(this.index.doc()?.files ?? {})) {
        if ((await this.safePath(rel)) === null) continue;
        const handle = await findDoc<FileDoc>(this.repo, docId);
        if (this.mirror) await this.attachMirror(rel, handle, { write: false });
        else this.track(rel, handle);
      }
      if (this.writesDisk) await this.reconcileDisk();
    }
    this.knownFolders = new Set(Object.keys(this.index.doc()?.folders ?? {}));

    // Phase 2: go online. From here on, changes flow both ways live.
    if (this.mode !== 'clone') this.repo.networkSubsystem.addNetworkAdapter(webSocketAdapter(this.meta.syncServer));
    const onIndex = () => this.background('index sync', () => this.syncIndex());
    this.index.on('change', onIndex);
    this.cleanups.push(() => this.index.off('change', onIndex));

    this.follower = new Follower(
      {
        currentHandle: (rel) => this.handles.get(rel),
        loadDoc: (docId, signal) => this.loadDoc(docId, signal),
        rebind: (rel, newHandle, oldHandle) => this.rebind(rel, newHandle, oldHandle),
        isOpen: (rel) => this.host.buffers.getText(this.absOf(rel)) !== null,
        onSwapped: (rel) => this.gate?.noteSwapped(rel),
        notifier: this.host.notifier,
        log: (line) => this.log.appendLine(line),
        clock: this.options.clock ?? { setTimeout, clearTimeout },
      },
      { swapTimeoutMs: this.options.swapTimeoutMs },
    );
    this.cleanups.push(() => this.follower.dispose());
    if (this.mode === 'editor-only') await this.startGate();
    const { watcher, buffers } = this.host;
    buffers.onOpen((p) => this.bind(p));
    buffers.onClose((p) => this.unbind(p));
    buffers.onSave((p) => this.background('buffer save', () => this.onSave(p)));
    if (this.mode === 'clone') await this.startClone();
    if (this.writesDisk) {
      watcher.onChange((p) => this.background('disk change', () => this.dispatchDiskChange(p)));
      watcher.onCreate((p) => this.background('disk create', () => this.onDiskCreate(p)));
      watcher.onDelete((p) => this.background('disk delete', () => this.onDiskDelete(p)));
    }
    this.cleanups.push(() => watcher.dispose(), () => buffers.dispose());
    buffers.openPaths().forEach((p) => this.bind(p));
    this.log.appendLine(`project sync running: ${this.root} (${this.handles.size} files)`);
    this.updateStatus(); // the persistent status bar item: the mode, plus a clone's detached count
    this.host.notifier.status(`$(sync) Quarto Hub: syncing ${path.basename(this.root)}`, 5000);
  }

  /** Work started by an event handler and not yet finished: `dispose` waits for it. */
  private readonly inFlight = new Set<Promise<void>>();

  /**
   * Run event-driven work without letting a failure escape as an unhandled rejection. A failure is logged (a
   * `realpath` of a folder that is being deleted fails with EPERM on Windows, which says nothing about existence), and
   * `dispose` waits for the work so nothing touches the folder after the engine has stopped.
   */
  private background(what: string, task: () => Promise<void>): void {
    const p = task()
      .catch((err: unknown) => this.log.appendLine(`${what} failed: ${err instanceof Error ? err.message : String(err)}`))
      .finally(() => this.inFlight.delete(p));
    this.inFlight.add(p);
  }

  async dispose(): Promise<void> {
    await this.clone?.dispose().catch(() => {});
    this.cleanups.forEach((c) => c());
    this.cleanups.length = 0;
    await Promise.all([...this.inFlight]);
    this.host.notifier.status(null); // clears the mode item
    this.discards.dispose();
    for (const rel of [...this.handles.keys()]) this.untrack(rel);
    for (const abs of [...this.bound.keys()]) this.unbind(abs);
    await this.repo.flush().catch(() => {});
    await this.repo.shutdown().catch(() => {});
  }

  /**
   * Test only: a process kill. Stops everything without persisting, without `clean: true`, and without
   * `Repo.shutdown()` (which would flush the store and hide a record whose heads the store lacks, decision BJ).
   */
  async abort(): Promise<void> {
    this.clone?.abort();
    this.cleanups.forEach((c) => c());
    this.cleanups.length = 0;
    this.repo.networkSubsystem.disconnect();
    // The abandoned repo is not flushed or shut down.
  }

  /** Test only: completed record writes in clone mode. */
  cloneRecordWrites(): number {
    return this.clone?.recordWrites() ?? 0;
  }

  /** Test only: `Repo.flush()`. */
  async flushStore(): Promise<void> {
    await this.repo.flush();
  }

  /** A file's attachment without its handle (clone or mirror mode). */
  attachmentOf(rel: string): Omit<Attachment, 'handle'> | undefined {
    const a = (this.clone?.attachments ?? this.mirror?.attachments)?.get(rel);
    if (!a) return undefined;
    const { handle: _handle, ...rest } = a;
    return rest;
  }

  /** The index and every tracked file doc with their current heads (URL-encoded). */
  inventory(): { docId: string; heads: string[] }[] {
    return [this.index, ...this.handles.values()].map((h) => ({ docId: h.documentId, heads: h.heads() as string[] }));
  }

  // --- clone mode (GE-10) -------------------------------------------------------

  private async startClone(): Promise<void> {
    const { createGitProbe } = await import('@quarto/quarto-git-epochs/probe');
    const real = createGitProbe({ cwd: this.root });
    const probe = this.options.clone?.gitProbe?.(real) ?? real;
    await excludeMetaDir(this.root).catch(() => false);
    const registry = new RegistryClient(this.repo, this.index);
    registry.log = (line) => this.log.appendLine(line);
    const clone = new CloneSync(this.cloneHost(), {
      identity: this.meta.repo,
      role: this.isOwner() ? 'owner' : 'clone',
      probe,
      controllerProbe: this.options.clone?.probe,
      clock: this.options.clone?.clock ?? { now: () => Date.now(), setTimeout, clearTimeout },
      registry,
      pointer: this.options.clone?.pointer ?? this.ownerPointerWriter(),
      beforeArrival: this.options.clone?.beforeArrival,
      beforeAttach: this.options.clone?.beforeAttach,
      rowOverride: this.options.clone?.rowOverride,
      isIgnored: (rel) => isIgnoredPath(rel, this.boundSubfolders),
      writeHooks: this.options.clone?.writeHooks,
      autoRevertDiscardedBuffers: this.options.autoRevertDiscardedBuffers ?? false,
    });
    // assigned before start(): the inert hook, the bind-time rule, dispatchDocChange routing, and the restore see the clone during startup
    this.clone = clone;
    try {
      await clone.start();
    } catch (err) {
      this.clone = null;
      await clone.dispose().catch(() => {});
      if (err instanceof CloneRefusedError) this.host.notifier.error(err.message);
      throw err;
    }
    this.cloneReady = true;
    this.updateStatus();
  }

  /**
   * The owner hook (GE-12, G16): only the folder whose `ownerId` equals the index's `owner` key writes the pointer. A
   * hub-owned project has no `owner` key, and a second clone with the same user id has a different folder id.
   */
  private ownerPointerWriter(): PointerWriter {
    if (!this.isOwner()) return NOOP_POINTER_WRITER;
    return new OwnerPointerWriter({ repo: this.repo, index: this.index, log: (l) => this.log.appendLine(l) });
  }

  /** This folder originated the project: its `ownerId` equals the index's `owner` key (GS-17a). */
  private isOwner(): boolean {
    const owner = (this.index.doc() as { owner?: unknown } | undefined)?.owner;
    return !!this.meta.ownerId && owner != null && asString(owner) === this.meta.ownerId;
  }

  private cloneHost() {
    return {
      root: this.root,
      repo: this.repo,
      notifier: this.host.notifier,
      log: (line: string) => this.log.appendLine(line),
      handleOf: (rel: string) => this.handles.get(rel),
      attachedPaths: () => [...this.handles.keys()],
      sendMoved: (rel: string) => this.bound.get(this.absOf(rel))?.sendMoved?.(),
      untrack: (rel: string) => this.untrack(rel),
      track: (rel: string, handle: DocHandle<FileDoc>) => this.track(rel, handle),
      mirrorOf: (rel: string) => this.bound.get(this.absOf(rel))?.mirrorState?.() ?? null,
      hasBuffer: (rel: string) => this.host.buffers.getText(this.absOf(rel)) !== null,
      markBufferStale: (rel: string) => this.clone?.markBufferStale(rel),
      isBufferDirty: (rel: string) => this.host.buffers.isDirty(this.absOf(rel)),
      writeDoc: (rel: string, doc: FileDoc) => writeFileDoc(this.root, rel, doc),
      isBound: (rel: string) => this.isBound(rel),
      createDoc: (rel: string, disk: DiskContent) =>
        disk.kind === 'binary'
          ? this.repo.create<FileDoc>({ content: disk.bytes, mimeType: inferMimeType(rel), hash: disk.key } as FileDoc)
          : this.repo.create<FileDoc>({ text: disk.text } as FileDoc), // the disk text, never a dirty buffer's: the typing reaches neither document
      readDisk: async (rel: string): Promise<DiskContent | null> => {
        await this.options.clone?.beforeReadDisk?.(rel);
        return this.readDiskContent(rel);
      },
      writeBytes: async (rel: string, bytes: Uint8Array) => {
        const abs = await this.safePath(rel);
        if (abs === null) return;
        await fs.writeFile(abs, bytes);
      },
      reconcileOpenBuffers: () => void Promise.all([...this.bound.values()].map((b) => b.reconcile?.())),
      spliceBuffer: async (rel: string) => void (await this.bound.get(this.absOf(rel))?.splice?.()),
      resetBuffer: async (rel: string) => void (await this.bound.get(this.absOf(rel))?.reset?.()),
      resetMirror: (rel: string) => this.bound.get(this.absOf(rel))?.resetMirror?.(),
      bufferText: (rel: string) => this.host.buffers.getText(this.absOf(rel)),
      revertBuffer: (rel: string) => this.host.buffers.revertBuffer(this.absOf(rel)),
      followPointer: async (untracked: (rel: string) => boolean, attach: (rel: string, handle: DocHandle<FileDoc>) => Promise<void>) => {
        for (const [rel, docId] of Object.entries(this.index.doc()?.files ?? {})) {
          if (!untracked(rel) || this.handles.has(rel) || (await this.safePath(rel)) === null) continue;
          if (!(await fs.stat(this.absOf(rel)).then((s) => s.isFile(), () => false))) continue; // never create (G14)
          await attach(rel, await findDoc<FileDoc>(this.repo, docId)); // attach, the old merge, then pairIfEqual (CloneSync's closure)
        }
      },
      loadDoc: (docId: string, signal: AbortSignal) => this.loadDoc(docId, signal),
      stateChanged: () => this.updateStatus(),
      logEvent: (event: CloneEvent, rel: string, extra: { from?: string; to?: string; reason?: string }) =>
        this.logEvent(event, rel, 'local', extra),
    };
  }

  /** The track path both modes share: untrack the old handle (sending `moved` first, G25) and track the new one, when the document differs. */
  private async switchTrack(rel: string, handle: DocHandle<FileDoc>): Promise<void> {
    const old = this.handles.get(rel);
    if (old?.documentId !== handle.documentId) {
      this.bound.get(this.absOf(rel))?.sendMoved?.();
      this.untrack(rel);
      this.track(rel, handle);
    }
  }

  /** The text or bytes of a file as the store compares them; null when it cannot be read. */
  private async readDiskContent(rel: string): Promise<DiskContent | null> {
    const abs = this.absOf(rel);
    try {
      if (isBinaryExtension(rel)) {
        const bytes = new Uint8Array(await fs.readFile(abs));
        return { kind: 'binary', bytes, key: createHash('sha256').update(bytes).digest('hex') };
      }
      const text = await fs.readFile(abs, 'utf8');
      return { kind: 'text', text, key: normalizeText(text) };
    } catch {
      return null;
    }
  }

  // --- mirror mode (GS-12e) -------------------------------------------------------

  /**
   * The one object that is a mirror's `AttachHost`, `ReconcileHost`, and `IntentWriter`. A mirror never goes inert, has
   * no gate, no git, and no decision to request, so those members are constants.
   */
  private mirrorHost(): AttachHost & ReconcileHost & IntentWriter {
    return (this.mirrorHostObj ??= {
      sendMoved: (rel) => this.bound.get(this.absOf(rel))?.sendMoved?.(),
      untrack: (rel) => this.untrack(rel),
      track: (rel, handle) => this.track(rel, handle),
      handleOf: (rel) => this.handles.get(rel),
      readDisk: (rel) => this.readDiskContent(rel),
      markBufferStale: () => {},
      noteDiskRewritten: () => {},
      isDeciding: () => false,
      hasBuffer: (rel) => this.host.buffers.getText(this.absOf(rel)) !== null,
      writeDoc: (rel, doc) => writeFileDoc(this.root, rel, doc),
      isBound: (rel) => this.isBound(rel),
      backstop: () => false,
      staleBlob: () => false,
      requestDecision: () => {},
    });
  }

  private makeMirror(): { attachments: Attachments; reconciler: Reconciler } {
    const host = this.mirrorHost();
    const attachments = new Attachments(host, NO_RECORDS, host, undefined, { baselines: false });
    const reconciler = new Reconciler({
      attachments,
      host,
      gateClosed: () => false,
      log: (l) => this.log.appendLine(l),
      mode: MIRROR_MODE,
    });
    return { attachments, reconciler };
  }

  /** Attach a document to `rel` in a mirror: the store's `attach` tracks the handle and, with `write`, writes it. */
  private attachMirror(rel: string, handle: DocHandle<FileDoc>, o: { write: boolean }): Promise<void> {
    return this.mirror!.attachments.attach(rel, handle, { blob: null, gen: null, write: o.write });
  }

  /** The persistent status bar item: the mode, plus the clone's detached count. */
  private updateStatus(): void {
    const st = this.clone?.state();
    const parts: string[] = [MODE_LABEL[this.mode]];
    if (st && st.detached.length > 0) parts.push(`${st.detached.length} detached`);
    this.host.notifier.status(parts.join(' · '));
  }

  /** Clone mode: HEAD, the gate, the attached docs, and the detached files. Null in other modes. */
  cloneState(): CloneState | null {
    return this.clone?.state() ?? null;
  }

  /** Clone mode: ask for a decision on the current HEAD, as the backstop and the stale-blob guard do (GS-18c's idempotence check). */
  requestDecision(): void {
    this.clone?.requestDecision();
  }

  /** Clone mode: the paths the latest decision could not act on (GS-14's `reconcileAll` takes them as its input). */
  lastDropped(): ReadonlySet<string> {
    return this.clone?.lastDropped() ?? new Set();
  }

  /** Clone mode: the registry as this peer sees it. */
  registryView(): RegistryView {
    return this.clone?.registryView() ?? { entries: [] };
  }

  /** The text of the doc attached to `rel`, or undefined. */
  docText(rel: string): string | undefined {
    const doc = this.handles.get(rel)?.doc();
    return isTextDocument(doc) ? doc.text : undefined;
  }

  /** Clone mode: take the shared version of a detached file ("Adopt", asking first when the file has local changes). */
  adopt(rel: string): Promise<boolean> {
    return this.clone?.adopt(rel) ?? Promise.resolve(false);
  }

  useMyCheckout(rel: string): Promise<void> {
    return this.clone?.useMyCheckout(rel) ?? Promise.resolve();
  }
  stayDetached(rel: string): Promise<void> {
    return this.clone?.stayDetached(rel) ?? Promise.resolve();
  }

  // --- helpers -----------------------------------------------------------

  /** Relative slash path if `abs` is a non-ignored file inside this project, else null. */
  private relOf(abs: string): string | null {
    const rel = path.relative(this.root, abs).split(path.sep).join('/');
    if (rel.startsWith('..') || path.isAbsolute(rel) || isIgnoredPath(rel, this.boundSubfolders)) return null;
    return rel;
  }

  private absOf(rel: string): string {
    return path.join(this.root, rel);
  }

  track(rel: string, handle: DocHandle<FileDoc>): void {
    this.handles.set(rel, handle);
    const listener = () => this.background('doc change', () => this.dispatchDocChange(rel));
    const discardListener = this.installDiscardRecipe(rel, handle);
    handle.on('change', listener);
    this.fileListeners.set(rel, () => {
      handle.off('change', listener);
      if (discardListener) handle.off('change', discardListener);
    });
    // The file may already be open in an editor. For a file created in the
    // editor, the open event fires before the file watcher reports the new
    // file, so bind() ran when no handle existed for this path yet and did
    // nothing; without a binding there is no presence, so cursors never
    // showed up until the next activation. Bind now that the handle exists.
    if (this.host.buffers.getText(this.absOf(rel)) !== null) this.bind(this.absOf(rel));
  }

  /**
   * The discard-marker receiver (GS-17b, decision AX): read the `git:discarded` change message on every change to a
   * tracked doc. Off for the owner role, which sends the marker. A handle that is not ready has no heads to start
   * from, so the recipe installs when it is; `untrack` before then cancels it. Returns the listener, or null while
   * the install waits.
   */
  private installDiscardRecipe(rel: string, handle: DocHandle<FileDoc>): ((p: { doc?: A.Doc<unknown> }) => void) | null {
    if (this.isOwner()) return null;
    const listener = ({ doc }: { doc?: A.Doc<unknown> }) => {
      if (!doc || this.handles.get(rel) !== handle) return;
      const seen = this.discardSeen.get(rel);
      if (!seen) return;
      const r = discardMarkers(doc, seen, this.options.now?.());
      this.discardSeen.set(rel, r.seen);
      if (r.hashes.length === 0) return;
      // A detached file's disk is not rewritten by the discard, so it is not counted (the attachment state, not
      // GS-13c-2a's inert predicate: a stale buffer does not stop the rewrite).
      const att = this.attachmentOf(rel);
      if (att && att.state !== 'attached') return;
      for (const h of r.hashes) this.discards.note(handle.documentId, h);
    };
    void handle.whenReady().then(() => {
      if (this.handles.get(rel) !== handle) return;
      const doc = handle.doc();
      if (!doc) return;
      this.discardSeen.set(rel, A.getHeads(doc));
      this.discardDocs.set(rel, handle.documentId);
      handle.on('change', listener);
    });
    return listener;
  }

  /** The document ids with a discard recipe installed (a test and debug check: no follower surface silently misses the marker). */
  discardWatched(): string[] {
    return [...this.discardDocs.values()];
  }

  untrack(rel: string): void {
    const handle = this.handles.get(rel);
    this.fileListeners.get(rel)?.();
    this.discardSeen.delete(rel);
    this.discardDocs.delete(rel);
    const att = this.mirror?.attachments.get(rel);
    if (att && handle && att.handle === handle) void this.mirror!.attachments.markRemoved(rel); // not when a swap has already attached the new doc
    this.handles.delete(rel);
    this.fileListeners.delete(rel);
    // A binding to this handle is stale once the path no longer maps to it.
    this.unbind(this.absOf(rel));
  }

  /**
   * Validate a doc-derived path (G36). A rejected key is skipped and logged
   * (an event line and the output channel), never thrown.
   */
  private async safePath(rel: string): Promise<string | null> {
    try {
      return await safeJoin(this.root, rel);
    } catch (err) {
      if (!(err instanceof UnsafePathError)) throw err;
      if (!this.reportedRejects.has(rel)) {
        this.reportedRejects.add(rel);
        this.log.appendLine(`skipped index key: ${err.message}`);
        await this.logEvent('rejected', rel, 'hub');
      }
      return null;
    }
  }

  private async logEvent(
    event: 'created' | 'deleted' | 'edited-offline' | 'rejected' | 'flipped' | CloneEvent,
    rel: string,
    source: 'hub' | 'local',
    extra: { from?: string; to?: string; reason?: string } = {},
  ): Promise<void> {
    const line = JSON.stringify({ at: new Date().toISOString(), event, path: rel, source, ...extra }) + '\n';
    // A failed append is reported, never thrown (an event is a record, not a step the sync depends on) and
    // never silent: a missing event with no trace cost a Windows run its diagnosis (GE-16a B4).
    await fs.appendFile(path.join(this.root, META_DIR, 'events.jsonl'), line).catch((err: unknown) => {
      this.log.appendLine(`event log append failed (${event} ${rel}): ${(err as Error).message}`);
    });
    this.log.appendLine(`${source}: ${event} ${rel}`);
  }

  /**
   * Env-gated diagnostics (`QUARTO_HUB_DEBUG=1`): the path form each watcher event arrives in, the relative
   * key it maps to, and the clone gate's state. Written to the log and to stderr, so a test run that fails
   * on a platform we cannot observe (Windows) leaves the cause in its output.
   */
  private debugDisk(kind: 'change' | 'create', abs: string, rel: string | null): void {
    if (!process.env.QUARTO_HUB_DEBUG) return;
    const c = this.clone;
    const gate = c
      ? ` closed=${c.isClosed()} inert=${rel ? c.attachmentInert(rel) : '-'} removed=${rel ? c.isRemoved(rel) : '-'} gate=${c.state().gate}`
      : '';
    const line = `debug: disk ${kind} ${abs} rel=${rel ?? 'null'} bound=${rel ? this.isBound(rel) : '-'} tracked=${rel ? this.handles.has(rel) : '-'}${gate}`;
    this.log.appendLine(line);
    process.stderr.write(line + '\n');
  }

  private bind(abs: string): void {
    const rel = this.relOf(abs);
    if (!rel || this.bound.has(abs)) return;
    const handle = this.handles.get(rel);
    if (!handle || !isTextDocument(handle.doc())) return;
    this.clone?.bufferBound(rel); // decision BD: a dirty buffer on a file whose disk was rewritten is inert from birth
    const binding = this.host.buffers.bind(abs, handle as DocHandle<TextDoc>, this.identity, {
      // The Binding keeps the handle it was created with; the base doc id tells the follower
      // whether an edit landed in a doc that is being, or has been, replaced.
      onLocalEdit: () => this.follower?.noteLocalEdit(rel, handle.documentId),
      suspended: () => (this.gate?.isClosed() ?? false) || (this.clone?.isClosed() ?? false),
      inert: () => this.clone?.attachmentInert(rel) ?? false,
      onInertEdit: () => void this.clone?.leaveInertIfClean(rel),
      onMoved: (name) => this.host.notifier.status(movedNotice(name), 3000),
    });
    if (binding) {
      this.bound.set(abs, binding);
      const clone = this.clone;
      if (clone) this.background('auto-revert', () => clone.flushReverts()); // queued by bufferBound above; the binding exists now
    }
  }

  private unbind(abs: string): void {
    const binding = this.bound.get(abs);
    const rel = this.relOf(abs);
    // captured before dispose(): pairBound needs the mirror and the document the binding was on
    const mirror = binding?.mirrorState?.();
    const docId = rel ? this.handles.get(rel)?.documentId : undefined;
    binding?.dispose();
    this.bound.delete(abs);
    if (binding && rel && mirror && docId && this.clone) {
      const clone = this.clone;
      this.background('unbind pair', () => clone.afterUnbind(rel, mirror, docId));
    }
  }

  /** A bound buffer was saved: pair the saved text with the mirror (clone mode). */
  private async onSave(abs: string): Promise<void> {
    const rel = this.relOf(abs);
    if (!rel || !this.clone || !this.isBound(rel)) return;
    if (this.attachmentOf(rel)?.bufferStale || this.clone.isLeaving(rel)) {
      await this.clone.leaveInertIfClean(rel); // the Overwrite path
      return;
    }
    await this.clone.pairBound(rel);
  }

  private isBound(rel: string): boolean {
    return this.bound.has(this.absOf(rel));
  }

  private async listDiskFiles(dir = this.root, out: string[] = []): Promise<string[]> {
    for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
      const abs = path.join(dir, entry.name);
      const rel = path.relative(this.root, abs).split(path.sep).join('/');
      if (isIgnoredPath(rel, this.boundSubfolders)) continue;
      if (entry.isDirectory()) {
        // A subfolder bound to a project of its own is not part of this one.
        if (await fs.stat(path.join(abs, META_DIR, META_FILE)).then(() => true, () => false)) {
          this.boundSubfolders.add(rel);
          continue;
        }
        await this.listDiskFiles(abs, out);
      } else if (entry.isFile()) out.push(rel);
    }
    return out;
  }

  // --- startup reconciliation ----------------------------------------------

  private async reconcileDisk(): Promise<void> {
    const onDisk = new Set(await this.listDiskFiles());
    for (const [rel, handle] of this.handles) {
      if (!onDisk.has(rel)) {
        this.index.change((d) => void delete d.files[rel]);
        this.untrack(rel);
        await this.logEvent('deleted', rel, 'local');
        continue;
      }
      // not `reconcile`: a bound buffer must not defer the startup merge, and no document change is written back here
      const result = await this.mirror!.reconciler.mergeDisk(rel, { noBaseline: 'merge-at-current' });
      if (result.outcome === 'merged' || result.outcome === 'merged-at-current') await this.logEvent('edited-offline', rel, 'local');
    }
    for (const rel of onDisk) if (!this.handles.has(rel)) await this.createFromDisk(rel);
  }

  // --- hub -> disk -------------------------------------------------------------

  /**
   * The owner's pointer moved. A path with no tracked handle is a new entry
   * (written to disk in a mirror, never in editor-only). A path whose doc id
   * differs is a version switch and goes through the swap coordinator (G26):
   * the old doc stays bound until the new one has loaded, edits typed meanwhile
   * stay with the old doc and are counted, and one aggregate notice follows.
   * A path that left the index is removed (the file too, in a mirror).
   */
  private async syncIndex(): Promise<void> {
    const files = this.index.doc()?.files ?? {};
    const clone = this.clone;
    if (this.mode === 'clone' && (!clone || !this.cloneReady)) return; // the clone's startup has not finished: it reads the index itself
    for (const rel of [...this.handles.keys()]) {
      if (clone?.isTracked(rel)) continue; // a tracked file ignores the pointer and its removals (G14, G13)
      if (!(rel in files)) {
        this.untrack(rel);
        const abs = await this.safePath(rel);
        // A clone never deletes a file from the user's working tree because the pointer dropped it.
        if (abs !== null && this.writesDisk && !clone) await fs.rm(abs, { force: true });
        await this.logEvent('deleted', rel, 'hub');
      }
    }
    for (const [rel, docId] of Object.entries(files)) {
      if ((await this.safePath(rel)) === null) continue;
      if (clone?.isTracked(rel)) continue;
      if (clone && !this.handles.has(rel) && !(await fs.stat(this.absOf(rel)).then((s) => s.isFile(), () => false))) continue; // the pointer never creates an untracked file (G14)
      const existing = this.handles.get(rel);
      if (existing) {
        this.follower.indexChanged(rel, docId); // a no-op when the doc is the one already bound
        continue;
      }
      const handle = await findDoc<FileDoc>(this.repo, docId);
      if (this.handles.has(rel)) continue; // another pass got here first
      if (this.mirror) await this.attachMirror(rel, handle, { write: true });
      else {
        this.track(rel, handle);
        const doc = handle.doc();
        if (doc && this.writesDisk) await writeFileDoc(this.root, rel, doc); // clone: the pointer's new entry
      }
      await this.logEvent('created', rel, 'hub');
    }
    if (clone) return; // git owns the folders of a clone
    const folders = new Set(Object.keys(this.index.doc()?.folders ?? {}));
    for (const folder of folders) {
      if (this.knownFolders.has(folder)) continue;
      const abs = await this.safePath(folder);
      if (abs !== null) await fs.mkdir(abs, { recursive: true }).catch(() => {});
    }
    for (const folder of this.knownFolders) {
      // Only remove if still empty: a folder with files is implied by them.
      if (folders.has(folder)) continue;
      const abs = await this.safePath(folder);
      if (abs !== null) await fs.rmdir(abs).catch(() => {});
    }
    this.knownFolders = folders;
  }

  /**
   * Editor-only runs only in the directory the hub serves (GS-21, R3). When the index has a `repo` entry, the folder
   * must be a git repository with a root commit and path prefix the entry names, and `meta.hubRoot` (the hub's
   * `project_root`, recorded at Join) must name the folder. A plain project (no `repo` entry) is not checked.
   * Returns the refusal message, or null. Offline: nothing here needs the network.
   */
  private async verifyEditorOnlyFolder(): Promise<string | null> {
    const repo = readIndexFields(this.index.doc()).repo;
    if (!repo) return null;
    const way = 'Use the Join command and pick clone mode (attach a clone of the repository) or a mirror folder.';
    const { createGitProbe } = await import('@quarto/quarto-git-epochs/probe');
    const probe = createGitProbe({ cwd: this.root });
    let prefix: string;
    try {
      await probe.ready();
      prefix = await probe.showPrefix();
    } catch {
      return `Editor only needs the hub's own directory, and ${this.root} is not inside a git repository. ${way}`;
    }
    const verified = await verifyIdentity(probe, repo);
    if (!verified.ok) return `${this.root} is not the hub's checkout: ${verified.message} ${way}`;
    const want = repo.prefix.replace(/^\/+|\/+$/g, '');
    const have = prefix.replace(/^\/+|\/+$/g, '');
    if (want !== have) {
      return `${this.root} is "${have || '(the repository root)'}" of its repository, but the hub serves "${want || '(the repository root)'}", so it is not the hub's checkout. ${way}`;
    }
    if (!(await projectRootMatches(this.root, this.meta.hubRoot))) {
      return this.meta.hubRoot
        ? `Editor only needs the hub's own directory (${this.meta.hubRoot}), and this folder is ${this.root}. ${way}`
        : `This folder's binding does not record the hub's directory, so editor only cannot confirm it is the hub's own folder. Rejoin through the Join command (${way.charAt(0).toLowerCase()}${way.slice(1)})`;
    }
    return null;
  }

  /** Editor-only: the git gate. No gate (always open) when the folder is not inside a git repository. */
  private async startGate(): Promise<void> {
    let gate = this.options.gate;
    if (!gate) {
      const { createGitProbe } = await import('@quarto/quarto-git-epochs/probe');
      await excludeMetaDir(this.root).catch(() => false); // keep .quarto-hub/ out of `git status`
      const probe = createGitProbe({ cwd: this.root });
      await probe.ready().catch(() => {}); // not a repository: the controller goes off at init
      gate = { probe, clock: { now: () => Date.now(), setTimeout, clearTimeout } };
    }
    this.gate = new EditorGate({
      probe: gate.probe,
      clock: gate.clock,
      notifier: this.host.notifier,
      log: (line) => this.log.appendLine(line),
      flipWaitMs: gate.flipWaitMs ?? this.options.flipWaitMs,
      inspect: () => this.inspectBuffers(),
      reconcile: () => this.bound.forEach((b) => b.reconcile?.()),
    });
    await this.gate.start();
    this.cleanups.push(() => this.gate?.dispose());
  }

  private inspectBuffers(): GateBuffer[] {
    const out: GateBuffer[] = [];
    for (const abs of this.bound.keys()) {
      const rel = this.relOf(abs);
      if (!rel) continue;
      const doc = this.handles.get(rel)?.doc();
      out.push({
        rel,
        text: this.host.buffers.getText(abs),
        docText: isTextDocument(doc) ? doc.text : undefined,
        dirty: this.host.buffers.isDirty(abs),
      });
    }
    return out;
  }

  /**
   * Load the doc a version switch points at. The server answers "unavailable"
   * at once for a doc it has not received yet (the owner may still be
   * uploading it), so keep asking until the swap's signal aborts: the swap
   * timeout (5 s, G32) is what decides the doc is unavailable.
   */
  private async loadDoc(docId: string, signal: AbortSignal): Promise<DocHandle<FileDoc>> {
    for (;;) {
      try {
        return await findDoc<FileDoc>(this.repo, docId, signal);
      } catch (err) {
        if (signal.aborted) throw err;
        await new Promise<void>((resolve) => {
          const t = setTimeout(resolve, 150);
          signal.addEventListener('abort', () => (clearTimeout(t), resolve()), { once: true });
        });
        if (signal.aborted) throw err;
      }
    }
  }

  /**
   * The swap's host step: the path now maps to `newHandle`. The moved message
   * goes out on the old doc before the old Binding is disposed (G25).
   */
  private async rebind(rel: string, newHandle: DocHandle<FileDoc>, oldHandle: DocHandle<FileDoc> | undefined): Promise<void> {
    if (this.mirror) {
      await this.attachMirror(rel, newHandle, { write: true }); // `attach` sends moved, disposes the old Binding, and binds the new doc
    } else {
      await this.switchTrack(rel, newHandle);
      const doc = newHandle.doc();
      if (doc && this.writesDisk) await writeFileDoc(this.root, rel, doc);
    }
    await this.logEvent('flipped', rel, 'hub', { from: oldHandle?.documentId, to: newHandle.documentId });
  }

  /**
   * A document changed. A clone writes it only through its reconcile (attached, unbound, gate open, present at HEAD:
   * G13, G27). A mirror writes it through the same store's intent write: `writeOnly`, because a mirror has no baseline
   * and merging the disk here would revert the change that just arrived. Editor-only owns no disk. A missing file is
   * rewritten (pinned by project-sync.test.ts, "rewrites a file that is missing on disk when its doc changes").
   */
  private async dispatchDocChange(rel: string): Promise<void> {
    if (!this.writesDisk) return;
    if (this.clone) {
      if (this.clone.isDetached(rel)) return void this.clone.maybeReattach(rel);
      await this.clone.reconcile(rel);
      return;
    }
    if (this.isBound(rel) || !this.mirror) return; // the binding + autosave own a bound file
    await this.mirror.reconciler.reconcile(rel, { writeOnly: true });
  }

  // --- disk -> hub ------------------------------------------------------------

  private async dispatchDiskChange(abs: string): Promise<void> {
    const rel = this.relOf(abs);
    this.debugDisk('change', abs, rel);
    if (rel) void this.clone?.noteFsEvent(rel);
    if (!rel) return;
    if (this.clone) {
      if (this.clone.isDetached(rel)) return void this.clone.maybeReattach(rel, { notify: true });
      if (this.clone.isRemoved(rel)) return;
      await this.clone.leaveInertIfClean(rel); // a stale buffer the user reverted or saved is clean now (GS-13c-2b)
      // a bound file's reconcile returns at once (decision V), so its disk event reaches the backstop here (GS-13b)
      if (this.isBound(rel) && (await this.clone.backstopDiskEvent(rel))) return;
      await this.clone.reconcile(rel); // a closed gate defers the pass (git is working: this may be its rewrite, not an edit)
      return;
    }
    if (this.isBound(rel) || !this.mirror) return;
    await this.mirror.reconciler.reconcile(rel); // binary files too (decision BS): the last writer wins
  }

  private async onDiskCreate(abs: string): Promise<void> {
    const rel = this.relOf(abs);
    this.debugDisk('create', abs, rel);
    if (rel) void this.clone?.noteFsEvent(rel);
    // A clone shares a new file when git adds it (arrival step 1), not when it appears on disk.
    if (!rel || this.handles.has(rel) || this.clone) return;
    const stat = await fs.stat(abs).catch(() => null);
    if (stat?.isDirectory()) {
      // Empty folders are only representable via the index's explicit
      // `folders` set (folders implied by file paths are never listed).
      if (this.index.doc()?.folders?.[rel]) return;
      this.index.change((d) => void ((d.folders ??= {})[rel] = true));
      await this.logEvent('created', `${rel}/`, 'local');
      return;
    }
    if (!stat?.isFile()) return;
    await this.createFromDisk(rel);
  }

  private async createFromDisk(rel: string): Promise<void> {
    const abs = this.absOf(rel);
    let handle: DocHandle<FileDoc>;
    if (isBinaryExtension(rel)) {
      const content = new Uint8Array(await fs.readFile(abs));
      const hash = createHash('sha256').update(content).digest('hex');
      handle = this.repo.create<FileDoc>({ content, mimeType: inferMimeType(rel), hash } as FileDoc);
    } else {
      // If the file is already open, the buffer is the freshest copy: with
      // autosave there can be keystrokes not yet on disk, and the binding
      // that track() attaches would otherwise roll them back to the doc.
      const open = this.host.buffers.getText(abs);
      handle = this.repo.create<FileDoc>({ text: open ?? (await fs.readFile(abs, 'utf8')) } as FileDoc);
    }
    await this.attachMirror(rel, handle, { write: false }); // createFromDisk runs in a mirror only
    this.index.change((d) => void (d.files[rel] = handle.documentId));
    await this.logEvent('created', rel, 'local');
  }

  private async onDiskDelete(abs: string): Promise<void> {
    const rel = this.relOf(abs);
    if (rel) void this.clone?.noteFsEvent(rel);
    if (!rel) return;
    if (this.clone && (this.clone.isClosed() || this.clone.isRemoved(rel) || this.clone.isDetached(rel))) return; // git removed it (G13)
    // a sparse checkout or `update-index --skip-worktree` took it off the disk: absent, not deleted (decision S, F-2)
    if (this.clone && (await this.clone.isSkipWorktree(rel))) return;
    // A deleted directory arrives as one event for the directory itself.
    const gone = [...this.handles.keys()].filter((p) => p === rel || p.startsWith(`${rel}/`));
    const goneFolders = Object.keys(this.index.doc()?.folders ?? {}).filter((p) => p === rel || p.startsWith(`${rel}/`));
    if (gone.length === 0 && goneFolders.length === 0) return;
    this.index.change((d) => {
      for (const p of gone) delete d.files[p];
      for (const p of goneFolders) delete d.folders?.[p];
    });
    for (const p of goneFolders) await this.logEvent('deleted', `${p}/`, 'local');
    for (const p of gone) {
      this.untrack(p);
      await this.logEvent('deleted', p, 'local');
    }
  }
}
