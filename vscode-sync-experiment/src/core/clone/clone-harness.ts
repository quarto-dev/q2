/**
 * Test-only harness for the clone-mode tests (GE-10): a published git project, a clone of it attached in clone mode,
 * a `ProjectSync` on fakes with a manual clock for the gate, and a second client that registers docs the way another
 * peer on another branch would. Not part of the extension bundle.
 */
import * as fsSync from 'node:fs';
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import { Repo, splice, type DocHandle, type StorageAdapterInterface } from '@automerge/automerge-repo/slim';
import type { IndexDocument } from '@quarto/quarto-automerge-schema';
import type { TestHub } from '@quarto/quarto-sync-client/testing';
import { publishGit, type GitPublication } from '../../headless/publish-git';
import { readProjectMeta, writeProjectMeta } from '../meta';
import { randomUUID } from 'node:crypto';
import { onTestFailed } from 'vitest';
import { ProjectSync, type SyncOptions } from '../project-sync';
import { findDoc, webSocketAdapter } from '../repo';
import { ManualClock, identity, makeFakeHost, sleep, waitFor, type FakeHost } from '../test-support';
import type { TextDoc } from '../text-binding';
import { attachFolder } from './attach-flow';
import { cloneRepo, git, repoWith } from './git-fixtures';
import { next as A } from '@automerge/automerge/slim';
import { asString, createSidecar, registryKey, type Sidecar } from '@quarto/quarto-git-epochs';
import { RegistryClient } from './registry-client';

export interface CloneEnv {
  origin: string;
  clone: string;
  pub: GitPublication;
  host: FakeHost;
  clock: ManualClock;
  sync: ProjectSync;
  /** A second client: registers docs under blobs, edits docs. */
  other: OtherPeer;
  /** The owner's folder id when the env was made with `owner: true`. */
  ownerId?: string;
  /** The document id the index lists at `rel`, as the other peer sees it (poll it with `waitFor`). */
  pointerOf(rel: string): string | undefined;
  /** A gate decision has completed since the engine started (the startup decision does not count; `lastRows` holds the startup rows until then). */
  decided(): boolean;
  /** Advance the manual clock until the controller has decided on the current HEAD (or `condition` holds). */
  settle(condition?: () => boolean | Promise<boolean>): Promise<void>;
  /** Stop the extension and start a new one on the same folder (a window reload). */
  restart(between?: () => void | Promise<void>): Promise<void>;
  stop(): Promise<void>;
  /** A process kill (no persist, no clean flag, no `Repo.shutdown()`), then a new engine on the same folder. Flips the drop flag first. */
  kill(): Promise<void>;
  /** `Repo.flush()` of the current engine. */
  flushStore(): Promise<void>;
  /** The current engine's storage starts dropping saves and removes. */
  dropStoreWrites(): void;
  /** The current engine's storage saves wait until the returned function is called. */
  holdStoreWrites(): () => void;
}

/** A storage wrapper that delegates everything, and can drop or hold saves and removes (the kill seam, decision BJ). */
export class StoreGate {
  dropping = false;
  private held: Promise<void> | null = null;
  hold(): () => void {
    let release!: () => void;
    this.held = new Promise<void>((r) => (release = r));
    return () => {
      release();
      this.held = null;
    };
  }
  wrap = (a: StorageAdapterInterface): StorageAdapterInterface => {
    const gate = this;
    return {
      load: (k) => a.load(k),
      loadRange: (k) => a.loadRange(k),
      removeRange: (k) => a.removeRange(k),
      save: async (k, d) => {
        await gate.held;
        if (!gate.dropping) await a.save(k, d);
      },
      remove: async (k) => {
        await gate.held;
        if (!gate.dropping) await a.remove(k);
      },
    };
  };
}

