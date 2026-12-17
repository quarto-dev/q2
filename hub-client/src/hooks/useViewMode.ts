import { useCallback, useRef, useState } from 'react';
import type { RefObject } from 'react';
import type { SplitFrameHandle } from '../components/SplitFrame';

export type ViewMode = 'markup' | 'split' | 'preview';

export type ViewModeController = {
  viewMode: ViewMode;
  setViewMode: (mode: ViewMode) => void;
  splitFrameRef: RefObject<SplitFrameHandle | null>;
};

export function useViewMode(): ViewModeController {
  const [viewMode, setViewModeState] = useState<ViewMode>('split');
  const splitFrameRef = useRef<SplitFrameHandle>(null);
  const setViewMode = useCallback((mode: ViewMode) => {
    setViewModeState(mode);
    if (mode === 'split') splitFrameRef.current?.setFraction(0.5);
  }, []);

  return { viewMode, setViewMode, splitFrameRef };
}
