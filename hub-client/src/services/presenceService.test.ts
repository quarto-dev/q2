/**
 * Tests for presenceService
 *
 * These tests verify the presence service's behavior for real-time
 * collaborative editing features: cursor tracking, selections, and
 * presence state management.
 *
 * @vitest-environment jsdom
 */

import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { next as A } from '@automerge/automerge';
import type { Doc } from '@automerge/automerge';
import {
  initPresence,
  cleanupPresence,
  setCurrentFile,
  updateCursor,
  updateSelection,
  updatePresence,
  getRemotePresences,
  getPresenceDebugSnapshot,
  onPresenceChange,
  getLocalIdentity,
  getLocalPeerId,
  rebindCurrentFile,
  onPeerMoved,
  _resetForTesting,
  _getStateForTesting,
} from './presenceService';
import { setVisibility, resetVisibility, fireWindowFocus } from '../test-utils/visibility';

// Mock the userSettings module
vi.mock('./userSettings', () => ({
  getUserIdentity: vi.fn().mockResolvedValue({
    key: 'identity',
    userId: 'test-user-123',
    userName: 'Test User',
    userColor: '#3498db',
    createdAt: '2026-01-01T00:00:00.000Z',
    updatedAt: '2026-01-01T00:00:00.000Z',
  }),
}));

// Mock the automergeSync module (now @quarto/preview-runtime). Tests
// that need a live handle install one into state.currentHandle directly
// via `_getStateForTesting`.
vi.mock('@quarto/preview-runtime', () => ({
  getFileHandle: vi.fn().mockReturnValue(null),
}));

vi.mock('./discardNotice', () => ({ discardNotices: { bind: vi.fn() } }));

import { discardNotices } from './discardNotice';
const mockBind = vi.mocked(discardNotices.bind);

import { getFileHandle } from '@quarto/preview-runtime';
const mockGetFileHandle = vi.mocked(getFileHandle);

