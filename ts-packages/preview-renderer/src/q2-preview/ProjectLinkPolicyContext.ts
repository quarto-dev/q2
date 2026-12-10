import { createContext } from 'react';

export interface ProjectLinkPolicy {
    currentFilePath?: string;
    projectFilePaths?: readonly string[];
    allowCreateDocument: boolean;
}

export const ProjectLinkPolicyContext = createContext<ProjectLinkPolicy>({
    allowCreateDocument: true,
});

export const ProjectLinkPolicyProvider = ProjectLinkPolicyContext.Provider;
