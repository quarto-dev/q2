/**
 * AstDiffBar — experimental strip above the document editor for the AST-diff
 * prototype.
 *
 * "Snapshot" parses the current text and keeps its AST. After some edits,
 * "Compare" parses again, diffs the two ASTs, turns the diff into an AST
 * carrying editorial marks (`markDiff`) and writes that to qmd. While a
 * result is showing, Editor feeds that qmd to the regular preview pane in
 * place of the document (the way replay mode shows historical content), and
 * AstDiffPanel shows its source over the editor.
 *
 * The snapshot lives in component state only: it is lost on reload and when
 * the file changes (Editor keys this component by file path).
 */

import { useEffect, useRef, useState } from 'react';
import { astToQmdLenient, parseQmdContentSync } from '@quarto/preview-runtime';
import { describeOp, markDiff, type MarkedDiff } from '@quarto/preview-renderer/astdiff';
import './AstDiffBar.css';

type Ast = MarkedDiff['ast'];

export interface AstDiffResult {
  /** The marked document as qmd (`[++ …]`, `[-- …]`, `::: ++`, …). */
  qmd: string;
  /** The edit script, one line per op. */
  ops: string[];
  counts: MarkedDiff['counts'];
  /** Deleted nodes that could not be shown. */
  dropped: number;
}

interface Snapshot {
  ast: Ast;
  takenAt: Date;
}

interface AstDiffBarProps {
  /** Current editor text. */
  content: string;
  wasmReady: boolean;
  disabled?: boolean;
  /** Whether the compare panel is open. */
  showing: boolean;
  onResult: (result: AstDiffResult | null) => void;
}

function parseAst(content: string): Ast {
  const response = parseQmdContentSync(content);
  if (response.success !== true || typeof response.ast !== 'string') {
    throw new Error(response.error ?? 'The document could not be parsed.');
  }
  return JSON.parse(response.ast) as Ast;
}

function compare(before: Ast, content: string): AstDiffResult {
  const marked = markDiff(before, parseAst(content));
  return {
    qmd: astToQmdLenient(JSON.stringify(marked.ast)),
    ops: marked.ops.map(describeOp),
    counts: marked.counts,
    dropped: marked.dropped,
  };
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export default function AstDiffBar({ content, wasmReady, disabled, showing, onResult }: AstDiffBarProps) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Close the panel when the bar goes away (file switch, setting turned off).
  const onResultRef = useRef(onResult);
  onResultRef.current = onResult;
  useEffect(() => () => onResultRef.current(null), []);

  const unavailable = disabled === true || wasmReady === false;

  const takeSnapshot = () => {
    try {
      setSnapshot({ ast: parseAst(content), takenAt: new Date() });
      setError(null);
      onResult(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const runCompare = () => {
    if (snapshot === null) return;
    try {
      onResult(compare(snapshot.ast, content));
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
      onResult(null);
    }
  };

  const clear = () => {
    setSnapshot(null);
    setError(null);
    onResult(null);
  };

  let status: string;
  if (error !== null) status = error;
  else if (snapshot === null) status = 'No snapshot yet';
  else status = `Snapshot from ${snapshot.takenAt.toLocaleTimeString()} · ${snapshot.ast.blocks.length} blocks`;

  return (
    <div className="ast-diff-bar">
      <span className="ast-diff-bar-label">AST diff</span>
      <button type="button" className="ast-diff-btn" disabled={unavailable} onClick={takeSnapshot}>
        {snapshot === null ? 'Snapshot' : 'Retake snapshot'}
      </button>
      {showing ? (
        <button type="button" className="ast-diff-btn active" onClick={() => onResult(null)}>
          Close diff
        </button>
      ) : (
        <button
          type="button"
          className="ast-diff-btn primary"
          disabled={unavailable || snapshot === null}
          onClick={runCompare}
        >
          Compare
        </button>
      )}
      {snapshot !== null && (
        <button type="button" className="ast-diff-btn" onClick={clear}>
          Clear
        </button>
      )}
      <span className={`ast-diff-bar-status${error !== null ? ' error' : ''}`} title={status}>
        {status}
      </span>
    </div>
  );
}
