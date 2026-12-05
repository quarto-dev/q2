/**
 * AstDiffPanel — the AST-diff prototype's source view, laid over the editor
 * while a comparison is showing.
 *
 * The rendered diff is in the regular preview pane (Editor feeds it the
 * marked qmd); this panel shows that qmd and the raw edit script.
 */

import { useState } from 'react';
import type { AstDiffResult } from './AstDiffBar';

type View = 'qmd' | 'ops';

const VIEWS: { id: View; label: string }[] = [
  { id: 'qmd', label: 'QMD' },
  { id: 'ops', label: 'Edit script' },
];

interface AstDiffPanelProps {
  result: AstDiffResult;
  onClose: () => void;
}

export default function AstDiffPanel({ result, onClose }: AstDiffPanelProps) {
  const [view, setView] = useState<View>('qmd');
  const { counts } = result;
  const unchanged = result.ops.length === 0;

  return (
    <div className="ast-diff-panel">
      <div className="ast-diff-panel-header">
        <div className="ast-diff-tabs" role="tablist">
          {VIEWS.map((v) => (
            <button
              key={v.id}
              type="button"
              role="tab"
              aria-selected={view === v.id}
              className={`ast-diff-tab${view === v.id ? ' active' : ''}`}
              onClick={() => setView(v.id)}
            >
              {v.label}
            </button>
          ))}
        </div>
        <span className="ast-diff-summary">
          {unchanged
            ? 'No changes since the snapshot'
            : `${counts.insert} inserted · ${counts.delete} deleted · ${counts.highlight} changed · ${result.ops.length} ops`}
          {result.dropped > 0 ? ` · ${result.dropped} deletions not shown` : ''}
          {' · rendered in the preview'}
        </span>
        <button type="button" className="ast-diff-btn" onClick={onClose}>
          Close
        </button>
      </div>
      <div className="ast-diff-panel-body">
        {view === 'qmd' && <pre className="ast-diff-text">{result.qmd}</pre>}
        {view === 'ops' && (
          <pre className="ast-diff-text">{unchanged ? '(empty edit script)' : result.ops.join('\n')}</pre>
        )}
      </div>
    </div>
  );
}
