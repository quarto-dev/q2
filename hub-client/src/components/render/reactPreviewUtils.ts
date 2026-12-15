/**
 * P3.2: Referentially stable empty object returned by the nestedEditBuffers
 * memo when unlockNestingCursor is off (or inputs are unavailable). A module-
 * level constant avoids creating a new object on every render, which would
 * churn the iframe's UPDATE_AST effect even when nothing has changed.
 */
export const EMPTY_NESTED_BUFFERS: Record<string, string> = {};

/**
 * P3.2: Pure gating helper for the nested-edit-buffer table.
 *
 * Returns EMPTY_NESTED_BUFFERS (referentially stable) when:
 *   - `unlock` is false (flag is off — the WASM pass must not run), OR
 *   - `content` is absent/empty, OR
 *   - `ast` is absent/empty.
 *
 * The `regen` callback is required — pass `regenerateNestedBuffers` at
 * production call sites; pass a `vi.fn()` in tests. This avoids a
 * problematic default-parameter reference to the import (which breaks when
 * other test files mock @quarto/preview-runtime without the export).
 *
 * Exported so unit tests can call it directly, giving a genuine
 * fail-on-revert: removing `!unlock` from the guard causes the "flag off"
 * assertion to call regen and turn RED.
 */
export function computeNestedEditBuffers(
  unlock: boolean,
  content: string | undefined,
  ast: string | null | undefined,
  regen: (c: string, a: string) => Record<string, string>,
): Record<string, string> {
  if (!unlock || !content || !ast) {
    return EMPTY_NESTED_BUFFERS;
  }
  try {
    return regen(content, ast);
  } catch {
    return EMPTY_NESTED_BUFFERS;
  }
}

// Exported for unit test. SPURIOUS = the edit round-tripped to identical QMD.
export function classifyCommitOutcome(
  newQmd: string,
  renderedContent: string,
): 'change' | 'spurious' {
  return newQmd === renderedContent ? 'spurious' : 'change';
}
