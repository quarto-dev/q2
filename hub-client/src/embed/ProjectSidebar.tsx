import { useId, useState } from 'react';
import type { ReactNode } from 'react';
import '../components/SidebarTabs.css';

export interface ProjectSidebarProps {
  children: ReactNode;
  disabled?: boolean;
}

export interface ProjectSidebarSectionProps {
  id: string;
  title: string;
  children: ReactNode;
  defaultExpanded?: boolean;
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  headerActions?: ReactNode;
}

export function ProjectSidebar({ children, disabled = false }: ProjectSidebarProps) {
  return (
    <div
      className={`qh-scope sidebar-sections${disabled ? ' sidebar-sections--disabled' : ''}`}
      inert={disabled}
      aria-disabled={disabled || undefined}
    >
      {children}
    </div>
  );
}

export function ProjectSidebarSection({
  id,
  title,
  children,
  defaultExpanded = false,
  expanded,
  onExpandedChange,
  headerActions,
}: ProjectSidebarSectionProps) {
  const instanceId = useId();
  const [uncontrolledExpanded, setUncontrolledExpanded] = useState(defaultExpanded);
  const isExpanded = expanded ?? uncontrolledExpanded;
  const headerId = `sidebar-section-header-${instanceId}`;
  const contentId = `sidebar-section-content-${instanceId}`;

  const toggle = () => {
    const next = !isExpanded;
    if (expanded === undefined) setUncontrolledExpanded(next);
    onExpandedChange?.(next);
  };

  return (
    <div
      className={`sidebar-section ${isExpanded ? 'expanded' : 'collapsed'}`}
      data-section-id={id}
    >
      <div className="sidebar-section-header-row">
        <button
          id={headerId}
          className="section-header"
          onClick={toggle}
          aria-expanded={isExpanded}
          aria-controls={contentId}
        >
          <span className="section-chevron" aria-hidden="true">{isExpanded ? '▼' : '▶'}</span>
          <span className="section-label qh-truncate">{title}</span>
        </button>
        {headerActions}
      </div>
      {isExpanded && (
        <div
          className="section-content"
          role="region"
          id={contentId}
          aria-labelledby={headerId}
        >
          {children}
        </div>
      )}
    </div>
  );
}
