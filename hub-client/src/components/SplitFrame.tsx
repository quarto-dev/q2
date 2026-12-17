import {
  forwardRef,
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import type { ViewMode } from '../hooks/useViewMode';
import './SplitFrame.css';

export const SPLIT_MIN = 0.15;
export const SPLIT_MAX = 0.85;

const ANIMATION_MS = 350;
const KEYBOARD_STEP = 0.05;

export interface SplitFrameHandle {
  setFraction: (fraction: number) => void;
}

export interface SplitFrameProps {
  left: ReactNode | null;
  right: ReactNode | null;
  viewMode?: ViewMode;
  defaultFraction?: number;
  onFractionChange?: (fraction: number) => void;
  dividerLabel?: string;
  className?: string;
  leftClassName?: string;
  rightClassName?: string;
  dividerClassName?: string;
}

function clampFraction(fraction: number) {
  return Math.min(SPLIT_MAX, Math.max(SPLIT_MIN, fraction));
}

const SplitFrame = forwardRef<SplitFrameHandle, SplitFrameProps>(function SplitFrame(
  {
    left,
    right,
    viewMode = 'split',
    defaultFraction = 0.5,
    onFractionChange,
    dividerLabel = 'Resize panes',
    className,
    leftClassName,
    rightClassName,
    dividerClassName,
  },
  ref,
) {
  const [fraction, setFractionState] = useState(() => clampFraction(defaultFraction));
  const [dragging, setDragging] = useState(false);
  const [animating, setAnimating] = useState(false);
  const animationTimer = useRef<number | null>(null);
  const activePointer = useRef<{ element: HTMLDivElement; pointerId: number } | null>(null);
  const leftPaneId = useId();

  const onFractionChangeRef = useRef(onFractionChange);
  useEffect(() => {
    onFractionChangeRef.current = onFractionChange;
  });

  const update = useCallback((next: number) => {
    const clamped = clampFraction(next);
    setFractionState(clamped);
    onFractionChangeRef.current?.(clamped);
  }, []);

  const stopAnimation = useCallback(() => {
    if (animationTimer.current !== null) {
      window.clearTimeout(animationTimer.current);
      animationTimer.current = null;
    }
    setAnimating(false);
  }, []);

  const endDrag = useCallback(() => {
    activePointer.current = null;
    setDragging(false);
  }, []);

  useImperativeHandle(ref, () => ({
    setFraction: (next) => {
      update(next);
      setAnimating(true);
      if (animationTimer.current !== null) window.clearTimeout(animationTimer.current);
      animationTimer.current = window.setTimeout(() => {
        animationTimer.current = null;
        setAnimating(false);
      }, ANIMATION_MS);
    },
  }), [update]);

  useEffect(() => () => {
    if (animationTimer.current !== null) window.clearTimeout(animationTimer.current);
    const pointer = activePointer.current;
    activePointer.current = null;
    if (pointer?.element.hasPointerCapture(pointer.pointerId)) {
      pointer.element.releasePointerCapture(pointer.pointerId);
    }
  }, []);

  const split = left !== null && right !== null;
  const classes = [
    'split-frame',
    'qh-scope',
    dragging ? 'split-frame--dragging' : '',
    animating ? 'split-frame--animating' : '',
    split && viewMode !== 'split' ? `split-frame--${viewMode}` : '',
    className ?? '',
  ].filter((name) => name !== '').join(' ');

  return (
    <div className={classes}>
      {left !== null && (
        <div
          id={leftPaneId}
          className={['split-frame-pane', leftClassName ?? ''].filter((name) => name !== '').join(' ')}
          style={split ? { flex: `${fraction} 1 0%` } : undefined}
        >
          {left}
        </div>
      )}
      {split && (
        <div
          className={['split-frame-divider', dividerClassName ?? ''].filter((name) => name !== '').join(' ')}
          role="separator"
          tabIndex={0}
          aria-orientation="vertical"
          aria-label={dividerLabel}
          aria-controls={leftPaneId}
          aria-valuemin={SPLIT_MIN * 100}
          aria-valuenow={Math.round(fraction * 100)}
          aria-valuemax={SPLIT_MAX * 100}
          onKeyDown={(event) => {
            let next: number;
            switch (event.key) {
              case 'ArrowLeft':
                next = Math.round((fraction - KEYBOARD_STEP) * 100) / 100;
                break;
              case 'ArrowRight':
                next = Math.round((fraction + KEYBOARD_STEP) * 100) / 100;
                break;
              case 'Home':
                next = SPLIT_MIN;
                break;
              case 'End':
                next = SPLIT_MAX;
                break;
              default:
                return;
            }
            event.preventDefault();
            event.stopPropagation();
            stopAnimation();
            update(next);
          }}
          onPointerDown={(event) => {
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            activePointer.current = { element: event.currentTarget, pointerId: event.pointerId };
            setDragging(true);
          }}
          onPointerMove={(event) => {
            if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
            const frame = event.currentTarget.parentElement;
            if (frame === null) return;
            const rect = frame.getBoundingClientRect();
            const dragged = (event.clientX - rect.left) / rect.width;
            update(dragged);
          }}
          onPointerUp={(event) => {
            event.currentTarget.releasePointerCapture(event.pointerId);
            endDrag();
          }}
          onPointerCancel={endDrag}
          onLostPointerCapture={endDrag}
        />
      )}
      {right !== null && (
        <div
          className={['split-frame-pane', rightClassName ?? ''].filter((name) => name !== '').join(' ')}
          style={split ? { flex: `${1 - fraction} 1 0%` } : undefined}
        >
          {right}
        </div>
      )}
    </div>
  );
});

export default SplitFrame;