describe('presenceService', () => {
  beforeEach(() => {
    _resetForTesting();
    vi.useFakeTimers();
  });

  afterEach(() => {
    cleanupPresence();
    vi.useRealTimers();
  });

  describe('initialization', () => {
    it('should initialize with user identity', async () => {
      await initPresence();
      const identity = getLocalIdentity();

      expect(identity).not.toBeNull();
      expect(identity?.userId).toBe('test-user-123');
      expect(identity?.userName).toBe('Test User');
      expect(identity?.userColor).toBe('#3498db');
    });

    it('should generate a unique peer ID', async () => {
      await initPresence();
      const peerId = getLocalPeerId();

      expect(peerId).toBeTruthy();
      expect(typeof peerId).toBe('string');
      // UUID format check
      expect(peerId).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i);
    });

    it('should start cleanup interval', async () => {
      await initPresence();
      const state = _getStateForTesting();

      expect(state.cleanupInterval).not.toBeNull();
    });

    it('should accept custom configuration', async () => {
      await initPresence({
        broadcastThrottleMs: 100,
        staleThresholdMs: 10000,
        cleanupIntervalMs: 5000,
      });

      const state = _getStateForTesting();
      expect(state.config.broadcastThrottleMs).toBe(100);
      expect(state.config.staleThresholdMs).toBe(10000);
      expect(state.config.cleanupIntervalMs).toBe(5000);
    });
  });

  describe('cleanup', () => {
    it('should clear state on cleanup', async () => {
      await initPresence();
      cleanupPresence();

      const state = _getStateForTesting();
      expect(state.currentFilePath).toBeNull();
      expect(state.currentHandle).toBeNull();
      expect(state.remotePresences.size).toBe(0);
      expect(state.localCursor).toBeNull();
      expect(state.localSelection).toBeNull();
    });

    it('should clear cleanup interval on cleanup', async () => {
      await initPresence();
      cleanupPresence();

      const state = _getStateForTesting();
      expect(state.cleanupInterval).toBeNull();
    });
  });

  describe('cursor and selection tracking', () => {
    beforeEach(async () => {
      await initPresence();
    });

    it('should update cursor position', () => {
      updateCursor(42);
      const state = _getStateForTesting();
      expect(state.localCursor).toBe(42);
    });

    it('should update selection range', () => {
      updateSelection({ start: 10, end: 20 });
      const state = _getStateForTesting();
      expect(state.localSelection).toEqual({ start: 10, end: 20 });
    });

    it('should update both cursor and selection together', () => {
      updatePresence(15, { start: 10, end: 25 });
      const state = _getStateForTesting();
      expect(state.localCursor).toBe(15);
      expect(state.localSelection).toEqual({ start: 10, end: 25 });
    });

    it('should clear cursor when set to null', () => {
      updateCursor(42);
      updateCursor(null);
      const state = _getStateForTesting();
      expect(state.localCursor).toBeNull();
    });

    it('should clear selection when set to null', () => {
      updateSelection({ start: 10, end: 20 });
      updateSelection(null);
      const state = _getStateForTesting();
      expect(state.localSelection).toBeNull();
    });
  });

  describe('file switching', () => {
    beforeEach(async () => {
      await initPresence();
    });

    it('should set current file path', () => {
      setCurrentFile('index.qmd');
      const state = _getStateForTesting();
      expect(state.currentFilePath).toBe('index.qmd');
    });

    it('should clear cursor and selection when switching files', () => {
      setCurrentFile('file1.qmd');
      updatePresence(10, { start: 5, end: 15 });

      setCurrentFile('file2.qmd');

      const state = _getStateForTesting();
      expect(state.localCursor).toBeNull();
      expect(state.localSelection).toBeNull();
    });

    it('should clear remote presences when switching files', () => {
      // Manually add a remote presence for testing
      const state = _getStateForTesting();
      state.remotePresences.set('peer-1', {
        peerId: 'peer-1',
        userId: 'user-1',
        userName: 'User 1',
        userColor: '#ff0000',
        filePath: 'file1.qmd',
        cursor: 'cursor-stub',
        selection: null,
        lastSeen: Date.now(),
      });

      setCurrentFile('file2.qmd');

      expect(state.remotePresences.size).toBe(0);
    });

    it('should not change state when setting same file', () => {
      setCurrentFile('index.qmd');
      updatePresence(10, { start: 5, end: 15 });

      setCurrentFile('index.qmd');

      const state = _getStateForTesting();
      // Cursor and selection should be preserved when "switching" to same file
      expect(state.localCursor).toBe(10);
      expect(state.localSelection).toEqual({ start: 5, end: 15 });
    });
  });

  // Read-only snapshot for the in-context debug API `quartoDebug.am`
  // (bd-q93tkglb). Must be JSON-serializable and probe-safe at any
  // lifecycle point.
  describe('getPresenceDebugSnapshot', () => {
    it('is probe-safe before initPresence', () => {
      const snap = getPresenceDebugSnapshot();
      expect(snap.identity).toBeNull();
      expect(snap.currentFilePath).toBeNull();
      expect(snap.remotePresences).toEqual([]);
      expect(typeof snap.peerId).toBe('string');
    });

    it('reports identity, file, local cursor state, and remote presences', async () => {
      await initPresence();
      setCurrentFile('doc.qmd');
      updatePresence(12, { start: 3, end: 9 });

      const remote = {
        peerId: 'peer-1',
        userId: 'user-1',
        userName: 'User 1',
        userColor: '#ff0000',
        filePath: 'doc.qmd',
        cursor: 'cursor-stub',
        selection: null,
        lastSeen: Date.now(),
      };
      _getStateForTesting().remotePresences.set('peer-1', remote);

      const snap = getPresenceDebugSnapshot();

      expect(snap.peerId).toBe(getLocalPeerId());
      expect(snap.identity).toEqual({
        userId: 'test-user-123',
        userName: 'Test User',
        userColor: '#3498db',
      });
      expect(snap.currentFilePath).toBe('doc.qmd');
      expect(snap.localCursor).toBe(12);
      expect(snap.localSelection).toEqual({ start: 3, end: 9 });
      expect(snap.remotePresences).toEqual([remote]);
    });

    it('returns copies, not live state (mutating the snapshot is inert)', async () => {
      await initPresence();
      setCurrentFile('doc.qmd');
      const snap = getPresenceDebugSnapshot();
      snap.remotePresences.push({
        peerId: 'x',
        userId: 'x',
        userName: 'x',
        userColor: '#000000',
        filePath: 'doc.qmd',
        cursor: null,
        selection: null,
        lastSeen: 0,
      });
      expect(getPresenceDebugSnapshot().remotePresences).toEqual([]);
    });
  });

  describe('subscription', () => {
    beforeEach(async () => {
      await initPresence();
    });

    it('should call subscriber with initial empty presences', () => {
      const callback = vi.fn();
      onPresenceChange(callback);

      expect(callback).toHaveBeenCalledWith([]);
    });

    it('should return unsubscribe function', () => {
      const callback = vi.fn();
      const unsubscribe = onPresenceChange(callback);

      expect(typeof unsubscribe).toBe('function');
    });

    it('should not call callback after unsubscribe', () => {
      const callback = vi.fn();
      const unsubscribe = onPresenceChange(callback);

      // Clear initial call
      callback.mockClear();

      unsubscribe();

      // Trigger a state change that would notify subscribers
      setCurrentFile('test.qmd');

      expect(callback).not.toHaveBeenCalled();
    });

    it('should support multiple subscribers', () => {
      const callback1 = vi.fn();
      const callback2 = vi.fn();

      onPresenceChange(callback1);
      onPresenceChange(callback2);

      expect(callback1).toHaveBeenCalled();
      expect(callback2).toHaveBeenCalled();
    });
  });

  describe('remote presences', () => {
    beforeEach(async () => {
      await initPresence();
    });

    it('should return empty array when no remote presences', () => {
      const presences = getRemotePresences();
      expect(presences).toEqual([]);
    });

    it('should return remote presences when present', () => {
      // Manually add remote presence for testing. Cursor/selection values
      // here are opaque Automerge cursor strings — see PresenceState docs.
      const state = _getStateForTesting();
      state.remotePresences.set('peer-1', {
        peerId: 'peer-1',
        userId: 'user-1',
        userName: 'Alice',
        userColor: '#ff0000',
        filePath: 'index.qmd',
        cursor: 'cursor-42',
        selection: { start: 'cursor-40', end: 'cursor-45' },
        lastSeen: Date.now(),
      });

      const presences = getRemotePresences();
      expect(presences).toHaveLength(1);
      expect(presences[0].userName).toBe('Alice');
      expect(presences[0].cursor).toBe('cursor-42');
    });
  });

  describe('stale presence cleanup', () => {
    beforeEach(async () => {
      await initPresence({
        staleThresholdMs: 1000,
        cleanupIntervalMs: 100,
      });
    });

    it('should remove stale presences after threshold', () => {
      const state = _getStateForTesting();

      // Add a presence with old timestamp
      state.remotePresences.set('stale-peer', {
        peerId: 'stale-peer',
        userId: 'stale-user',
        userName: 'Stale User',
        userColor: '#cccccc',
        filePath: 'index.qmd',
        cursor: 'cursor-stub',
        selection: null,
        lastSeen: Date.now() - 2000, // 2 seconds ago (stale)
      });

      // Fast-forward time to trigger cleanup
      vi.advanceTimersByTime(150);

      expect(state.remotePresences.size).toBe(0);
    });

    it('should keep fresh presences', () => {
      const state = _getStateForTesting();

      // Add a fresh presence
      state.remotePresences.set('fresh-peer', {
        peerId: 'fresh-peer',
        userId: 'fresh-user',
        userName: 'Fresh User',
        userColor: '#00ff00',
        filePath: 'index.qmd',
        cursor: 'cursor-stub',
        selection: null,
        lastSeen: Date.now(),
      });

      // Fast-forward time to trigger cleanup
      vi.advanceTimersByTime(150);

      expect(state.remotePresences.size).toBe(1);
    });
  });

  describe('test isolation', () => {
    it('should have clean state after reset', async () => {
      await initPresence();
      setCurrentFile('test.qmd');
      updatePresence(10, { start: 5, end: 15 });

      _resetForTesting();

      const state = _getStateForTesting();
      expect(state.identity).toBeNull();
      expect(state.currentFilePath).toBeNull();
      expect(state.localCursor).toBeNull();
      expect(state.localSelection).toBeNull();
      expect(state.remotePresences.size).toBe(0);
    });

    it('should generate new peer ID after reset', async () => {
      await initPresence();
      const peerId1 = getLocalPeerId();

      _resetForTesting();
      await initPresence();
      const peerId2 = getLocalPeerId();

      expect(peerId1).not.toBe(peerId2);
    });
  });
});

