import type { ReactNode } from 'react';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { projectParts } from '../strings';
import { useProjectFiles } from './ProjectProvider';
import './ProjectPart.css';

export type ProjectPartState = 'connecting' | 'error' | 'empty';

export function PartPlaceholder({ part, state }: { part: string; state: ProjectPartState }) {
  const label = state === 'empty'
    ? projectParts.empty(part)
    : state === 'error'
      ? projectParts.unavailable(part)
      : projectParts.loading(part);
  return (
    <div
      className="qh-scope project-part-placeholder"
      aria-label={label}
      role={state === 'connecting' ? 'status' : undefined}
      data-state={state}
    >
      {label}
    </div>
  );
}

export function ProjectPart({ part, children }: { part: string; children: ReactNode }) {
  const { project, error } = useProjectFiles();
  if (project === null) {
    return <PartPlaceholder part={part} state={error != null ? 'error' : 'connecting'} />;
  }
  return <div className="qh-scope project-part"><ErrorBoundary>{children}</ErrorBoundary></div>;
}
