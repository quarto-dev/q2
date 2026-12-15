import { strToU8, unzipSync, zipSync } from 'fflate';
import { exportProjectAsZip } from '@quarto/preview-runtime';
import type { ImportOutcome } from '../pandoc/importService';

export function createImportRescueZip(
  outcome: Extract<ImportOutcome, { ok: true }>,
  qmdPath: string,
  exportCurrentProject: () => Uint8Array = exportProjectAsZip,
): Uint8Array {
  const files = unzipSync(exportCurrentProject());
  files[qmdPath] = strToU8(outcome.qmd);
  for (const media of outcome.media) files[media.projectPath] = new Uint8Array(media.bytes);
  return zipSync(files, { level: 6 });
}
