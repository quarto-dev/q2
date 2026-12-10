import type { Diagnostic } from '../pandoc/downloadController';
import type { ImportDiagnostic } from '../pandoc/importService';

export type ListedDiagnostic = Diagnostic | ImportDiagnostic;

export function diagText(diagnostic: ListedDiagnostic): { code?: string; title: string; detail?: string } {
  if (diagnostic.origin === 'host') return { code: diagnostic.code, title: diagnostic.message };
  if (diagnostic.origin === 'typst') {
    return {
      title: diagnostic.message,
      detail: diagnostic.range ? `${diagnostic.path} ${diagnostic.range}` : diagnostic.path,
    };
  }
  return { code: diagnostic.code, title: diagnostic.title, detail: diagnostic.problem };
}

export function diagExtras(diagnostic: ListedDiagnostic): { hints: string[]; details: string[] } {
  if (diagnostic.origin === 'host' || diagnostic.origin === 'typst') return { hints: [], details: [] };
  const hints = Array.isArray(diagnostic.hints)
    ? diagnostic.hints.filter((hint): hint is string => typeof hint === 'string')
    : [];
  const raw: unknown = diagnostic.details;
  const details = Array.isArray(raw)
    ? raw.flatMap((entry: unknown) => {
        const content = (entry as { content?: unknown } | null)?.content;
        return typeof content === 'string' && content !== '' ? [content] : [];
      })
    : [];
  return { hints, details };
}

export function warningsCopyText(warnings: ListedDiagnostic[]): string {
  return warnings.map((diagnostic) => {
    const text = diagText(diagnostic);
    const extras = diagExtras(diagnostic);
    const head = `${text.code ? `[${text.code}] ` : ''}${text.title}${text.detail ? `: ${text.detail}` : ''}`;
    return [head, ...extras.hints.map((hint) => `  ${hint}`), ...extras.details].join('\n');
  }).join('\n');
}
