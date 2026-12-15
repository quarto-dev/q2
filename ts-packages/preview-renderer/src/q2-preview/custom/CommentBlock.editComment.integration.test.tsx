/**
 * GH #1561 — edit the text of an existing comment from its bubble.
 *
 *  - Every expanded comment row (block and span comments) has an edit
 *    button, unless the bubble is display-only.
 *  - The editor opens holding the comment's text (`LineBreak` → new line).
 *  - Enter commits the block with that same `[>> …]` span rewritten in
 *    place; the other comments and the block's text are unchanged.
 *  - The edited text follows the new-comment rules (line breaks, headings).
 *  - Escape, unchanged text and whitespace-only text commit nothing.
 */

// @vitest-environment jsdom

import { describe, it, expect, afterEach, vi } from 'vitest';
import { render, cleanup, fireEvent } from '@testing-library/react';
import React from 'react';
import { Ast } from '../../framework';
import { previewRegistry } from '../registry';
import { PreviewContext } from '../PreviewContext';
import type { PreviewContextValue } from '../PreviewContext';
import type { ResolvedSource } from '../sourceIndex';

afterEach(() => {
    cleanup();
    document.body.innerHTML = '';
    vi.restoreAllMocks();
});

// --- AST builders -----------------------------------------------------------

type Pool = { t: 0; r: [number, number]; d: number }[];

const S = (c: string) => ({ t: 'Str', c });
const SP = { t: 'Space' };
const LB = { t: 'LineBreak' };
const comment = (...inlines: unknown[]) => ({
    t: 'Span',
    c: [['', ['quarto-edit-comment'], []], inlines],
});
const spanned = (...inl: unknown[]) => ({ t: 'Span', s: 'auto', c: [['', [], []], inl] });

/** Give every node that has `s: 'auto'` its own pool entry. */
function withPool(blocks: any[]): { blocks: any[]; pool: Pool } {
    const pool: Pool = [];
    const walk = (x: any): any => {
        if (Array.isArray(x)) return x.map(walk);
        if (x && typeof x === 'object') {
            const out: any = {};
            for (const [k, v] of Object.entries(x)) out[k] = walk(v);
            if (out.s === 'auto') {
                out.s = pool.length;
                pool.push({ t: 0, r: [pool.length * 100, pool.length * 100 + 99], d: 0 });
            }
            return out;
        }
        return x;
    };
    return { blocks: walk(blocks), pool };
}

function mount(rawBlocks: any[], extra: Partial<PreviewContextValue> = {}) {
    const { blocks, pool } = withPool(rawBlocks);
    const commitSubtreeEdit = vi.fn();
    const resolveSource = (node: any): ResolvedSource | null => {
        if (typeof node?.s !== 'number') return null;
        return {
            sourceNode: node,
            reachabilityClass: 'TopLevel',
            sourceEntry: pool[node.s],
            sourcePool: pool,
        } as ResolvedSource;
    };
    const ctx = {
        currentFilePath: '/project/test.qmd',
        commentsMode: 'show',
        sourceIndex: new Map(),
        pool,
        resolveSource,
        commitSubtreeEdit,
        ...extra,
    } as PreviewContextValue;
    const astJson = JSON.stringify({
        'pandoc-api-version': [1, 23, 0],
        meta: {},
        blocks,
        astContext: { p: pool },
    });
    render(
        <PreviewContext.Provider value={ctx}>
            <Ast
                astJson={astJson}
                currentFilePath="/project/test.qmd"
                onNavigateToDocument={() => {}}
                setAst={() => {}}
                registry={previewRegistry}
            />
        </PreviewContext.Provider>,
    );
    return { commitSubtreeEdit, blocks };
}

// --- DOM helpers ------------------------------------------------------------

const bubbles = () => [...document.body.querySelectorAll<HTMLElement>('.q2-comment-bubble')];
const editButtons = () => [...document.body.querySelectorAll<HTMLElement>('button[title="Edit comment"]')];
const editor = () => document.body.querySelector<HTMLTextAreaElement>('textarea.q2-comment-edit-input');

/** Expand the (only) bubble, then open the editor on its index-th comment. */
function openEditor(index: number) {
    const b = bubbles();
    expect(b).toHaveLength(1);
    fireEvent.click(b[0]);
    fireEvent.click(editButtons()[index]);
    expect(editor()).not.toBeNull();
    return editor()!;
}

const type = (ta: HTMLTextAreaElement, value: string) => fireEvent.change(ta, { target: { value } });

/** Strip source ids so committed nodes compare against the builders. */
const noS = (x: unknown) => JSON.parse(JSON.stringify(x, (k, v) => (k === 's' ? undefined : v)));

// --- Tests ------------------------------------------------------------------

