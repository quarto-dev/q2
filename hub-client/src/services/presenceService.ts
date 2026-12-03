/**
 * Presence Service
 *
 * Manages real-time presence (cursors, selections) for collaborative editing.
 * Uses Automerge's ephemeral messaging to broadcast and receive presence state.
 */

import type { DocHandle, DocHandleEphemeralMessagePayload } from '@automerge/automerge-repo';
import { next as A } from '@automerge/automerge';
import { getFileHandle } from '@quarto/preview-runtime';
import { movedNotice, type MovedMessage } from '@quarto/quarto-git-epochs';
import { getUserIdentity } from './userSettings';
import { discardNotices } from './discardNotice';
import type { UserSettings } from './storage/types';

/**
 * Presence state for a remote user.
 *
 * `cursor` and `selection` carry Automerge cursor strings
 * (see `A.getCursor` / `A.getCursorPosition`) — opaque tokens anchored to
 * the current file's `['text']` sequence. The receiver resolves them to
 * numeric offsets against its own local doc; this is what keeps remote
 * cursors stable under concurrent edits without hand-rolled OT.
 */
export interface PresenceState {
  peerId: string;
  userId: string;
  userName: string;
  userColor: string;
  filePath: string;
  cursor: string | null;
  selection: { start: string; end: string } | null;
  lastSeen: number;
}

/**
 * Presence message broadcast via ephemeral messaging. Same wire shape as
 * {@link PresenceState}'s cursor fields — see PresenceState doc comment.
 */
interface PresenceMessage {
  type: 'presence';
  peerId: string;
  userId: string;
  userName: string;
  userColor: string;
  cursor: string | null;
  selection: { start: string; end: string } | null;
}

/**
 * Leave message broadcast when user leaves a file or disconnects.
 */
interface PresenceLeaveMessage {
  type: 'leave';
  peerId: string;
}

type EphemeralMessage = PresenceMessage | PresenceLeaveMessage | MovedMessage;

/**
 * Callback for presence changes.
 */
type PresenceChangeCallback = (presences: PresenceState[]) => void;

/**
 * What subscribers hear when a peer leaves the doc because the project owner replaced it (G25): the peer's id and the
 * short text to show ("Ada switched versions").
 */
export interface PeerMovedEvent {
  peerId: string;
  text: string;
}
type PeerMovedCallback = (event: PeerMovedEvent) => void;

/**
 * Configuration options for the presence service.
 */
interface PresenceConfig {
  /** How often to broadcast presence updates (ms). Default: 50 */
  broadcastThrottleMs: number;
  /** How long before a user is considered stale (ms). Default: 5000 */
  staleThresholdMs: number;
  /** How often to clean up stale presences (ms). Default: 2000 */
  cleanupIntervalMs: number;
  /**
   * How often to re-broadcast our presence while a file is open, even if the
   * cursor hasn't moved (ms). Must stay below `staleThresholdMs`, or idle
   * peers drop out of everyone else's presence (GH #1262). Default: 2000
   */
  heartbeatIntervalMs: number;
}

const DEFAULT_CONFIG: PresenceConfig = {
  broadcastThrottleMs: 50,
  staleThresholdMs: 5000,
  cleanupIntervalMs: 2000,
  heartbeatIntervalMs: 2000,
};

/**
 * Internal state for the presence service.
 */
interface PresenceServiceState {
  // Our identity
  peerId: string;
  identity: UserSettings | null;

  // Current file we're tracking presence for
  currentFilePath: string | null;
  currentHandle: DocHandle<unknown> | null;

  // Remote presences for current file
  remotePresences: Map<string, PresenceState>;

  // Our current cursor/selection state
  localCursor: number | null;
  localSelection: { start: number; end: number } | null;

  // Throttling
  lastBroadcastTime: number;
  pendingBroadcast: ReturnType<typeof setTimeout> | null;

  // Cleanup interval
  cleanupInterval: ReturnType<typeof setInterval> | null;

  // Heartbeat interval (re-broadcasts presence while idle)
  heartbeatInterval: ReturnType<typeof setInterval> | null;

  // Subscribers
  subscribers: Set<PresenceChangeCallback>;
  movedSubscribers: Set<PeerMovedCallback>;