export class OtherPeer {
  readonly repo: Repo;
  private index!: DocHandle<IndexDocument>;
  private registry!: RegistryClient;
  constructor(private readonly hub: TestHub) {
    this.repo = new Repo({ network: [webSocketAdapter(hub.url)] });
  }
  async open(indexDocId: string): Promise<void> {
    this.index = await findDoc<IndexDocument>(this.repo, indexDocId);
    this.registry = new RegistryClient(this.repo, this.index);
    await this.registry.ensure();
  }
  /** Register a new doc with `text` for `(path, blob)`, as a peer on another branch would. Returns the doc id. */
  async register(p: string, blob: string, text: string, gen?: number): Promise<string> {
    const h = this.repo.create<TextDoc>({ text });
    this.registry.register({ path: p, blob, doc: h.documentId, gen: gen ?? this.registry.nextGeneration(p) });
    await this.flush();
    return h.documentId;
  }
  /** Register an existing doc under another `(path, blob)`: the same doc live under two paths. */
  async registerExisting(p: string, blob: string, doc: string, gen: number): Promise<void> {
    this.registry.register({ path: p, blob, doc, gen });
    await this.flush();
  }
  async registerBinary(p: string, blob: string, content: Uint8Array, hash: string): Promise<string> {
    const h = this.repo.create<unknown>({ content, mimeType: 'image/png', hash });
    this.registry.register({ path: p, blob, doc: h.documentId, gen: this.registry.nextGeneration(p) });
    await this.flush();
    return h.documentId;
  }
  /** Register the doc the clone is attached to under `(p, blob)`, at the next generation (or `gen`). */
  async registerCurrent(p: string, blob: string, docId: string, gen?: number): Promise<void> {
    await this.registerExisting(p, blob, docId, gen ?? this.registry.nextGeneration(p));
  }
  /** Move a doc's registration forward from `(p, oldBlob)` to `(p, newBlob)`, as a peer that relabeled it would. */
  relabel(p: string, oldBlob: string, newBlob: string, doc: string): Promise<void> {
    this.registry.moveForward({ path: p, oldBlob, newBlob, doc });
    return this.flush();
  }
  /** Remove a registry entry outright (test only: no real peer does this), to exercise the repair rule. */
  async dropEntry(p: string, blob: string, doc: string): Promise<void> {
    const sidecar = await this.registry.ensure();
    sidecar.change((d) => void delete d.entries[registryKey(p, blob, doc)]);
    await this.flush();
  }
  /** Point the index at a new, empty sidecar, as another peer's creation that won the race would. Returns its document id. */
  async replaceSidecar(): Promise<string> {
    const h = this.repo.import<Sidecar>(A.save(createSidecar()));
    this.index.change((d) => void ((d as { epochs?: string }).epochs = h.documentId));
    await this.flush();
    this.registry.dispose();
    this.registry = new RegistryClient(this.repo, this.index);
    await this.registry.ensure();
    return h.documentId;
  }
  /** Make `ownerId` the index's `owner`, as the originating folder's `originate` does. */
  async setOwner(ownerId: string): Promise<void> {
    this.index.change((d) => void ((d as { owner?: string }).owner = ownerId));
    await this.flush();
  }
  /** The document id the index lists at `path`, as this peer sees it (undefined when absent). */
  pointer(p: string): string | undefined {
    const v = this.index.doc()?.files[p];
    return v == null ? undefined : asString(v);
  }
  async edit(docId: string, text: string): Promise<void> {
    const h = await findDoc<TextDoc>(this.repo, docId);
    h.change((d) => void (d.text = text));
    await this.flush();
  }
  /** A collaborator's keystrokes: insert `text` at the end of the document text, keeping the text object (unlike `edit`). */
  async append(docId: string, text: string): Promise<void> {
    const h = await findDoc<TextDoc>(this.repo, docId);
    h.change((d) => splice(d, ['text'], d.text.length, 0, text));
    await this.flush();
  }
  async flush(): Promise<void> {
    for (const id of Object.keys(this.repo.handles)) {
      const h = this.repo.handles[id as never] as DocHandle<unknown>;
      if (!(await this.hub.hubHasHeads(h.documentId, h.heads() as string[], 15_000))) throw new Error(`hub never received ${h.documentId}`);
    }
  }
  registryView() {
    return this.registry.view();
  }
  async stop(): Promise<void> {
    this.registry?.dispose();
    await this.repo.shutdown().catch(() => {});
  }
}

export interface EnvOptions {
  /** Prepare the clone (a branch, config) before the extension starts. */
  prepare?: (clone: string, origin: string) => void | Promise<void>;
  /** Do not start the sync; the caller does. */
  noStart?: boolean;
  /** Publish with no registry sidecar (a project whose first git-aware peer creates it). */
  noRegistry?: boolean;
  /** A repository that already holds the files (built by the scenario interpreter): used instead of `repoWith(files)`. */
  origin?: string;
  options?: SyncOptions;
  /** Make the clone folder the project's owner: its `ProjectSync` gets the owner column and the real pointer writer. */
  owner?: boolean;
  /** The owner hook (GE-12 supplies the real one). */
  pointer?: import('./pointer-writer').PointerWriter;
}