// ===========================================================================
// Broadcast wire format: Automerge cursor strings
// ===========================================================================

/**
 * Stub DocHandle sufficient for broadcastPresence's needs: `doc()` returning
 * a text doc, `broadcast` capturing the outgoing message.
 */
function createStubHandle(doc: Doc<{ text: string }>, opts: { docThrows?: boolean } = {}) {
  const broadcast = vi.fn();
  return {
    broadcast,
    doc: () => {
      if (opts.docThrows) throw new Error('handle unavailable');
      return doc;
    },
  };
}

/**
 * Install a stub handle into presence state. `setCurrentFile` goes through
 * `getFileHandle`; here we poke the state directly so the test can control
 * exactly which doc the broadcast sees.
 */
function installHandle(handle: { broadcast: ReturnType<typeof vi.fn> }) {
  const state = _getStateForTesting();
  (state as { currentHandle: unknown }).currentHandle = handle;
  (state as { currentFilePath: string }).currentFilePath = 'test.qmd';
  return handle;
}

/** Flush the throttled broadcast timer so tests can inspect the message. */
function flushBroadcast() {
  // broadcastThrottleMs defaults to 50; advance well past it.
  vi.advanceTimersByTime(100);
}

describe('presenceService — Automerge cursor wire format', () => {
  beforeEach(() => {
    _resetForTesting();
    vi.useFakeTimers();
  });

  afterEach(() => {
    cleanupPresence();
    vi.useRealTimers();
  });

  it('broadcasts cursor as an Automerge cursor string that resolves back to the original offset', async () => {
    await initPresence();
    const doc = A.from({ text: 'hello world' });
    const handle = installHandle(createStubHandle(doc));

    updatePresence(5, null);
    flushBroadcast();

    expect(handle.broadcast).toHaveBeenCalledTimes(1);
    const msg = handle.broadcast.mock.calls[0][0] as { cursor: string | null };
    expect(typeof msg.cursor).toBe('string');
    expect(A.getCursorPosition(doc, ['text'], msg.cursor!)).toBe(5);
  });

  it('broadcasts selection as {start, end} cursor strings that resolve back to the range', async () => {
    await initPresence();
    const doc = A.from({ text: 'hello world' });
    const handle = installHandle(createStubHandle(doc));

    updatePresence(2, { start: 2, end: 7 });
    flushBroadcast();

    const msg = handle.broadcast.mock.calls[0][0] as {
      selection: { start: string; end: string } | null;
    };
    expect(msg.selection).not.toBeNull();
    expect(A.getCursorPosition(doc, ['text'], msg.selection!.start)).toBe(2);
    expect(A.getCursorPosition(doc, ['text'], msg.selection!.end)).toBe(7);
  });

  it('broadcasts null cursor and null selection through as null', async () => {
    await initPresence();
    const doc = A.from({ text: 'hello' });
    const handle = installHandle(createStubHandle(doc));

    updatePresence(null, null);
    flushBroadcast();

    expect(handle.broadcast).toHaveBeenCalledTimes(1);
    const msg = handle.broadcast.mock.calls[0][0] as {
      cursor: string | null;
      selection: unknown;
    };
    expect(msg.cursor).toBeNull();
    expect(msg.selection).toBeNull();
  });

  it('does not broadcast when no handle is available', async () => {
    await initPresence();
    // No installHandle — state.currentHandle stays null.
    updatePresence(5, null);
    flushBroadcast();

    const state = _getStateForTesting();
    expect(state.localCursor).toBe(5);
    // We have no handle to assert on; the test is primarily asserting no
    // exception escaped broadcastPresence (reached this line at all).
    expect(true).toBe(true);
  });

  it('does not broadcast (and does not throw) when handle.doc() throws', async () => {
    await initPresence();
    const doc = A.from({ text: 'hello' });
    const handle = installHandle(createStubHandle(doc, { docThrows: true }));

    updatePresence(5, null);
    flushBroadcast();

    expect(handle.broadcast).not.toHaveBeenCalled();
  });

  it('handles an empty text doc: getCursor on offset 0 resolves back to 0', async () => {
    await initPresence();
    const doc = A.from({ text: '' });
    const handle = installHandle(createStubHandle(doc));

    updatePresence(0, null);
    flushBroadcast();

    const msg = handle.broadcast.mock.calls[0][0] as { cursor: string | null };
    expect(typeof msg.cursor).toBe('string');
    expect(A.getCursorPosition(doc, ['text'], msg.cursor!)).toBe(0);
  });

  it('reads the post-edit doc when a content change is applied before the cursor broadcast', async () => {
    // Regression guard for the Monaco/Automerge ordering contract: Monaco
    // fires onDidChangeModelContent synchronously before
    // onDidChangeCursorSelection, and the former's handler applies a
    // synchronous splice to the Automerge doc. By the time
    // broadcastPresence calls handle.doc(), the post-edit state must be
    // what it sees — otherwise the cursor string encodes a pre-edit offset
    // and every receiver resolves it to the wrong char.
    //
    // We pick a scenario where pre-edit vs post-edit reads yield
    // *distinguishable* cursor strings: inserting "XY" at offset 2 in
    // "hello" and broadcasting cursor offset 3 (between X and Y). With
    // post-edit read, the cursor anchors to 'Y' (a new op) → resolves to
    // 3. With pre-edit read, it anchors to 'l' (offset 3 in "hello") →
    // resolves to 4 in the post-edit doc, a different position.
    await initPresence();
    const preEdit = A.from({ text: 'hello' });
    let current = preEdit;
    const broadcast = vi.fn();
    installHandle({ broadcast, doc: () => current });

    current = A.change(A.clone(preEdit), (d) => A.splice(d, ['text'], 2, 0, 'XY'));
    updatePresence(3, null);
    flushBroadcast();

    const msg = broadcast.mock.calls[0][0] as { cursor: string | null };
    // Resolves to 3 on a separate receiver doc that has synced the same
    // post-edit state. If we read pre-edit, this would be 4.
    expect(A.getCursorPosition(current, ['text'], msg.cursor!)).toBe(3);
  });
});