  // Event listener cleanup
  messageHandler: ((payload: DocHandleEphemeralMessagePayload<unknown>) => void) | null;
  visibilityHandler: (() => void) | null;
  focusHandler: (() => void) | null;

  // Visibility gate: set while hidden by `notifySubscribers`; flushed by
  // the visibilitychange/focus handlers. See
  // claude-notes/plans/2026-04-24-hub-client-visibility-gating.md.
  pendingNotify: boolean;

  // Configuration
  config: PresenceConfig;
}

const state: PresenceServiceState = {
  peerId: crypto.randomUUID(),
  identity: null,
  currentFilePath: null,
  currentHandle: null,
  remotePresences: new Map(),
  localCursor: null,
  localSelection: null,
  lastBroadcastTime: 0,
  pendingBroadcast: null,
  cleanupInterval: null,
  heartbeatInterval: null,
  subscribers: new Set(),
  movedSubscribers: new Set(),
  messageHandler: null,
  visibilityHandler: null,
  focusHandler: null,
  pendingNotify: false,
  config: DEFAULT_CONFIG,
};

/**
 * Initialize the presence service.
 * Must be called before using other presence functions.
 */
export async function initPresence(config?: Partial<PresenceConfig>): Promise<void> {
  // Merge config
  if (config) {
    state.config = { ...DEFAULT_CONFIG, ...config };
  }

  // Load user identity
  state.identity = await getUserIdentity();

  // Start cleanup interval
  if (state.cleanupInterval) {
    clearInterval(state.cleanupInterval);
  }
  state.cleanupInterval = setInterval(cleanupStalePresences, state.config.cleanupIntervalMs);

  // Start heartbeat. Presence is otherwise sent only on cursor/selection
  // changes, and receivers drop peers they haven't heard from in
  // `staleThresholdMs`. `broadcastPresence` is a no-op without an open file.
  if (state.heartbeatInterval) {
    clearInterval(state.heartbeatInterval);
  }
  state.heartbeatInterval = setInterval(broadcastPresence, state.config.heartbeatIntervalMs);

  // Attach visibility + focus listeners. Both flush via the same
  // idempotent helper, so double-firing is harmless. `focus` covers the
  // documented cases where visibilitychange doesn't fire (Chrome/Edge
  // DevTools "Emulate a focused page"; Firefox macOS Cmd-H → Cmd-Tab;
  // headless Chrome on tab switch; Brave/Chrome on HTTP with DevTools).
  attachVisibilityListeners();
}

/**
 * Clean up the presence service.
 * Call this when disconnecting or unmounting.
 */
export function cleanupPresence(): void {
  // Broadcast leave message if we have a current file
  if (state.currentHandle) {
    broadcastLeave();
  }

  // Stop listening to current handle
  stopListening();

  // Detach visibility + focus listeners
  detachVisibilityListeners();

  // Clear cleanup interval
  if (state.cleanupInterval) {
    clearInterval(state.cleanupInterval);
    state.cleanupInterval = null;
  }

  // Clear heartbeat interval
  if (state.heartbeatInterval) {
    clearInterval(state.heartbeatInterval);
    state.heartbeatInterval = null;
  }

  // Clear pending broadcast
  if (state.pendingBroadcast) {
    clearTimeout(state.pendingBroadcast);
    state.pendingBroadcast = null;
  }

  // Clear state
  state.currentFilePath = null;
  state.currentHandle = null;
  discardNotices.bind(null);
  state.remotePresences.clear();
  state.localCursor = null;
  state.localSelection = null;
  state.pendingNotify = false;

  // Notify subscribers
  notifySubscribers();
}

/**
 * Set the current file for presence tracking.
 * Call this when the user switches to editing a different file.
 */
export function setCurrentFile(filePath: string | null): void {
  // If same file, do nothing
  if (filePath === state.currentFilePath) {
    return;
  }

  // Broadcast leave on old file
  if (state.currentHandle) {
    broadcastLeave();
    stopListening();
  }

  // Clear remote presences when switching files
  state.remotePresences.clear();
  state.localCursor = null;
  state.localSelection = null;

  // Set new file
  state.currentFilePath = filePath;

  if (filePath) {
    const handle = getFileHandle(filePath);
    if (handle) {
      state.currentHandle = handle;
      startListening();
      discardNotices.bind(handle, handle.documentId);
    } else {
      state.currentHandle = null;
      discardNotices.bind(null);
    }
  } else {
    state.currentHandle = null;
    discardNotices.bind(null);
  }

  // Notify subscribers
  notifySubscribers();
}

