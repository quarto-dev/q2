import type { ReactNode } from 'react';
import { sections } from '../strings';
import { ProjectSidebar, ProjectSidebarSection } from '../embed/ProjectSidebar';

export type SectionId = 'files' | 'outline' | 'project' | 'status' | 'settings' | 'about';

interface Section {
  id: SectionId;
  label: string;
  defaultExpanded?: boolean;
}

const SECTIONS: Section[] = [
  { id: 'files', label: sections.files, defaultExpanded: true },
  { id: 'outline', label: sections.outline, defaultExpanded: true },
  { id: 'project', label: sections.project },
  { id: 'status', label: sections.status },
  { id: 'settings', label: sections.settings },
  { id: 'about', label: sections.about },
];

export interface SidebarTabsProps {
  children: (sectionId: SectionId) => ReactNode;
  headerExtras?: (sectionId: SectionId) => ReactNode;
  disabled?: boolean;
}

export default function SidebarTabs({ children, headerExtras, disabled }: SidebarTabsProps) {
  return (
    <ProjectSidebar disabled={disabled}>
      {SECTIONS.map((section) => (
        <ProjectSidebarSection
          key={section.id}
          id={section.id}
          title={section.label}
          defaultExpanded={section.defaultExpanded}
          headerActions={headerExtras?.(section.id)}
        >
          {children(section.id)}
        </ProjectSidebarSection>
      ))}
    </ProjectSidebar>
  );
}
