/**
 * The emil.js deck preview (`format: emiljs`, pseudo-format `q2-emiljs`):
 * `EmilDeck` mounts emil.js's React renderer (the vendored browser build,
 * `@quarto/emiljs-browser`) on the Markdown the preview pipeline left in
 * the AST's metadata.
 */

import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, it, expect, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import { emilSlideLines } from '../framework';
import { AssetManifestContext } from './AssetManifestContext';
import {
    EmilDeck,
    emilPreviewFromMeta,
    resolveDeckAssets,
} from './EmilDeck';

const metaString = (c: string) => ({ t: 'MetaString', c });
const metaMap = (c: Record<string, unknown>) => ({ t: 'MetaMap', c });

const MARKDOWN = `---
title: T
theme: dark
---

## One

First _paragraph_.

![A picture](pic.png)

***

## Two

- a
- b
`;

describe('the vendored emil.js browser build', () => {
    it('matches its checksum', () => {
        const vendor = path.resolve(__dirname, '../../../emiljs-browser/vendor');
        const bytes = readFileSync(path.join(vendor, 'emiljs-browser.mjs'));
        const recorded = readFileSync(path.join(vendor, 'emiljs-browser.mjs.sha256'), 'utf8').trim();
        expect(createHash('sha256').update(bytes).digest('hex')).toBe(recorded);
    });
});

describe('emilPreviewFromMeta', () => {
    it('reads the deck the pipeline left in the metadata', () => {
        const meta = {
            title: metaString('T'),
            'emiljs-preview': metaMap({
                markdown: metaString(MARKDOWN),
                sidecar: metaString('{"segments":[]}'),
                'theme-css': metaString('.slide{}'),
            }),
        };
        expect(emilPreviewFromMeta(meta)).toEqual({
            markdown: MARKDOWN,
            sidecar: '{"segments":[]}',
            themeCss: '.slide{}',
        });
    });

    it('is null for any other document', () => {
        expect(emilPreviewFromMeta({ title: metaString('T') })).toBeNull();
        expect(emilPreviewFromMeta(undefined)).toBeNull();
        expect(emilPreviewFromMeta({ 'emiljs-preview': metaMap({}) })).toBeNull();
    });
});

describe('emilSlideLines', () => {
    const meta = (lines: unknown) => ({
        'emiljs-preview': metaMap({ markdown: metaString(MARKDOWN), 'slide-lines': lines }),
    });

    it('reads where each slide starts in the document', () => {
        expect(emilSlideLines(meta(metaString('5,5,12,30')))).toEqual([5, 5, 12, 30]);
    });

    it('is null when there are none', () => {
        expect(emilSlideLines(meta(undefined))).toBeNull();
        expect(emilSlideLines(meta(metaString('')))).toBeNull();
        expect(emilSlideLines(meta(metaString('1,x')))).toBeNull();
        expect(emilSlideLines({})).toBeNull();
    });
});

describe('resolveDeckAssets', () => {
    it('points media at the manifest and can be applied again', () => {
        const root = document.createElement('div');
        root.innerHTML = '<img src="pic.png"><img src="https://example.com/x.png"><img src="other.png">';
        resolveDeckAssets(root, { 'pic.png': 'blob:one' });
        const [pic, remote, other] = Array.from(root.querySelectorAll('img'));
        expect(pic.getAttribute('src')).toBe('blob:one');
        expect(remote.getAttribute('src')).toBe('https://example.com/x.png');
        expect(other.getAttribute('src')).toBe('other.png');
        // A new manifest: the author's path is remembered.
        resolveDeckAssets(root, { 'pic.png': 'blob:two', 'other.png': 'blob:three' });
        expect(pic.getAttribute('src')).toBe('blob:two');
        expect(other.getAttribute('src')).toBe('blob:three');
    });
});

describe('EmilDeck', () => {
    it('draws the deck with emil.js', async () => {
        const { container } = render(
            <AssetManifestContext.Provider value={{ 'pic.png': 'blob:pic' }}>
                <EmilDeck preview={{ markdown: MARKDOWN, themeCss: '.slide h2 { outline-color: rgb(4, 5, 6); }' }} />
            </AssetManifestContext.Provider>,
        );
        await act(async () => {});
        // emil.js's contract DOM: one container, one section per slide.
        const deck = container.querySelector('.emiljs');
        expect(deck).not.toBeNull();
        const slides = deck!.querySelectorAll('section');
        expect(slides.length).toBe(2);
        expect(slides[0].querySelector('h2')?.textContent).toBe('One');
        expect(slides[0].querySelector('em')?.textContent).toBe('paragraph');
        expect(slides[1].querySelectorAll('li').length).toBe(2);
        // The picture comes from the project's files.
        expect(slides[0].querySelector('img')?.getAttribute('src')).toBe('blob:pic');
        // emil.js's layer, then the document's own theme.
        const emil = document.getElementById('emiljs-theme-css');
        const own = document.getElementById('quarto-emiljs-theme-css');
        expect(emil).not.toBeNull();
        expect(own?.textContent).toContain('rgb(4, 5, 6)');
        expect(emil!.compareDocumentPosition(own!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    });

    it('lets the host drive and follow the slide position', async () => {
        let goTo: ((index: number) => void) | null = null;
        const onSlideChange = vi.fn();
        const { container, unmount } = render(
            <EmilDeck
                preview={{ markdown: MARKDOWN }}
                registerSlideNavigator={(nav) => {
                    goTo = nav;
                }}
                onSlideChange={onSlideChange}
            />,
        );
        await act(async () => {});
        expect(goTo).not.toBeNull();
        expect(onSlideChange).not.toHaveBeenCalled();
        await act(async () => goTo!(1));
        expect(onSlideChange).toHaveBeenLastCalledWith(1);
        const current = container.querySelector('.emiljs section[data-emiljs-current]');
        expect(current?.querySelector('h2')?.textContent).toBe('Two');
        unmount();
        expect(goTo).toBeNull();
    });

    it('re-seeds when the document changes', async () => {
        const { container, rerender } = render(<EmilDeck preview={{ markdown: MARKDOWN }} />);
        await act(async () => {});
        rerender(<EmilDeck preview={{ markdown: MARKDOWN.replace('## Two', '## Second') }} />);
        await act(async () => {});
        const titles = Array.from(container.querySelectorAll('.emiljs section h2')).map((h) => h.textContent);
        expect(titles).toEqual(['One', 'Second']);
    });
});