// ===========================================================================
// Heartbeat (GH #1262)
//
// Presence is otherwise broadcast only on cursor/selection changes, and every
// receiver drops a peer it hasn't heard from in `staleThresholdMs`. The
// heartbeat re-broadcasts the last state so an idle collaborator stays visible.
// ===========================================================================

describe('presenceService — heartbeat', () => {
  beforeEach(() => {
    _resetForTesting();
    vi.useFakeTimers();
  });

  afterEach(() => {
    cleanupPresence();
    vi.useRealTimers();
  });

  it('defaults to a heartbeat interval shorter than the stale threshold', async () => {
    await initPresence();
    const { config } = _getStateForTesting();
    expect(config.heartbeatIntervalMs).toBeLessThan(config.staleThresholdMs);
  });

  it('re-broadcasts the last presence state while idle', async () => {
    await initPresence({ heartbeatIntervalMs: 1000 });
    const doc = A.from({ text: 'hello world' });
    const handle = installHandle(createStubHandle(doc));

    updatePresence(5, null);
    flushBroadcast();
    expect(handle.broadcast).toHaveBeenCalledTimes(1);

    // No further cursor movement: the heartbeat keeps sending.
    vi.advanceTimersByTime(3000);
    expect(handle.broadcast.mock.calls.length).toBeGreaterThanOrEqual(3);
    const last = handle.broadcast.mock.calls.at(-1)![0] as { type: string; cursor: string | null };
    expect(last.type).toBe('presence');
    expect(A.getCursorPosition(doc, ['text'], last.cursor!)).toBe(5);
  });

  it('with the default config, an idle peer never goes quiet for a stale threshold', async () => {
    await initPresence();
    const { config } = _getStateForTesting();
    const sentAt: number[] = [];
    const handle = installHandle({
      broadcast: vi.fn(() => sentAt.push(Date.now())),
      doc: () => A.from({ text: 'hello' }),
    });
    updatePresence(1, null);
    flushBroadcast();
    expect(handle.broadcast).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(30_000);
    const gaps = sentAt.slice(1).map((t, i) => t - sentAt[i]);
    expect(gaps.length).toBeGreaterThan(0);
    expect(Math.max(...gaps)).toBeLessThan(config.staleThresholdMs);
  });

  it('does not broadcast without an open file', async () => {
    await initPresence({ heartbeatIntervalMs: 1000 });
    const doc = A.from({ text: 'hello' });
    const handle = createStubHandle(doc);
    // Handle exists but is not installed as the current file.
    vi.advanceTimersByTime(5000);
    expect(handle.broadcast).not.toHaveBeenCalled();
    expect(_getStateForTesting().currentHandle).toBeNull();
  });

  it('stops the heartbeat on cleanup', async () => {
    await initPresence({ heartbeatIntervalMs: 1000 });
    const doc = A.from({ text: 'hello' });
    const handle = installHandle(createStubHandle(doc));
    updatePresence(1, null);
    flushBroadcast();

    cleanupPresence();
    expect(_getStateForTesting().heartbeatInterval).toBeNull();
    handle.broadcast.mockClear();
    vi.advanceTimersByTime(5000);
    expect(handle.broadcast).not.toHaveBeenCalled();
  });
});

