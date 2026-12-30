/**
 * The live preview of `format: emiljs` (pseudo-format `q2-emiljs`).
 *
 * The preview pipeline lowers the document to emil.js's Markdown dialect,
 * exactly as `q2 render` does, and leaves it in the AST's metadata under
 * `emiljs-preview` (`EmiljsPreviewStage`, crates/quarto-core/src/emiljs/
 * stage.rs). This component hands that Markdown to emil.js's own React
 * renderer. Nothing of the AST's blocks is drawn here: the deck on screen is
 * emil.js's reading of the same text a render would give to emil.js's build.
 *
 * Plan: claude-notes/plans/2026-12-29-emiljs-format.md, Phase 5.
 */

import { useContext, useEffect, useLayoutEffect, useRef } from 'react';
import { Deck, serialize, useEmilDeck } from '@quarto/emiljs-browser';
import type { EmilDeckModel } from '@quarto/emiljs-browser';
import { emilPreviewEntries, extractMetaString } from '../framework';
import { AssetManifestContext } from './AssetManifestContext';
import { lookupAssetUrl } from './utils';

/** What the preview pipeline ships for a deck. */
export interface EmilPreview {
    /** The deck, in emil.js's Markdown dialect. */
    markdown: string;
    /**
     * The deck's source map, as JSON: where each range of `markdown` came
     * from in the document. Absent when the deck was not written from one
     * file. The preview does not read it; the host gives it to the reverse
     * pass with an edited deck.
     */
    sidecar?: string;
    /** CSS of the deck's own theme files, which emil.js cannot read here. */
    themeCss?: string;
}

/** Read the deck out of a preview AST's metadata; `null` when there is none. */
export function emilPreviewFromMeta(meta: unknown): EmilPreview | null {
    const entries = emilPreviewEntries(meta);
    const markdown = extractMetaString(entries?.markdown);
    if (!entries || markdown === undefined) return null;
    return {
        markdown,
        sidecar: extractMetaString(entries.sidecar),
        themeCss: extractMetaString(entries['theme-css']),
    };
}

const THEME_STYLE_ID = 'quarto-emiljs-theme-css';
/** emil.js's own style element, which the document's theme must follow. */
const EMIL_STYLE_ID = 'emiljs-theme-css';
const ASSET_ATTR = 'data-quarto-asset';

/**
 * Point the deck's media at the project's files. emil.js writes the paths
 * the author wrote (`pic.png`); in the preview those bytes are behind the
 * blob URLs of the asset manifest. The author's path is kept on the element
 * so that a later manifest (a file re-uploaded) can be applied again.
 */
export function resolveDeckAssets(root: ParentNode, manifest: Record<string, string>): void {
    for (const el of root.querySelectorAll('img[src], video[src], audio[src], source[src]')) {
        const written = el.getAttribute(ASSET_ATTR) ?? el.getAttribute('src') ?? '';
        const resolved = lookupAssetUrl(manifest, written);
        if (resolved !== written) {
            el.setAttribute(ASSET_ATTR, written);
        }
        if (el.getAttribute('src') !== resolved) {
            el.setAttribute('src', resolved);
        }
    }
}

/** Inside `<Deck>`: keeps the deck's media resolved as emil.js redraws. */
function DeckAssets() {
    const { rootEl } = useEmilDeck();
    const manifest = useContext(AssetManifestContext);
    useLayoutEffect(() => {
        if (!rootEl) return;
        resolveDeckAssets(rootEl, manifest);
        if (typeof MutationObserver === 'undefined') return;
        const observer = new MutationObserver(() => resolveDeckAssets(rootEl, manifest));
        observer.observe(rootEl, { childList: true, subtree: true });
        return () => observer.disconnect();
    }, [rootEl, manifest]);
    return null;
}

/**
 * Inside `<Deck>`: the slide-navigation bridge the reveal preview has too
 * (`RevealNavSync`). The host moves the deck with the registered `goTo`
 * (cursor to slide) and hears of in-deck navigation through `onSlideChange`.
 */
function DeckNavSync(props: {
    registerSlideNavigator?: (nav: ((index: number) => void) | null) => void;
    onSlideChange?: (slideIndex: number) => void;
}) {
    const { index, go } = useEmilDeck();
    const { registerSlideNavigator, onSlideChange } = props;
    const state = useRef({ index, go });
    state.current = { index, go };
    useEffect(() => {
        if (!registerSlideNavigator) return;
        registerSlideNavigator((target) => {
            // An echo of the deck's own position must not move it.
            if (state.current.index !== target) state.current.go(target);
        });
        return () => registerSlideNavigator(null);
    }, [registerSlideNavigator]);
    const reported = useRef<number | null>(null);
    useEffect(() => {
        // Not on mount: the host already knows where a new deck starts.
        if (reported.current !== null && reported.current !== index) {
            onSlideChange?.(index);
        }
        reported.current = index;
    }, [index, onSlideChange]);
    return null;
}

export interface EmilDeckProps {
    preview: EmilPreview;
    registerSlideNavigator?: (nav: ((index: number) => void) | null) => void;
    onSlideChange?: (slideIndex: number) => void;
    /**
     * Called with the deck's Markdown after an edit made in the deck (the
     * canvas editor). The host maps it back to the document with the
     * sidecar. Absent: the deck is read-only.
     */
    onMarkdownChange?: (markdown: string) => void;
}

export function EmilDeck(props: EmilDeckProps) {
    const { preview, onMarkdownChange } = props;

    // The document's own theme CSS, after emil.js's layer so that it wins,
    // as it does in a rendered deck. emil.js adds its style element in an
    // effect of `<Deck>`, a child of this component, so it is there by the
    // time this effect runs.
    useEffect(() => {
        const css = preview.themeCss;
        if (!css) return;
        const style = document.createElement('style');
        style.id = THEME_STYLE_ID;
        style.textContent = css;
        const emil = document.getElementById(EMIL_STYLE_ID);
        if (emil?.parentNode) {
            emil.parentNode.insertBefore(style, emil.nextSibling);
        } else {
            document.head.appendChild(style);
        }
        return () => style.remove();
    }, [preview.themeCss]);

    const onChange = onMarkdownChange
        ? (deck: EmilDeckModel) => onMarkdownChange(serialize(deck))
        : undefined;

    return (
        <div className="quarto-emiljs-preview" data-testid="emiljs-preview">
            <Deck source={preview.markdown} mode="deck" onChange={onChange}>
                <DeckAssets />
                <DeckNavSync
                    registerSlideNavigator={props.registerSlideNavigator}
                    onSlideChange={props.onSlideChange}
                />
            </Deck>
        </div>
    );
}
