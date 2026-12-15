import { normalizePath, resolveRelativePath } from './vfsPaths';

const ARTIFACT_ROOT = '/.quarto/project-artifacts/';
const RENDERABLE_EXTS = ['.qmd', '.md'] as const;

export interface ProjectLinkTarget {
    path: string;
    anchor: string | null;
    exists: boolean;
}

export function resolveProjectLink(
    href: string,
    currentFilePath: string,
    projectFilePaths?: readonly string[],
): ProjectLinkTarget | null {
    if (href.startsWith('http://') || href.startsWith('https://') || href.startsWith('#')) {
        return null;
    }

    const parsed = parseLink(href);
    let path: string | null = null;
    if (href.startsWith(ARTIFACT_ROOT)) {
        const stripped = href.slice(ARTIFACT_ROOT.length);
        const artifact = parseLink(stripped);
        if (artifact.path === null || artifact.path === '') {
            path = pickSourceCandidate('index', projectFilePaths);
        } else if (artifact.path.endsWith('.html')) {
            path = pickSourceCandidate(artifact.path.slice(0, -'.html'.length), projectFilePaths);
        }
    } else if (parsed.path && RENDERABLE_EXTS.some((ext) => parsed.path!.endsWith(ext))) {
        path = resolveRelativePath(currentFilePath, parsed.path);
    }

    if (!path) return null;
    return {
        path,
        anchor: parsed.anchor,
        exists: projectFilePaths?.some((candidate) => samePath(candidate, path)) ?? false,
    };
}

export function isUnresolvedProjectLink(
    href: string,
    currentFilePath: string,
    projectFilePaths?: readonly string[],
): boolean {
    const target = resolveProjectLink(href, currentFilePath, projectFilePaths);
    return target !== null && !target.exists;
}

function pickSourceCandidate(base: string, projectFilePaths?: readonly string[]): string {
    for (const ext of RENDERABLE_EXTS) {
        const candidate = base + ext;
        if (projectFilePaths?.some((path) => samePath(path, candidate))) return candidate;
    }
    return base + '.qmd';
}

function samePath(a: string, b: string): boolean {
    return normalizePath(a) === normalizePath(b);
}

function parseLink(href: string): { path: string | null; anchor: string | null } {
    const hashIndex = href.indexOf('#');
    if (hashIndex === -1) return { path: href, anchor: null };
    return {
        path: hashIndex === 0 ? null : href.slice(0, hashIndex),
        anchor: href.slice(hashIndex + 1) || null,
    };
}