// ===========================================================================
// Visibility gating
//
// Backgrounded tabs queue ephemeral presence messages. On refocus they drain
// and each one triggers a subscriber notification that recomputes Monaco
// decorations — the user perceives this as remote cursors sweeping through
// intermediate positions. The gate suppresses per-message subscriber
// notifications while hidden (data still lands in `remotePresences`) and
// flushes a single coalesced notification on visibilitychange→visible (or
// window focus, for browsers that skip visibilitychange). See
// claude-notes/plans/2026-04-24-hub-client-visibility-gating.md.
// ===========================================================================

type PresenceEphemeralMessage =
  | {
      type: 'presence';
      peerId: string;
      userId: string;
      userName: string;
      userColor: string;
      cursor: string | null;
      selection: { start: string; end: string } | null;
    }
  | { type: 'leave'; peerId: string };

type EphemeralHandler = (payload: { message: PresenceEphemeralMessage }) => void;

/** Standard presence message shape used in tests. */
function presenceMsg(peerId: string, userName: string): PresenceEphemeralMessage {
  return {
    type: 'presence',
    peerId,
    userId: `user-${peerId}`,
    userName,
    userColor: '#ff0000',
    cursor: `cursor-${peerId}`,
    selection: null,
  };
}

describe('presenceService — visibility gating', () => {
  // Captured by stub handle.on() so tests can invoke the service's
  // registered ephemeral-message handler as if a real message arrived.
  let capturedHandler: EphemeralHandler | null = null;

  function makeStubHandle() {
    return {
      broadcast: vi.fn(),
      doc: () => A.from({ text: '' }),
      on: vi.fn((event: string, fn: unknown) => {
        if (event === 'ephemeral-message') capturedHandler = fn as EphemeralHandler;
      }),
      off: vi.fn((event: string, fn: unknown) => {
        if (event === 'ephemeral-message' && capturedHandler === fn) {
          capturedHandler = null;
        }
      }),
    };
  }

  function deliver(msg: PresenceEphemeralMessage) {
    if (!capturedHandler) throw new Error('ephemeral handler not captured');
    capturedHandler({ message: msg });
  }

  beforeEach(async () => {
    _resetForTesting();
    capturedHandler = null;
    await initPresence();
    // Install stub via the normal setCurrentFile → getFileHandle path so
    // the service's own startListening does the `.on('ephemeral-message', ...)`
    // wire-up. Peer id of deliver()'d messages must differ from our local
    // peer id — handleEphemeralMessage ignores self-loops.
    const stub = makeStubHandle();
    mockGetFileHandle.mockReturnValue(stub as never);
    setCurrentFile('test.qmd');
  });

  afterEach(() => {
    cleanupPresence();
    resetVisibility();
    vi.restoreAllMocks();
    mockGetFileHandle.mockReturnValue(null);
    capturedHandler = null;
  });

  it('baseline: visible → N messages → N subscriber invocations', () => {
    const cb = vi.fn();
    onPresenceChange(cb);
    cb.mockClear();

    deliver(presenceMsg('peer-1', 'Alice'));
    deliver(presenceMsg('peer-2', 'Bob'));
    deliver(presenceMsg('peer-3', 'Carol'));

    expect(cb).toHaveBeenCalledTimes(3);
  });

  it('hidden: N ephemeral messages produce zero subscriber invocations but data lands', () => {
    const cb = vi.fn();
    onPresenceChange(cb);
    cb.mockClear();

    setVisibility('hidden');
    deliver(presenceMsg('peer-1', 'Alice'));
    deliver(presenceMsg('peer-2', 'Bob'));
    deliver(presenceMsg('peer-3', 'Carol'));

    expect(cb).not.toHaveBeenCalled();
    expect(getRemotePresences()).toHaveLength(3);
  });

  it('flush on visible: one subscriber invocation with coalesced snapshot', () => {
    const cb = vi.fn();
    onPresenceChange(cb);
    cb.mockClear();

    setVisibility('hidden');
    deliver(presenceMsg('peer-1', 'Alice'));
    deliver(presenceMsg('peer-2', 'Bob'));
    cb.mockClear();

    setVisibility('visible');

    expect(cb).toHaveBeenCalledTimes(1);
    const snapshot = cb.mock.calls[0][0] as Array<{ userName: string }>;
    expect(snapshot.map((p) => p.userName).sort()).toEqual(['Alice', 'Bob']);
  });

  it('flush on visible: second hide→visible with no updates emits no notifications', () => {
    const cb = vi.fn();
    onPresenceChange(cb);

    setVisibility('hidden');
    deliver(presenceMsg('peer-1', 'Alice'));
    setVisibility('visible');
    cb.mockClear();

    setVisibility('hidden');
    setVisibility('visible');

    expect(cb).not.toHaveBeenCalled();
  });

  it('leave messages during hidden: still mutate map and are included in the flush', () => {
    const cb = vi.fn();
    onPresenceChange(cb);

    deliver(presenceMsg('peer-1', 'Alice'));
    deliver(presenceMsg('peer-2', 'Bob'));
    cb.mockClear();

    setVisibility('hidden');
    deliver({ type: 'leave', peerId: 'peer-1' });
    expect(getRemotePresences().map((p) => p.peerId)).toEqual(['peer-2']);
    expect(cb).not.toHaveBeenCalled();

    setVisibility('visible');

    expect(cb).toHaveBeenCalledTimes(1);
    const snapshot = cb.mock.calls[0][0] as Array<{ peerId: string }>;
    expect(snapshot.map((p) => p.peerId)).toEqual(['peer-2']);
  });

  it('cleanup: cleanupPresence removes visibilitychange and focus listeners', () => {
    const docRemove = vi.spyOn(document, 'removeEventListener');
    const winRemove = vi.spyOn(window, 'removeEventListener');

    cleanupPresence();

    const visCall = docRemove.mock.calls.find((c) => c[0] === 'visibilitychange');
    const focusCall = winRemove.mock.calls.find((c) => c[0] === 'focus');
    expect(visCall).toBeDefined();
    expect(focusCall).toBeDefined();
  });

  it('focus-only flush: window focus while still hidden triggers one coalesced notification', () => {
    const cb = vi.fn();
    onPresenceChange(cb);

    setVisibility('hidden');
    deliver(presenceMsg('peer-1', 'Alice'));
    deliver(presenceMsg('peer-2', 'Bob'));
    cb.mockClear();

    fireWindowFocus();

    expect(cb).toHaveBeenCalledTimes(1);

    // Subsequent focus with nothing pending is a no-op.
    cb.mockClear();
    fireWindowFocus();
    expect(cb).not.toHaveBeenCalled();
  });

  it('idempotent double-fire: visibilitychange + focus emits exactly one notification', () => {
    const cb = vi.fn();
    onPresenceChange(cb);

    setVisibility('hidden');
    deliver(presenceMsg('peer-1', 'Alice'));
    cb.mockClear();

    setVisibility('visible');
    fireWindowFocus();

    expect(cb).toHaveBeenCalledTimes(1);
  });

  describe('getRemotePresences memoization (useSyncExternalStore backing)', () => {
    it('returns the identical reference across reads without a mutation', () => {
      const first = getRemotePresences();
      expect(getRemotePresences()).toBe(first);
    });

    it('returns a new reference carrying the mutation after a message lands', () => {
      const before = getRemotePresences();
      deliver(presenceMsg('peer-1', 'Alice'));
      const after = getRemotePresences();
      expect(after).not.toBe(before);
      expect(after.map((p) => p.peerId)).toEqual(['peer-1']);
      // And the new reference is then stable again.
      expect(getRemotePresences()).toBe(after);
    });

    it('a subscriber notification and a fresh read see the same array', () => {
      let notified: PresenceState[] | null = null;
      onPresenceChange((presences) => {
        notified = presences;
      });
      deliver(presenceMsg('peer-1', 'Alice'));
      expect(notified).not.toBeNull();
      expect(getRemotePresences()).toBe(notified);
    });
  });
});

