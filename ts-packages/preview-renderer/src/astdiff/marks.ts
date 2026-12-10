/**
 * Diff → AST: turn an edit script into a document that *shows* the diff with
 * qmd editorial marks.
 *
 * `markDiff(before, after)` returns the "after" document with:
 *  - inserted nodes wrapped in an insert mark   (`[++ …]` / `::: ++`),
 *  - deleted nodes put back where they were, wrapped in a delete mark
 *    (`[-- …]` / `::: --`),
 *  - changed text shown as a delete + insert pair,
 *  - nodes that changed without gaining or losing content (attributes,
 *    properties, a new or removed container such as emphasis or a heading
 *    level) wrapped in a highlight mark (`[!! …]` / `::: !!`).
 *
 * The marks are ordinary `Span` / `Div` nodes carrying the reader's
 * editorial-mark class first, so the qmd writer emits the decorated syntax.
 *
 * Prototype limits: splitting or merging nodes (a paragraph break added or
 * removed) is not marked, and neither is a metadata change — the differ does
 * not cover metadata.
 */

import type { PandocAST } from '../framework/types';
import { applyOp } from './apply';
import { diffBlocks } from './diff';
import type { Op, Path, Step } from './ops';
import { describe, type Elem, type SlotAccess } from './view';

export type MarkKind = 'insert' | 'delete' | 'highlight';

const MARK_CLASS: Record<MarkKind, string> = {
    insert: 'quarto-insert',
    delete: 'quarto-delete',
    highlight: 'quarto-highlight',
};

export interface MarkedDiff {
    /** The "after" document with editorial marks showing the diff. */
    ast: PandocAST;
    /** The edit script the marks were derived from. */
    ops: Op[];
    /** How many marks of each kind were written. */
    counts: Record<MarkKind, number>;
    /** Deleted nodes that could not be put back (their surroundings are gone too). */
    dropped: number;
}

/** A deleted (or superseded) node, with where it sat when it was removed. */
interface Ghost {
    node: unknown;
    elem: Elem;
    next: unknown | null;
    prev: unknown | null;
    parent: unknown;
    parentElem: Elem;
    slot: string;
}

interface State {
    inserted: Set<unknown>;
    changed: Set<unknown>;
    ghosts: Ghost[];
    ghostNodes: Set<unknown>;
    /** `Str` nodes whose text changed, with the text they started with. */
    oldText: Map<unknown, string>;
    counts: Record<MarkKind, number>;
}

interface Located {
    list: unknown[];
    index: number;
    elem: Elem;
    parent: unknown;
    parentElem: Elem;
    slot: string;
}

/** The child list a path's last step indexes into, in the tree as it is now. */
function locate(root: PandocAST, path: Path): Located {
    if (path.length === 0) throw new Error('astdiff: op path must not be empty');
    let parent: unknown = root;
    let parentElem: Elem = 'block';
    let list: unknown[] = root.blocks as unknown[];
    let elem: Elem = 'block';
    for (let k = 0; k < path.length; k++) {
        const step = path[k];
        if (k > 0) {
            const slot: SlotAccess | undefined = describe(parent, parentElem).slots.find((s) => s.name === step.slot);
            if (slot === undefined) throw new Error(`astdiff: no slot "${step.slot}" while marking`);
            list = slot.read();
            elem = slot.elem;
        }
        if (k === path.length - 1) break;
        parent = list[step.index];
        parentElem = elem;
    }
    const last = path[path.length - 1];
    return { list, index: last.index, elem, parent, parentElem, slot: last.slot };
}

/** The nodes a wrapper holds at `via` + `slot` (see the `wrap` / `unwrap` ops). */
function innerChildren(node: unknown, elem: Elem, via: Step[], slotName: string): unknown[] {
    let value = node;
    let desc = describe(value, elem);
    for (const step of via) {
        const slot = desc.slots.find((s) => s.name === step.slot);
        if (slot === undefined) return [];
        value = slot.read()[step.index];
        desc = describe(value, slot.elem);
    }
    return desc.slots.find((s) => s.name === slotName)?.read() ?? [];
}

