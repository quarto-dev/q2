import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

/**
 * Make a (possibly reused) run root start clean (plan 3.3 of the demo bundle epic).
 *
 * The bundle gives each story a stable root, `<bundle>/state/<preset>`, so that the R and Python packages in `rv/library`
 * and the journal's `.venv` are not downloaded on every run. Two things must not survive from the last run:
 * - the hub data directories, because the data directory keys the project id (G19), and
 * - `logs/events.jsonl`, because `Demo.record` appends and plan 4.1 reads "no `invariant` lines" from it.
 * Everything else under the root is left alone.
 */
export function resetRunState(root: string): void {
  for (const dir of ['data', 'data-hub', 'data-guest']) rmSync(path.join(root, dir), { recursive: true, force: true });
  mkdirSync(path.join(root, 'data'), { recursive: true });
  mkdirSync(path.join(root, 'logs'), { recursive: true });
  writeFileSync(path.join(root, 'logs', 'events.jsonl'), '');
}