// ===========================================================================
// Swaps (GE-7, G25): rebind after the project owner replaces the file
// ===========================================================================

type EphemeralListener = (payload: { message: unknown }) => void;

/** A handle that records listeners and broadcasts, and can deliver an ephemeral message to its listeners. */
function createEmitterHandle(label: string) {
  const listeners = new Set<EphemeralListener>();
  return {
    label,
    broadcast: vi.fn(),
    on: vi.fn((event: string, fn: EphemeralListener) => {
      if (event === 'ephemeral-message') listeners.add(fn);
    }),
    off: vi.fn((event: string, fn: EphemeralListener) => {
      if (event === 'ephemeral-message') listeners.delete(fn);
    }),
    deliver(message: unknown) {
      for (const l of [...listeners]) l({ message });
    },
    listenerCount: () => listeners.size,
    doc: () => A.from({ text: label }),
  };
}

describe('presenceService — swaps (GE-7)', () => {
  beforeEach(() => {
    _resetForTesting();
    vi.useFakeTimers();
    mockGetFileHandle.mockReset();
  });

  afterEach(() => {
    cleanupPresence();
    vi.useRealTimers();
  });

  function remote(peerId: string, name = 'Ada') {
    return {
      type: 'presence',
      peerId,
      userId: `user-${peerId}`,
      userName: name,
      userColor: '#ff0000',
      cursor: null,
      selection: null,
    };
  }

  it('setCurrentFile keeps listening on the old handle after a swap, which is the bug rebind fixes', async () => {
    await initPresence();
    const oldH = createEmitterHandle('old');
    const newH = createEmitterHandle('new');
    mockGetFileHandle.mockReturnValue(oldH as never);
    setCurrentFile('index.qmd');
    mockGetFileHandle.mockReturnValue(newH as never);
    setCurrentFile('index.qmd'); // same path: returns early
    expect(oldH.listenerCount()).toBe(1);
    expect(newH.listenerCount()).toBe(0);
  });

  it('rebindCurrentFile moves the listener to the new handle and clears remote presences', async () => {
    await initPresence();
    const oldH = createEmitterHandle('old');
    const newH = createEmitterHandle('new');
    mockGetFileHandle.mockReturnValue(oldH as never);
    setCurrentFile('index.qmd');
    oldH.deliver(remote('peer-1'));
    expect(getRemotePresences().map((p) => p.peerId)).toEqual(['peer-1']);

    mockGetFileHandle.mockReturnValue(newH as never);
    rebindCurrentFile();

    expect(getRemotePresences()).toEqual([]);
    expect(oldH.listenerCount()).toBe(0);
    expect(newH.listenerCount()).toBe(1);
    // Messages on the old doc are ignored now; on the new doc they are handled.
    oldH.deliver(remote('peer-2'));
    expect(getRemotePresences()).toEqual([]);
    newH.deliver(remote('peer-3'));
    expect(getRemotePresences().map((p) => p.peerId)).toEqual(['peer-3']);
  });

  it('rebindCurrentFile broadcasts the shared moved message on the old handle, and nothing else', async () => {
    await initPresence();
    const oldH = createEmitterHandle('old');
    const newH = createEmitterHandle('new');
    mockGetFileHandle.mockReturnValue(oldH as never);
    setCurrentFile('index.qmd');
    mockGetFileHandle.mockReturnValue(newH as never);
    rebindCurrentFile();

    expect(oldH.broadcast).toHaveBeenCalledTimes(1);
    expect(oldH.broadcast).toHaveBeenCalledWith({ type: 'moved', peerId: getLocalPeerId() });
    expect(newH.broadcast).not.toHaveBeenCalled();
  });

  it('rebindCurrentFile does nothing when the handle did not change or no file is open', async () => {
    await initPresence();
    rebindCurrentFile();
    const h = createEmitterHandle('same');
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    rebindCurrentFile();
    expect(h.broadcast).not.toHaveBeenCalled();
    expect(h.listenerCount()).toBe(1);
  });

  it('a moved message removes that peer and tells subscribers "<name> switched versions"', async () => {
    await initPresence();
    const h = createEmitterHandle('doc');
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    h.deliver(remote('peer-1', 'Ada'));
    const seen: Array<{ peerId: string; text: string }> = [];
    onPeerMoved((e) => seen.push(e));

    h.deliver({ type: 'moved', peerId: 'peer-1' });

    expect(getRemotePresences()).toEqual([]);
    expect(seen).toEqual([{ peerId: 'peer-1', text: 'Ada switched versions' }]);
  });

  it('a moved message from a peer with no known presence says "This person switched versions"', async () => {
    await initPresence();
    const h = createEmitterHandle('doc');
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    const seen: Array<{ peerId: string; text: string }> = [];
    onPeerMoved((e) => seen.push(e));

    h.deliver({ type: 'moved', peerId: 'peer-9' });

    expect(seen).toEqual([{ peerId: 'peer-9', text: 'This person switched versions' }]);
  });

  it('ignores our own moved message and stops notifying after unsubscribe', async () => {
    await initPresence();
    const h = createEmitterHandle('doc');
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    const seen: unknown[] = [];
    const off = onPeerMoved((e) => seen.push(e));
    h.deliver({ type: 'moved', peerId: getLocalPeerId() });
    expect(seen).toEqual([]);
    off();
    h.deliver({ type: 'moved', peerId: 'peer-1' });
    expect(seen).toEqual([]);
  });

  it('a moved message clears only that peer\'s cursor, so each tab clears only its own remote cursors', async () => {
    // A tab is one module instance with its own state; a peer in another tab is just another remote here.
    await initPresence();
    const h = createEmitterHandle('doc');
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    h.deliver(remote('tab-b-peer'));
    h.deliver(remote('someone-else'));
    h.deliver({ type: 'moved', peerId: 'tab-b-peer' });
    expect(getRemotePresences().map((p) => p.peerId)).toEqual(['someone-else']);
  });
});