function isStr(node: unknown): node is { t: 'Str'; c: string } {
    return node !== null && typeof node === 'object' && (node as { t?: unknown }).t === 'Str';
}

/** Apply `ops` to `root` in place, recording what each one did to which node. */
function replay(root: PandocAST, ops: Op[], st: State): void {
    for (const op of ops) {
        switch (op.op) {
            case 'insert':
                st.inserted.add(op.node);
                break;
            case 'delete': {
                const at = locate(root, op.path);
                st.ghosts.push({
                    node: at.list[at.index],
                    elem: at.elem,
                    next: at.list[at.index + 1] ?? null,
                    prev: at.list[at.index - 1] ?? null,
                    parent: at.parent,
                    parentElem: at.parentElem,
                    slot: at.slot,
                });
                break;
            }
            case 'change_text': {
                const at = locate(root, op.path);
                const node = at.list[at.index];
                if (isStr(node)) {
                    if (st.oldText.has(node) === false) st.oldText.set(node, op.old);
                } else {
                    // Code, math, raw: show the old version deleted, the new one inserted.
                    st.ghosts.push({
                        node: structuredClone(node),
                        elem: at.elem,
                        next: node,
                        prev: at.list[at.index - 1] ?? null,
                        parent: at.parent,
                        parentElem: at.parentElem,
                        slot: at.slot,
                    });
                    st.inserted.add(node);
                }
                break;
            }
            case 'change_attr':
            case 'change_property': {
                const at = locate(root, op.path);
                st.changed.add(at.list[at.index]);
                break;
            }
            case 'wrap':
                st.changed.add(op.wrapper);
                break;
            case 'unwrap': {
                const at = locate(root, op.path);
                for (const child of innerChildren(at.list[at.index], at.elem, op.via, op.slot)) st.changed.add(child);
                break;
            }
            case 'split':
            case 'merge':
                break;
        }
        applyOp(root, op);
    }
}

// --- putting deleted nodes back ----------------------------------------------

interface Home {
    list: unknown[];
    /** The node owning `list` when it is a list's item array (for `itemAttr`). */
    owner: unknown;
}

function indexTree(root: PandocAST): { homes: Map<unknown, Home>; present: Set<unknown> } {
    const homes = new Map<unknown, Home>();
    const present = new Set<unknown>([root]);
    const visit = (node: unknown, elem: Elem) => {
        present.add(node);
        for (const slot of describe(node, elem).slots) {
            const list = slot.read();
            // Absent slots and fixed single children hand out a fresh array
            // each time: nothing can be spliced into those.
            const live = slot.read() === list;
            for (const child of list) {
                if (live) homes.set(child, { list, owner: node });
                visit(child, slot.elem);
            }
        }
    };
    for (const block of root.blocks) {
        homes.set(block, { list: root.blocks as unknown[], owner: root });
        visit(block, 'block');
    }
    return { homes, present };
}

function spliceInto(home: Home, index: number, node: unknown, elem: Elem): void {
    home.list.splice(index, 0, node);
    // `itemAttr` is indexed in parallel with a list's items.
    const owner = home.owner as { itemAttr?: unknown } | null;
    if (elem === 'list_item' && owner !== null && typeof owner === 'object' && Array.isArray(owner.itemAttr)) {
        owner.itemAttr.splice(index, 0, null);
    }
}

/**
 * Put every ghost back next to the sibling it was removed from. Ghosts are
 * placed last-deleted first, so a run of deleted siblings chains back in
 * order (each one's `next` is either still in the tree or already placed).
 */