describe('editing a block comment (GH #1561)', () => {
    it('E1: each expanded comment row has an edit button', () => {
        mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one')), comment(S('two'))] }]);
        fireEvent.click(bubbles()[0]);
        expect(editButtons()).toHaveLength(2);
    });

    it('E2: the editor opens with the comment text, line breaks as new lines', () => {
        mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('a'), SP, S('b'), LB, S('c'))] }]);
        expect(openEditor(0).value).toBe('a b\nc');
        // The add-comment input is closed while editing.
        expect(document.body.querySelector('textarea.q2-comment-input:not(.q2-comment-edit-input)')).toBeNull();
    });

    it('E3: Enter rewrites that comment in place and leaves the rest of the block alone', () => {
        const { commitSubtreeEdit, blocks } = mount([
            { t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one')), SP, S('more'), comment(S('two'))] },
        ]);
        const ta = openEditor(0);
        type(ta, 'fixed\nlines');
        expect(fireEvent.keyDown(ta, { key: 'Enter' })).toBe(false);
        expect(commitSubtreeEdit).toHaveBeenCalledTimes(1);
        const [dest, block, options] = commitSubtreeEdit.mock.calls[0];
        expect(dest).toBe(JSON.stringify({ t: 0, r: [0, 99], d: 0 }));
        expect(options).toEqual({ scope: 'comment' });
        expect(noS(block)).toEqual({
            t: 'Para',
            c: [S('Text.'), comment(S('fixed'), LB, S('lines')), SP, S('more'), comment(S('two'))],
        });
        // The rendered source node itself is not mutated.
        expect(noS(blocks[0].c[1])).toEqual(comment(S('one')));
        // The editor closes on save.
        expect(editor()).toBeNull();
    });

    it('E4: Shift+Enter starts a new line instead of saving', () => {
        const { commitSubtreeEdit } = mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one'))] }]);
        const ta = openEditor(0);
        expect(fireEvent.keyDown(ta, { key: 'Enter', shiftKey: true })).toBe(true);
        expect(commitSubtreeEdit).not.toHaveBeenCalled();
    });

    it('E5: Escape cancels without committing and shows the comment again', () => {
        const { commitSubtreeEdit } = mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one'))] }]);
        const ta = openEditor(0);
        type(ta, 'changed');
        fireEvent.keyDown(ta, { key: 'Escape' });
        expect(commitSubtreeEdit).not.toHaveBeenCalled();
        expect(editor()).toBeNull();
        expect(bubbles()[0].textContent).toContain('one');
    });

    it('E6: unchanged text closes the editor without committing', () => {
        const { commitSubtreeEdit } = mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one'))] }]);
        const ta = openEditor(0);
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(commitSubtreeEdit).not.toHaveBeenCalled();
        expect(editor()).toBeNull();
    });

    it('E7: whitespace-only text commits nothing', () => {
        const { commitSubtreeEdit } = mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one'))] }]);
        const ta = openEditor(0);
        type(ta, ' \n ');
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(commitSubtreeEdit).not.toHaveBeenCalled();
    });

    it('E8: in a heading, new lines become spaces', () => {
        const { commitSubtreeEdit } = mount([
            { t: 'Header', s: 'auto', c: [1, ['h', [], []], [S('Title'), comment(S('one'))]] },
        ]);
        const ta = openEditor(0);
        expect(fireEvent.keyDown(ta, { key: 'Enter', shiftKey: true })).toBe(false);
        type(ta, 'a\nb');
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(noS(commitSubtreeEdit.mock.calls[0][1])).toEqual({
            t: 'Header',
            c: [1, ['h', [], []], [S('Title'), comment(S('a'), SP, S('b'))]],
        });
    });

    it('E9: a comment on a code block is edited inside its container', () => {
        const code = { t: 'CodeBlock', c: [['', [], []], 'x = 1'] };
        const { commitSubtreeEdit } = mount([
            {
                t: 'Div',
                s: 'auto',
                c: [['', ['quarto-edit-comment-container'], []], [code, { t: 'Para', c: [comment(S('one')), comment(S('two'))] }]],
            },
        ]);
        const ta = openEditor(1);
        type(ta, 'new');
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(noS(commitSubtreeEdit.mock.calls[0][1])).toEqual({
            t: 'Div',
            c: [['', ['quarto-edit-comment-container'], []], [code, { t: 'Para', c: [comment(S('one')), comment(S('new'))] }]],
        });
    });

    it('E10: a display-only bubble has no edit button', () => {
        mount([{ t: 'Para', s: 'auto', c: [S('Text.'), comment(S('one'))] }], { commentingDisabled: true });
        fireEvent.click(bubbles()[0]);
        expect(editButtons()).toHaveLength(0);
    });
});

describe('editing a span comment (GH #1561)', () => {
    it('E11: Enter rewrites the comment inside its span', () => {
        const { commitSubtreeEdit } = mount([
            {
                t: 'Para',
                s: 'auto',
                c: [S('Before'), SP, spanned(S('range'), comment(S('one')), comment(S('two'))), SP, S('after')],
            },
        ]);
        const ta = openEditor(1);
        expect(ta.value).toBe('two');
        type(ta, 'x\ny');
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(noS(commitSubtreeEdit.mock.calls[0][1])).toEqual({
            t: 'Para',
            c: [
                S('Before'),
                SP,
                { t: 'Span', c: [['', [], []], [S('range'), comment(S('one')), comment(S('x'), LB, S('y'))]] },
                SP,
                S('after'),
            ],
        });
    });

    it('E12: in a heading, new lines become spaces', () => {
        const { commitSubtreeEdit } = mount([
            { t: 'Header', s: 'auto', c: [1, ['h', [], []], [S('T'), SP, spanned(S('range'), comment(S('one')))]] },
        ]);
        const ta = openEditor(0);
        type(ta, 'a\nb');
        fireEvent.keyDown(ta, { key: 'Enter' });
        expect(noS(commitSubtreeEdit.mock.calls[0][1])).toEqual({
            t: 'Header',
            c: [1, ['h', [], []], [S('T'), SP, { t: 'Span', c: [['', [], []], [S('range'), comment(S('a'), SP, S('b'))]] }]],
        });
    });
});