/**
 * Rebind presence to the handle the current path now resolves to (GE-7). Call it when a swap of the open file
 * completes. `setCurrentFile` returns early for an unchanged path, so without this the service would keep listening and
 * broadcasting on the old handle. It tells the peers on the old doc that we moved (the shared `moved` message, not a
 * `leave`), stops listening there, forgets the remote cursors (they point into a doc we no longer show), and listens on
 * the new handle. Does nothing when no file is open or the handle did not change.
 */
export function rebindCurrentFile(): void {
  const path = state.currentFilePath;
  if (!path) return;
  const next = getFileHandle(path) as DocHandle<unknown> | null;
  if (next === state.currentHandle) return;

  if (state.currentHandle) {
    const moved: MovedMessage = { type: 'moved', peerId: state.peerId };
    state.currentHandle.broadcast(moved);
    stopListening();
  }
  state.remotePresences.clear();
  state.currentHandle = next;
  if (next) startListening();
  discardNotices.bind(next, next?.documentId);
  notifySubscribers();
}

/**
 * Subscribe to "this person switched versions" events from peers that left the doc because of a swap (G25).
 * Returns an unsubscribe function.
 */
export function onPeerMoved(callback: PeerMovedCallback): () => void {
  state.movedSubscribers.add(callback);
  return () => {
    state.movedSubscribers.delete(callback);
  };
}

/**
 * Update the local cursor position.
 * This will be broadcast to other users (throttled).
 */
export function updateCursor(offset: number | null): void {
  state.localCursor = offset;
  scheduleBroadcast();
}

/**
 * Update the local selection range.
 * This will be broadcast to other users (throttled).
 */
export function updateSelection(selection: { start: number; end: number } | null): void {
  state.localSelection = selection;
  scheduleBroadcast();
}

/**
 * Update both cursor and selection at once.
 * This is more efficient than calling updateCursor and updateSelection separately.
 */
export function updatePresence(
  cursor: number | null,
  selection: { start: number; end: number } | null
): void {
  state.localCursor = cursor;
  state.localSelection = selection;
  scheduleBroadcast();
}

/**
 * Read-only, JSON-serializable snapshot of the presence service's
 * state for the in-context debug API `quartoDebug.am` (bd-q93tkglb).
 * Probe-safe at any lifecycle point (before init, after cleanup).
 * Returns copies — mutating the snapshot never touches live state.
 * `identity` is the presence-relevant projection of UserSettings.
 */
export interface PresenceDebugSnapshot {
  peerId: string;
  identity: { userId: string; userName: string; userColor: string } | null;
  currentFilePath: string | null;
  localCursor: number | null;
  localSelection: { start: number; end: number } | null;
  remotePresences: PresenceState[];
}

export function getPresenceDebugSnapshot(): PresenceDebugSnapshot {
  return {
    peerId: state.peerId,
    identity: state.identity
      ? {
          userId: state.identity.userId,
          userName: state.identity.userName,
          userColor: state.identity.userColor,
        }
      : null,
    currentFilePath: state.currentFilePath,
    localCursor: state.localCursor,
    localSelection: state.localSelection ? { ...state.localSelection } : null,
    remotePresences: Array.from(state.remotePresences.values(), (p) => ({
      ...p,
      selection: p.selection ? { ...p.selection } : null,
    })),
  };
}

/**
 * Memoized array view of `remotePresences`. `useSyncExternalStore`
 * requires `getSnapshot` to return an identical reference until the data
 * changes, and `Array.from(...)` per call cannot provide that. The version
 * is bumped by `notifySubscribers` — the funnel every mutation goes
 * through — including while the tab is hidden (the visibility gate defers
 * subscriber callbacks, not data freshness).
 */
let presencesVersion = 0;
let presencesCache: { version: number; presences: PresenceState[] } = {
  version: -1,
  presences: [],
};

/**
 * Get the current remote presences for the current file.
 * Referentially stable between mutations; treat the result as read-only.
 */
