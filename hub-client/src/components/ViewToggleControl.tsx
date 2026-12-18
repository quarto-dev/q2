import { LayoutMarkupIcon, LayoutSplitIcon, LayoutPreviewIcon } from './icons';
import Tooltip from './Tooltip';
import { viewToggle } from '../strings';
import type { ViewMode } from '../hooks/useViewMode';
import './ViewToggleControl.css';

/** Legacy editor-pane fractions for fraction-driven toggle consumers. */
export const SPLIT_PRESETS = {
  markup: 0.85,
  split: 0.5,
  preview: 0.15,
} as const;

export interface ViewToggleControlProps {
  /** Selected semantic mode. Takes precedence over `fraction`. */
  viewMode?: ViewMode;
  /** Select a semantic mode. Takes precedence over `onSelect`. */
  onViewModeChange?: (mode: ViewMode) => void;
  /** @deprecated Use `viewMode` instead. */
  fraction?: number;
  /** @deprecated Use `onViewModeChange` instead. */
  onSelect?: (fraction: number) => void;
  /** Gray out every preset (no preview pane for the current file). */
  disabled?: boolean;
}

function isActive(fraction: number | undefined, preset: number): boolean {
  return fraction !== undefined && Math.abs(fraction - preset) < 0.01;
}

export default function ViewToggleControl({
  viewMode,
  onViewModeChange,
  fraction,
  onSelect,
  disabled = false,
}: ViewToggleControlProps) {
  const semantic = viewMode !== undefined;
  const active = (mode: ViewMode, preset: number) => semantic ? viewMode === mode : isActive(fraction, preset);
  const select = (mode: ViewMode, preset: number) => {
    if (semantic) onViewModeChange?.(mode);
    else onSelect?.(preset);
  };

  return (
    <div className="view-toggle-control">
      <Tooltip content={viewToggle.expandMarkup}>
        <button
          className={`view-toggle-btn${active('markup', SPLIT_PRESETS.markup) ? ' active' : ''}`}
          onClick={() => select('markup', SPLIT_PRESETS.markup)}
          disabled={disabled}
          aria-label={viewToggle.markupView}
          aria-pressed={active('markup', SPLIT_PRESETS.markup)}
        >
          <LayoutMarkupIcon />
        </button>
      </Tooltip>
      <Tooltip content={viewToggle.splitEqually}>
        <button
          className={`view-toggle-btn${active('split', SPLIT_PRESETS.split) ? ' active' : ''}`}
          onClick={() => select('split', SPLIT_PRESETS.split)}
          disabled={disabled}
          aria-label={viewToggle.splitView}
          aria-pressed={active('split', SPLIT_PRESETS.split)}
        >
          <LayoutSplitIcon />
        </button>
      </Tooltip>
      <Tooltip content={viewToggle.expandPreview}>
        <button
          className={`view-toggle-btn${active('preview', SPLIT_PRESETS.preview) ? ' active' : ''}`}
          onClick={() => select('preview', SPLIT_PRESETS.preview)}
          disabled={disabled}
          aria-label={viewToggle.previewView}
          aria-pressed={active('preview', SPLIT_PRESETS.preview)}
        >
          <LayoutPreviewIcon />
        </button>
      </Tooltip>
    </div>
  );
}
