/** The event menu of the model (the same menu as GS-18c) and which events are enabled in a state. */
import { canStep, type ModelEvent, type ModelState } from './state.js';

export type { ModelEvent } from './state.js';

const PER_FILE = [
  'collab', 'diskEdit', 'unreadable', 'absent', 'return', 'restore',
  'bufOpen', 'bufType', 'bufSave', 'bufClose', 'revert', 'overwrite',
  'peerRegister', 'peerRelabel', 'peerHold',
] as const;
const GLOBAL = ['commit', 'switch', 'stash', 'stashPop', 'resetHard', 'kill', 'restart', 'settle'] as const;

/**
 * Every event of the menu. `absent` is also the sparse-checkout case (a file outside the sparse set is absent), and
 * `return` its return; `peerRegister` on a path whose subject entry is detached with `doc: null` is "the registry
 * gains the key".
 */
export function menu(files: number): ModelEvent[] {
  const out: ModelEvent[] = [];
  for (let f = 0; f < files; f++) for (const t of PER_FILE) out.push({ t, f } as ModelEvent);
  for (const t of GLOBAL) out.push({ t } as ModelEvent);
  return out;
}

export function enabled(s: ModelState): ModelEvent[] {
  return menu(s.files.length).filter((e) => canStep(s, e));
}