function placeGhosts(root: PandocAST, st: State): number {
    const { homes, present } = indexTree(root);
    let dropped = 0;
    for (let k = st.ghosts.length - 1; k >= 0; k--) {
        const g = st.ghosts[k];
        const nextHome = g.next === null ? undefined : homes.get(g.next);
        const prevHome = g.prev === null ? undefined : homes.get(g.prev);
        let home: Home | undefined;
        let index = 0;
        if (nextHome !== undefined) {
            home = nextHome;
            index = nextHome.list.indexOf(g.next);
        } else if (prevHome !== undefined) {
            home = prevHome;
            index = prevHome.list.indexOf(g.prev) + 1;
        } else if (g.parent === root) {
            home = { list: root.blocks as unknown[], owner: root };
            index = home.list.length;
        } else if (present.has(g.parent)) {
            const slot = describe(g.parent, g.parentElem).slots.find((s) => s.name === g.slot);
            if (slot !== undefined) {
                const list = slot.write();
                if (slot.write() === list) {
                    home = { list, owner: g.parent };
                    index = list.length;
                }
            }
        }
        if (home === undefined || index < 0) {
            dropped++;
            continue;
        }
        spliceInto(home, index, g.node, g.elem);
        homes.set(g.node, home);
        st.ghostNodes.add(g.node);
    }
    return dropped;
}

// --- writing the marks -------------------------------------------------------

function wrapper(kind: MarkKind, elem: 'inline' | 'block', nodes: unknown[], st: State): unknown {
    st.counts[kind]++;
    return { t: elem === 'inline' ? 'Span' : 'Div', c: [['', [MARK_CLASS[kind]], []], nodes] };
}

function isMarkable(elem: Elem): elem is 'inline' | 'block' {
    return elem === 'inline' || elem === 'block';
}

/**
 * Mark a node that cannot be wrapped itself (a list item, a table row, …) by
 * wrapping the inline / block lists inside it.
 */
function markInside(node: unknown, elem: Elem, kind: MarkKind, st: State): void {
    for (const slot of describe(node, elem).slots) {
        const list = slot.read();
        const childElem = slot.elem;
        if (isMarkable(childElem)) {
            if (list.length > 0) list.splice(0, list.length, wrapper(kind, childElem, list.slice(), st));
        } else {
            for (const child of list) markInside(child, childElem, kind, st);
        }
    }
}

/**
 * A changed word as inlines. A small edit inside a word keeps the unchanged
 * head and tail outside the marks (`hello[++s]`); otherwise the whole word
 * is replaced (`[--Friday][++Monday]`).
 */
