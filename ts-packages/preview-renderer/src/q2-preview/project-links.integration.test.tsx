import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render } from '@testing-library/react';
import { PreviewRoot } from './PreviewRoot';
import type { PreviewRootProps } from './PreviewRoot';

function link(id: string, text: string, href: string, kvs: Array<[string, string]> = []) {
    return {
        t: 'Link',
        c: [[id, [], kvs], [{ t: 'Str', c: text }], [href, '']],
    };
}

const AST_JSON = JSON.stringify({
    'pandoc-api-version': [1, 23, 0],
    meta: {},
    blocks: [{
        t: 'Para',
        c: [
            link('missing-source', 'Missing source', 'missing.qmd#lost', [['role', 'link'], ['tabindex', '0']]),
            { t: 'Space' },
            link('missing-artifact', 'Missing artifact', '/.quarto/project-artifacts/missing.html#lost'),
            { t: 'Space' },
            link('existing-source', 'Existing source', 'about.qmd#intro'),
            { t: 'Space' },
            link('existing-artifact', 'Existing artifact', '/.quarto/project-artifacts/about.html#intro'),
            { t: 'Space' },
            link('external', 'External', 'https://example.com/missing.qmd'),
        ],
        s: 0,
    }],
    astContext: { p: [{ t: 0, r: [0, 100], d: 0 }] },
});

function mountPreviewRoot(allowCreateDocument: boolean) {
    const onNavigateToDocument = vi.fn();
    const props: PreviewRootProps = {
        astJson: AST_JSON,
        untransformedAstJson: AST_JSON,
        renderedContent: 'links\n',
        currentFilePath: 'index.qmd',
        assetManifest: {},
        projectFilePaths: ['index.qmd', 'about.qmd'],
        allowCreateDocument,
        setAst: () => {},
        onNavigateToDocument,
    };
    return { ...render(<PreviewRoot {...props} />), onNavigateToDocument };
}

describe('React AST unresolved project links', () => {
    it('renders unresolved links as text while preserving existing and external links', () => {
        const open = vi.spyOn(window, 'open').mockImplementation(() => null);
        const { container, onNavigateToDocument } = mountPreviewRoot(false);

        for (const id of ['missing-source', 'missing-artifact']) {
            const unresolved = container.querySelector(`#${id}`)!;
            expect(unresolved.tagName).toBe('SPAN');
            expect(unresolved.getAttribute('href')).toBeNull();
            expect(unresolved.getAttribute('role')).toBeNull();
            expect(unresolved.getAttribute('tabindex')).toBeNull();
            expect(unresolved.closest('a')).toBeNull();
            fireEvent.click(unresolved);
        }
        expect(onNavigateToDocument).not.toHaveBeenCalled();

        const existingSource = container.querySelector('#existing-source')!;
        expect(existingSource.tagName).toBe('A');
        expect(existingSource.getAttribute('href')).toBe('about.qmd#intro');
        fireEvent.click(existingSource);
        expect(onNavigateToDocument).toHaveBeenCalledWith('/about.qmd', 'intro');

        const existingArtifact = container.querySelector('#existing-artifact')!;
        expect(existingArtifact.tagName).toBe('A');
        expect(existingArtifact.getAttribute('href')).toBe('/.quarto/project-artifacts/about.html#intro');
        fireEvent.click(existingArtifact);
        expect(onNavigateToDocument).toHaveBeenCalledWith('about.qmd', 'intro');

        const external = container.querySelector('#external')!;
        expect(external.tagName).toBe('A');
        expect(external.getAttribute('href')).toBe('https://example.com/missing.qmd');
        fireEvent.click(external);
        expect(open).toHaveBeenCalledWith('https://example.com/missing.qmd', '_blank', 'noopener,noreferrer');
        open.mockRestore();
    });

    it('keeps unresolved links navigable when creation is available', () => {
        const { container, onNavigateToDocument } = mountPreviewRoot(true);

        for (const id of ['missing-source', 'missing-artifact']) {
            const unresolved = container.querySelector(`#${id}`)!;
            expect(unresolved.tagName).toBe('A');
            expect(unresolved.getAttribute('href')).not.toBeNull();
            fireEvent.click(unresolved);
        }
        expect(onNavigateToDocument).toHaveBeenCalledWith('/missing.qmd', 'lost');
        expect(onNavigateToDocument).toHaveBeenCalledWith('missing.qmd', 'lost');
    });
});