export async function makeCloneEnv(hub: TestHub, files: Record<string, string | Buffer>, opts: EnvOptions = {}): Promise<CloneEnv> {
  const origin = opts.origin ?? repoWith(files);
  const pub = await publishGit(origin, hub.url, hub, { registry: !opts.noRegistry });
  const clone = cloneRepo(origin);
  await opts.prepare?.(clone, origin);
  const attached = await attachFolder({ dir: clone, serverUrl: hub.url, indexDocId: pub.indexDocId });
  if (!attached.ok) throw new Error(`attach refused: ${attached.message}`);
  let meta = (await readProjectMeta(clone))!;
  let ownerId: string | undefined;
  const other = new OtherPeer(hub);
  await other.open(pub.indexDocId);
  if (opts.owner) {
    ownerId = 'owner-' + randomUUID();
    await other.setOwner(ownerId);
    meta = { ...meta, ownerId };
    await writeProjectMeta(clone, meta);
  }
  const clock = new ManualClock();
  const host = makeFakeHost(clock);
  let store = new StoreGate();
  const sync = new ProjectSync(clone, meta, identity, host, { ...opts.options, storageWrap: store.wrap, clone: { clock, pointer: opts.pointer, ...opts.options?.clone } });
  if (!opts.noStart) await sync.start();
  let baseDecisions = sync.cloneState()?.decisions ?? 0;
  const env: CloneEnv = {
    origin,
    clone,
    pub,
    host,
    clock,
    sync,
    other,
    ownerId,
    pointerOf: (rel) => other.pointer(rel),
    decided: () => (env.sync.cloneState()?.decisions ?? 0) > baseDecisions,
    async settle(condition) {
      const head = git(clone, 'rev-parse', 'HEAD');
      await waitFor(
        async () => {
          await env.clock.advance(300);
          await sleep(20);
          const s = env.sync.cloneState();
          return condition ? condition() : s?.head === head && !s.gateClosed;
        },
        'the clone controller to decide',
        20_000,
      );
    },
    async restart(between) {
      await env.sync.dispose().catch(() => {});
      await between?.();
      env.host.notifier.messages.length = 0;
      store = new StoreGate();
      env.sync = new ProjectSync(clone, (await readProjectMeta(clone))!, identity, host, { ...opts.options, storageWrap: store.wrap, clone: { clock, pointer: opts.pointer, ...opts.options?.clone } });
      await env.sync.start();
      baseDecisions = env.sync.cloneState()?.decisions ?? 0;
    },
    async kill() {
      store.dropping = true; // before abort(), so nothing the dying engine still saves reaches the disk
      await env.sync.abort();
      env.host.notifier.messages.length = 0;
      store = new StoreGate();
      env.sync = new ProjectSync(clone, (await readProjectMeta(clone))!, identity, host, { ...opts.options, storageWrap: store.wrap, clone: { clock, pointer: opts.pointer, ...opts.options?.clone } });
      await env.sync.start();
      baseDecisions = env.sync.cloneState()?.decisions ?? 0;
    },
    flushStore: () => env.sync.flushStore(),
    dropStoreWrites() {
      store.dropping = true;
    },
    holdStoreWrites: () => store.hold(),
    async stop() {
      await env.sync.dispose().catch(() => {});
      await other.stop();
      await pub.stop();
    },
  };
  // A timeout in these tests says only that something did not happen. On a failure, print what the controller, the log and git
  // saw, so a stuck gate, a lost event and slow git can be told apart from the CI log (found on windows-latest, run 47269531725).
  onTestFailed(() => {
    const out: Record<string, unknown> = {};
    const grab = (k: string, f: () => unknown) => {
      try {
        out[k] = f();
      } catch (e) {
        out[k] = `threw ${(e as Error).message}`;
      }
    };
    grab('cloneState', () => env.sync.cloneState());
    grab('git HEAD', () => git(clone, 'rev-parse', 'HEAD'));
    grab('git status', () => git(clone, 'status', '--short', '--branch'));
    grab('index.lock present', () => fsSync.existsSync(path.join(clone, '.git', 'index.lock')));
    grab('fake clock now (ms)', () => (env.clock as unknown as { now?: () => number }).now?.());
    grab('attachment a.qmd', () => env.sync.attachmentOf('a.qmd'));
    grab('notices shown', () => env.host.notifier.messages.map((m) => m.message.slice(0, 60)));
    grab('log tail', () => (host.log as unknown as { lines?: string[] }).lines?.slice(-40));
    process.stderr.write(`[clone env diag] ${JSON.stringify(out, null, 1)}\n`);
  });
  return env;
}

export const abs = (env: CloneEnv, rel: string) => path.join(env.clone, rel);
export const readDisk = (env: CloneEnv, rel: string) => fs.readFile(abs(env, rel), 'utf8').catch(() => null);
export { git };

/** The user edits a file on disk; the fake watcher reports it as the real one would. */
export async function editDisk(env: CloneEnv, rel: string, text: string): Promise<void> {
  await fs.writeFile(abs(env, rel), text);
  env.host.watcher.fire('change', abs(env, rel));
}