function textEdit(oldText: string, newText: string, st: State): unknown[] {
    const a = Array.from(oldText);
    const b = Array.from(newText);
    const shorter = Math.min(a.length, b.length);
    let head = 0;
    while (head < shorter && a[head] === b[head]) head++;
    let tail = 0;
    while (tail < shorter - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
    if ((head + tail) * 2 < shorter) {
        head = 0;
        tail = 0;
    }
    const str = (chars: string[]) => ({ t: 'Str', c: chars.join('') });
    const out: unknown[] = [];
    if (head > 0) out.push(str(a.slice(0, head)));
    const removed = a.slice(head, a.length - tail);
    const added = b.slice(head, b.length - tail);
    if (removed.length > 0) out.push(wrapper('delete', 'inline', [str(removed)], st));
    if (added.length > 0) out.push(wrapper('insert', 'inline', [str(added)], st));
    if (tail > 0) out.push(str(b.slice(b.length - tail)));
    return out;
}

function kindOf(node: unknown, inHighlight: boolean, st: State): MarkKind | null {
    if (st.ghostNodes.has(node)) return 'delete';
    if (st.inserted.has(node)) return 'insert';
    if (st.changed.has(node) && inHighlight === false) return 'highlight';
    return null;
}

function markNode(node: unknown, elem: Elem, inHighlight: boolean, st: State): void {
    for (const slot of describe(node, elem).slots) markChildren(slot.read(), slot.elem, inHighlight, st);
}

/** Rewrite `list` in place, wrapping runs of same-kind siblings in one mark. */
function markChildren(list: unknown[], elem: Elem, inHighlight: boolean, st: State): void {
    if (isMarkable(elem) === false) {
        for (const node of list) {
            const kind = kindOf(node, inHighlight, st);
            if (kind === 'insert' || kind === 'delete') markInside(node, elem, kind, st);
            else markNode(node, elem, inHighlight, st);
        }
        return;
    }
    const out: unknown[] = [];
    let run: { kind: MarkKind; nodes: unknown[] } | null = null;
    const flush = () => {
        if (run !== null) out.push(wrapper(run.kind, elem, run.nodes, st));
        run = null;
    };
    for (const node of list) {
        const kind = kindOf(node, inHighlight, st);
        // Inserted and deleted subtrees are marked whole; anything else may
        // hold further changes.
        if (kind === null || kind === 'highlight') markNode(node, elem, inHighlight || kind === 'highlight', st);
        if (kind === null) {
            flush();
            const old = st.oldText.get(node);
            if (old !== undefined && isStr(node)) out.push(...textEdit(old, node.c, st));
            else out.push(node);
            continue;
        }
        if (run === null || run.kind !== kind) {
            flush();
            run = { kind, nodes: [] };
        }
        run.nodes.push(node);
    }
    flush();
    list.splice(0, list.length, ...out);
}

// --- provenance --------------------------------------------------------------

/**
 * Drop the writer's source annotations from a block tree. The marked tree
 * mixes nodes from two parses with synthesized ones, so no single source-info
 * pool describes it; the lenient JSON reader fills in what is missing.
 */
function stripAnnotations(value: unknown): void {
    if (Array.isArray(value)) {
        for (const item of value) stripAnnotations(item);
        return;
    }
    if (value === null || typeof value !== 'object') return;
    const obj = value as Record<string, unknown>;
    for (const key of Object.keys(obj)) {
        if (key === 's' || key === 'a' || key === 'l' || /[a-z]S$/.test(key)) {
            delete obj[key];
        } else if (key !== 'plain_data') {
            stripAnnotations(obj[key]);
        }
    }
}

// --- entry points ------------------------------------------------------------

/**
 * Diff → AST. `ops` must be an edit script from `before` to some later
 * document (as `diffBlocks` produces). Neither argument is modified.
 * Document-level fields (`meta`, …) are `before`'s; see `markDiff` for the
 * usual pairing with the "after" document.
 */
export function opsToMarkedAst(before: PandocAST, ops: Op[]): MarkedDiff {
    const root = structuredClone(before);
    const script = structuredClone(ops);
    const st: State = {
        inserted: new Set(),
        changed: new Set(),
        ghosts: [],
        ghostNodes: new Set(),
        oldText: new Map(),
        counts: { insert: 0, delete: 0, highlight: 0 },
    };
    replay(root, script, st);
    const dropped = placeGhosts(root, st);
    markChildren(root.blocks as unknown[], 'block', false, st);
    stripAnnotations(root.blocks);
    return { ast: root, ops, counts: st.counts, dropped };
}

/**
 * Diff two documents and return the "after" document with the differences
 * written as editorial marks. Neither argument is modified.
 */
export function markDiff(before: PandocAST, after: PandocAST): MarkedDiff {
    // The differ's payloads are live "after" nodes and applying them moves
    // them into the "before" tree, so both sides are private copies.
    const a = structuredClone(before);
    const b = structuredClone(after);
    const ops = diffBlocks(a.blocks as unknown[], b.blocks as unknown[]);
    const marked = opsToMarkedAst(a, ops);
    // Everything outside `blocks` comes from the "after" document, whose
    // source-info pool its metadata refers to.
    const out = marked.ast as unknown as Record<string, unknown>;
    const fresh = b as unknown as Record<string, unknown>;
    for (const key of Object.keys(out)) if (key !== 'blocks' && !(key in fresh)) delete out[key];
    for (const key of Object.keys(fresh)) if (key !== 'blocks') out[key] = fresh[key];
    return marked;
}
