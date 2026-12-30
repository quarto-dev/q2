/**
 * An edit made in an emil.js deck, end to end against the real wasm: the
 * preview render writes the deck's Markdown and its source map, the edit
 * changes the Markdown, and `emiljs_reverse` answers with the document's new
 * text.
 *
 * Run with: npm run test:wasm
 */
import { describe, it, expect, beforeAll, beforeEach } from 'vitest';
import { readFile } from 'fs/promises';
import { dirname, join } from 'path';
import { fileURLToPath } from 'url';
import { resolveEmilDeckEdit, type EmiljsReverseResult } from '@quarto/preview-runtime';

interface WasmModule {
  default: (input?: BufferSource) => Promise<void>;
  vfs_add_file: (path: string, content: string) => string;
  vfs_clear: () => string;
  render_page_for_preview: (path: string) => Promise<string>;
  emiljs_reverse: (qmd: string, sidecar: string, oldMd: string, newMd: string) => string;
}

let wasm: WasmModule;

beforeAll(async () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const bytes = await readFile(join(here, '../../../wasm-quarto-hub-client', 'wasm_quarto_hub_client_bg.wasm'));
  wasm = (await import('wasm-quarto-hub-client')) as unknown as WasmModule;
  await wasm.default(bytes);
});

beforeEach(() => {
  wasm.vfs_clear();
});

// "café" and "🙂" come before the edits: offsets are UTF-16 units in the
// browser and bytes in Rust, and they differ from here on.
const QMD = `---
title: Morning
format: emiljs
---

## Café 🙂

Turn off the alarm.

- coffee
- toast

## Out

Text^[A note.] here.
`;

interface MetaString {
  t: string;
  c: string;
}

async function renderDeck(qmd: string): Promise<{ markdown: string; sidecar: string }> {
  wasm.vfs_add_file('/project/deck.qmd', qmd);
  const response = JSON.parse(await wasm.render_page_for_preview('/project/deck.qmd')) as {
    success: boolean;
    ast_json?: string;
    error?: string;
  };
  expect(response.error).toBeUndefined();
  expect(response.success).toBe(true);
  const ast = JSON.parse(response.ast_json!) as { meta: Record<string, { c: Record<string, MetaString> }> };
  const preview = ast.meta['emiljs-preview'].c;
  return { markdown: preview.markdown.c, sidecar: preview.sidecar.c };
}

const reverse = (qmd: string, sidecar: string, oldMd: string, newMd: string) =>
  JSON.parse(wasm.emiljs_reverse(qmd, sidecar, oldMd, newMd)) as EmiljsReverseResult;

function applyUtf16(text: string, edits: { start: number; end: number; text: string }[]): string {
  let out = text;
  for (const edit of [...edits].sort((a, b) => b.start - a.start)) {
    out = out.slice(0, edit.start) + edit.text + out.slice(edit.end);
  }
  return out;
}

describe('an emil.js deck edit against the real wasm', () => {
  it('changes only the edited text of the document', async () => {
    const { markdown, sidecar } = await renderDeck(QMD);
    expect(markdown).toContain('Turn off the alarm.');
    const edited = markdown.replace('Turn off the alarm.', 'Turn off the alarm. Twice.');

    const result = reverse(QMD, sidecar, markdown, edited);
    if (!result.success) throw new Error(result.error);
    expect(result.qmd).toBe(QMD.replace('Turn off the alarm.', 'Turn off the alarm. Twice.'));
    // The edits are in UTF-16 units: applied by a JavaScript editor, they
    // give the same text.
    expect(applyUtf16(QMD, result.edits)).toBe(result.qmd);
    expect(result.edits).toHaveLength(1);

    // The edited document renders to the edited deck.
    const again = await renderDeck(result.qmd);
    expect(again.markdown).toBe(edited);
  });

  it('wraps a block that was moved on the slide', async () => {
    const { markdown, sidecar } = await renderDeck(QMD);
    const edited = markdown.replace('- coffee\n- toast', '::: {left=10 top=40 width=60}\n- coffee\n- toast\n:::');
    expect(edited).not.toBe(markdown);
    const outcome = resolveEmilDeckEdit({
      edit: { sidecar, oldMarkdown: markdown, newMarkdown: edited },
      liveContent: QMD,
      renderedContent: QMD,
      lastWrite: null,
      reverse,
    });
    // The new fence lines stand apart from the list, as blocks do in qmd.
    expect(outcome).toEqual({
      kind: 'write',
      qmd: QMD.replace('- coffee\n- toast', '::: {left=10 top=40 width=60}\n\n- coffee\n- toast\n\n:::'),
    });
    // The document written renders to the deck the person left.
    const again = await renderDeck(outcome.kind === 'write' ? outcome.qmd : '');
    expect(again.markdown).toBe(edited);
  });

  it('refuses an edit to text Quarto rewrote, with the reason', async () => {
    const { markdown, sidecar } = await renderDeck(QMD);
    expect(markdown).toContain('Text here.');
    const outcome = resolveEmilDeckEdit({
      edit: { sidecar, oldMarkdown: markdown, newMarkdown: markdown.replace('Text here.', 'Changed here.') },
      liveContent: QMD,
      renderedContent: QMD,
      lastWrite: null,
      reverse,
    });
    expect(outcome.kind).toBe('refuse');
    expect(outcome.kind === 'refuse' && outcome.message).toMatch(/rewrote this block.*Change it in the document/);
  });
});
