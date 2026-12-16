import { useContext } from 'react';
import type {
    BlockNode,
    CustomBlockNode,
    InlineNode,
    NodeArgs,
    ParaBlock,
} from '../../framework';
import { Node } from '../../framework';
import { PreviewContext } from '../PreviewContext';
import { PROOF } from '../quartoClasses';
import { makeSlotSetter } from '../utils';

/**
 * Proof — q2-preview port of `render_proof` in
 * `crates/quarto-core/src/transforms/crossref_render.rs`, which follows
 * Q1's `customnodes/proof.lua`. One component serves proofs, remarks and
 * solutions (`plain_data.type`).
 *
 * Output structure:
 * ```
 * <div [id] class="... proof [remark|solution]">
 *   <p><span class="proof-title"><em>{kind}[ {n}]</em>[ ({title})]. </span>{first paragraph}</p>
 *   {remaining content blocks}
 * </div>
 * ```
 *
 * If the body does not start with a non-empty paragraph, the label gets a
 * `<p>` of its own.
 *
 * `plain_data` (writer: `transforms/proof.rs` `convert_div`; keys mirrored
 * from `crates/quarto-pandoc-types/resources/custom-node-schema.json`):
 *   - `kind`: the label word. The HTML renderer uses the localized
 *     `environment-<type>-title` term instead; the preview has no language
 *     terms yet (bd-hamxar01), and `kind` is the same in English.
 *   - `type`: `"proof"`, `"remark"` or `"solution"`.
 *   - `ref_type`, `identifier`, `order`: only on a `rem-`/`sol-` block;
 *     `order.order` is the number.
 *
 * Identifier rule mirrors Theorem / FloatRefTarget — empty
 * `node.attr[0]` produces no `id` attribute on the wrapper.
 */

export const PROOF_PLAIN_DATA_KEYS = ['kind', 'type', 'ref_type', 'identifier', 'order'] as const;

export const Proof = ({ node, onNavigateToDocument, setLocalAst }: NodeArgs<CustomBlockNode>) => {
    const ctx = useContext(PreviewContext);
    const poolId = (node as any).s as string | number | undefined;
    const resolved = ctx?.resolveSource ? ctx.resolveSource(node) : null;
    const isEditable = resolved != null && resolved.reachabilityClass !== 'Opaque' && poolId !== undefined;
    const affordanceAttr = isEditable ? { 'data-block-pool-id': poolId, tabIndex: -1 } : {};

    const titleSlot = node.slots.title;
    const titleInlines: InlineNode[] | undefined =
        titleSlot && titleSlot.kind === 'inlines' && titleSlot.value.length > 0
            ? titleSlot.value
            : undefined;

    const plain = (node.plain_data ?? {}) as Record<string, unknown>;
    const proofType = (plain.type as string | undefined) ?? PROOF;
    const kind = (plain.kind as string | undefined) ?? 'Proof';
    const number = (plain.order as { order?: number } | undefined)?.order;

    // The author's classes, then `proof`, then the type (Q1's order).
    const classList = node.attr[1].filter((c) => c !== PROOF && c !== proofType);
    classList.push(PROOF);
    if (proofType !== PROOF) classList.push(proofType);

    const id = node.attr[0];

    const setSlot = makeSlotSetter(node, setLocalAst);

    const contentSlot = node.slots.content;
    const blocks: BlockNode[] =
        contentSlot && contentSlot.kind === 'blocks' ? contentSlot.value : [];
    const firstIsPara =
        blocks.length > 0 && blocks[0].t === 'Para' && (blocks[0] as ParaBlock).c.length > 0;
    const firstParaInlines: InlineNode[] = firstIsPara
        ? (blocks[0] as ParaBlock).c
        : [];
    const remaining: BlockNode[] = firstIsPara ? blocks.slice(1) : blocks;

    const replaceContentBlocks = (newBlocks: BlockNode[]) =>
        setSlot('content')({ kind: 'blocks', value: newBlocks });

    const setFirstParaInline = (i: number) => (newInline: BlockNode | InlineNode) => {
        const nextInlines = firstParaInlines.slice();
        nextInlines[i] = newInline as InlineNode;
        const para: ParaBlock = { t: 'Para', c: nextInlines };
        const nextBlocks = blocks.slice();
        nextBlocks[0] = para;
        replaceContentBlocks(nextBlocks);
    };

    const setRemainingBlock = (i: number) => (newBlock: BlockNode | InlineNode) => {
        const nextBlocks = blocks.slice();
        const targetIdx = firstIsPara ? i + 1 : i;
        nextBlocks[targetIdx] = newBlock as BlockNode;
        replaceContentBlocks(nextBlocks);
    };

    const setTitleInline = (i: number) => (newInline: BlockNode | InlineNode) => {
        if (!titleInlines) return;
        const next = titleInlines.slice();
        next[i] = newInline as InlineNode;
        setSlot('title')({ kind: 'inlines', value: next });
    };

    const label = (
        <span className="proof-title">
            <em>{number !== undefined ? `${kind} ${number}` : kind}</em>
            {titleInlines && (
                <>
                    {' ('}
                    {titleInlines.map((inl, i) => (
                        <Node
                            key={i}
                            node={inl}
                            onNavigateToDocument={onNavigateToDocument}
                            setLocalAst={setTitleInline(i)}
                        />
                    ))}
                    {')'}
                </>
            )}
            {'. '}
        </span>
    );

    return (
        <div className={classList.join(' ')} id={id || undefined} {...affordanceAttr}>
            <p>
                {label}
                {firstParaInlines.map((inl, i) => (
                    <Node
                        key={i}
                        node={inl}
                        onNavigateToDocument={onNavigateToDocument}
                        setLocalAst={setFirstParaInline(i)}
                    />
                ))}
            </p>
            {remaining.map((b, i) => (
                <Node
                    key={i}
                    node={b}
                    onNavigateToDocument={onNavigateToDocument}
                    setLocalAst={setRemainingBlock(i)}
                />
            ))}
        </div>
    );
};