export function getRemotePresences(): PresenceState[] {
  if (presencesCache.version !== presencesVersion) {
    presencesCache = {
      version: presencesVersion,
      presences: Array.from(state.remotePresences.values()),
    };
  }
  return presencesCache.presences;
}

/**
 * Subscribe to presence changes.
 * Returns an unsubscribe function.
 */
export function onPresenceChange(callback: PresenceChangeCallback): () => void {
  state.subscribers.add(callback);

  // Immediately call with current state
  callback(getRemotePresences());

  return () => {
    state.subscribers.delete(callback);
  };
}

/**
 * Get the current user's identity.
 */
export function getLocalIdentity(): UserSettings | null {
  return state.identity;
}

/**
 * Refresh the local identity from storage.
 * Call this after the user updates their name or color.
 */
export async function refreshIdentity(): Promise<void> {
  state.identity = await getUserIdentity();
  // Immediately broadcast updated identity
  broadcastPresence();
}

/**
 * Get the local peer ID.
 * This is unique per browser session.
 */
export function getLocalPeerId(): string {
  return state.peerId;
}

// Internal functions

function startListening(): void {
  if (!state.currentHandle) return;

  state.messageHandler = (payload: DocHandleEphemeralMessagePayload<unknown>) => {
    // The message is wrapped in a payload object
    const message = payload.message as EphemeralMessage;
    if (message && typeof message === 'object' && 'type' in message) {
      handleEphemeralMessage(message);
    }
  };

  // Listen for ephemeral messages on the document handle
  state.currentHandle.on('ephemeral-message', state.messageHandler);
}

function stopListening(): void {
  if (!state.currentHandle || !state.messageHandler) return;

  state.currentHandle.off('ephemeral-message', state.messageHandler);
  state.messageHandler = null;
}

function handleEphemeralMessage(message: EphemeralMessage): void {
  // Ignore our own messages
  if (message.peerId === state.peerId) {
    return;
  }

  if (message.type === 'moved') {
    // The peer left this doc because the project owner replaced it: drop its cursor and say so briefly.
    const name = state.remotePresences.get(message.peerId)?.userName;
    state.remotePresences.delete(message.peerId);
    notifySubscribers();
    const event: PeerMovedEvent = { peerId: message.peerId, text: movedNotice(name) };
    for (const cb of [...state.movedSubscribers]) cb(event);
    return;
  }

  if (message.type === 'leave') {
    // Remove the user from presences
    state.remotePresences.delete(message.peerId);
    notifySubscribers();
    return;
  }

  if (message.type === 'presence') {
    // Update or add the user's presence
    const presence: PresenceState = {
      peerId: message.peerId,
      userId: message.userId,
      userName: message.userName,
      userColor: message.userColor,
      filePath: state.currentFilePath!,
      cursor: message.cursor,
      selection: message.selection,
      lastSeen: Date.now(),
    };

    state.remotePresences.set(message.peerId, presence);
    notifySubscribers();
  }
}

function scheduleBroadcast(): void {
  const now = Date.now();
  const timeSinceLastBroadcast = now - state.lastBroadcastTime;

  // If enough time has passed, broadcast immediately
  if (timeSinceLastBroadcast >= state.config.broadcastThrottleMs) {
    broadcastPresence();
    return;
  }

  // Otherwise, schedule a broadcast if one isn't already pending
  if (!state.pendingBroadcast) {
    const delay = state.config.broadcastThrottleMs - timeSinceLastBroadcast;
    state.pendingBroadcast = setTimeout(() => {
      state.pendingBroadcast = null;
      broadcastPresence();
    }, delay);
  }
}

function broadcastPresence(): void {
  if (!state.currentHandle || !state.identity) {
    return;
  }

  // Convert the raw editor offsets we've been accumulating into Automerge
  // cursors, anchored to the current doc's `['text']` sequence. `doc()`
  // throws on deleted/unavailable handles; a throw here during a 50 ms
  // throttled tick should be a silent skip, not a crash.
  let cursor: string | null = null;
  let selection: { start: string; end: string } | null = null;
  try {
    const doc = state.currentHandle.doc();
    if (doc === undefined) return;
    if (state.localCursor !== null) {
      cursor = A.getCursor(doc, ['text'], state.localCursor);
    }
    if (state.localSelection !== null) {
      selection = {
        start: A.getCursor(doc, ['text'], state.localSelection.start),
        end: A.getCursor(doc, ['text'], state.localSelection.end),
      };
    }
  } catch {
    return;
  }

  const message: PresenceMessage = {
    type: 'presence',
    peerId: state.peerId,
    userId: state.identity.userId,
    userName: state.identity.userName,
    userColor: state.identity.userColor,
    cursor,
    selection,
  };

  state.currentHandle.broadcast(message);
  state.lastBroadcastTime = Date.now();
}