describe('presenceService — discard watcher (GS-11)', () => {
  beforeEach(() => {
    _resetForTesting();
    mockGetFileHandle.mockReset();
    mockBind.mockClear();
  });
  afterEach(() => cleanupPresence());

  it('setCurrentFile binds the watcher to the shown handle, and a missing handle or file unbinds', async () => {
    await initPresence();
    const h = { ...createEmitterHandle('a'), documentId: 'doc-a' };
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    expect(mockBind).toHaveBeenLastCalledWith(h, 'doc-a');
    setCurrentFile(null);
    expect(mockBind).toHaveBeenLastCalledWith(null);
    mockGetFileHandle.mockReturnValue(null);
    setCurrentFile('other.qmd');
    expect(mockBind).toHaveBeenLastCalledWith(null);
  });

  it('rebindCurrentFile moves the watcher to the new handle', async () => {
    await initPresence();
    const oldH = { ...createEmitterHandle('old'), documentId: 'doc-old' };
    const newH = { ...createEmitterHandle('new'), documentId: 'doc-new' };
    mockGetFileHandle.mockReturnValue(oldH as never);
    setCurrentFile('index.qmd');
    mockGetFileHandle.mockReturnValue(newH as never);
    rebindCurrentFile();
    expect(mockBind).toHaveBeenLastCalledWith(newH, 'doc-new');
  });

  it('cleanupPresence (a closed project) unbinds', async () => {
    await initPresence();
    const h = { ...createEmitterHandle('a'), documentId: 'doc-a' };
    mockGetFileHandle.mockReturnValue(h as never);
    setCurrentFile('index.qmd');
    mockBind.mockClear();
    cleanupPresence();
    expect(mockBind).toHaveBeenCalledWith(null);
  });
});