function broadcastLeave(): void {
  if (!state.currentHandle) {
    return;
  }

  const message: PresenceLeaveMessage = {
    type: 'leave',
    peerId: state.peerId,
  };

  state.currentHandle.broadcast(message);
}

function cleanupStalePresences(): void {
  const now = Date.now();
  let changed = false;

  for (const [peerId, presence] of state.remotePresences) {
    if (now - presence.lastSeen > state.config.staleThresholdMs) {
      state.remotePresences.delete(peerId);
      changed = true;
    }
  }

  if (changed) {
    notifySubscribers();
  }
}

function notifySubscribers(): void {
  // Data changed — invalidate the memoized `getRemotePresences` array even
  // when the visibility gate below defers the subscriber callbacks.
  presencesVersion++;
  // Visibility gate: while the tab is hidden, flag a pending notify and
  // coalesce to a single callback fire on visibilitychange → visible (or
  // window focus). Data stays fresh in `remotePresences` — only the
  // subscriber invocation is deferred, which is what drives the Monaco
  // decoration recompute in `usePresence`.
  if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
    state.pendingNotify = true;
    return;
  }
  doNotifySubscribers();
}

function doNotifySubscribers(): void {
  const presences = getRemotePresences();
  for (const callback of state.subscribers) {
    callback(presences);
  }
}

function flushPendingNotify(): void {
  if (!state.pendingNotify) return;
  state.pendingNotify = false;
  doNotifySubscribers();
}

function attachVisibilityListeners(): void {
  if (typeof document === 'undefined') return;

  // Re-attach cleanly even if initPresence is called twice (tests do this).
  detachVisibilityListeners();

  state.visibilityHandler = () => {
    if (document.visibilityState === 'visible') {
      flushPendingNotify();
    }
  };
  state.focusHandler = () => {
    flushPendingNotify();
  };
  document.addEventListener('visibilitychange', state.visibilityHandler);
  window.addEventListener('focus', state.focusHandler);
}

function detachVisibilityListeners(): void {
  if (typeof document === 'undefined') return;
  if (state.visibilityHandler) {
    document.removeEventListener('visibilitychange', state.visibilityHandler);
    state.visibilityHandler = null;
  }
  if (state.focusHandler) {
    window.removeEventListener('focus', state.focusHandler);
    state.focusHandler = null;
  }
}

// ============================================================================
// Testing Utilities
// ============================================================================

/**
 * Reset the presence service state for testing.
 *
 * This function resets all module-level state to initial values,
 * ensuring test isolation. Call this in beforeEach() to prevent
 * state leakage between tests.
 *
 * @internal For testing only - not part of the public API
 */
export function _resetForTesting(): void {
  // Clean up any active subscriptions
  cleanupPresence();

  // Reset state to initial values
  state.peerId = crypto.randomUUID();
  state.identity = null;
  state.currentFilePath = null;
  state.currentHandle = null;
  discardNotices.bind(null);
  state.remotePresences = new Map();
  state.localCursor = null;
  state.localSelection = null;
  state.lastBroadcastTime = 0;
  state.pendingBroadcast = null;
  state.cleanupInterval = null;
  state.heartbeatInterval = null;
  state.subscribers = new Set();
  state.movedSubscribers = new Set();
  state.messageHandler = null;
  state.visibilityHandler = null;
  state.focusHandler = null;
  state.pendingNotify = false;
  state.config = { ...DEFAULT_CONFIG };
  presencesVersion = 0;
  presencesCache = { version: -1, presences: [] };
}

/**
 * Get the internal state for test assertions.
 *
 * @internal For testing only - not part of the public API
 */
export function _getStateForTesting(): Readonly<PresenceServiceState> {
  return state;
}
