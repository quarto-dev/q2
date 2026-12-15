import { useState, useEffect, useCallback } from 'react';
import { AspectRatioScaler } from '../render/AspectRatioScaler';
import type { PandocAST } from '@quarto/preview-renderer/framework';
import { parseSlides, renderSlide } from './slideAst';
export type { Slide } from './slideAst';

interface PandocAstSlideRendererProps {
  astJson: string;
  /** Current file path for resolving relative image paths */
  currentFilePath: string;
  onNavigateToDocument?: (path: string, anchor: string | null) => void;
  /** Optional controlled current slide index. If provided, component uses this instead of internal state. */
  currentSlide?: number;
  /** Callback when current slide changes (for controlled mode). */
  onSlideChange?: (slideIndex: number) => void;
}

/**
 * Component that renders Pandoc AST as React elements for slides
 */
export function SlideAst({ astJson, currentFilePath, onNavigateToDocument, currentSlide: controlledSlide, onSlideChange }: PandocAstSlideRendererProps) {
  const [internalSlide, setInternalSlide] = useState(0);

  // Use controlled slide if provided, otherwise use internal state
  const currentSlide = controlledSlide !== undefined ? controlledSlide : internalSlide;
  const setCurrentSlide = useCallback((value: number | ((prev: number) => number)) => {
    const newValue = typeof value === 'function' ? value(currentSlide) : value;
    if (controlledSlide !== undefined) {
      // Controlled mode - notify parent
      onSlideChange?.(newValue);
    } else {
      // Uncontrolled mode - update internal state
      setInternalSlide(newValue);
    }
  }, [controlledSlide, currentSlide, onSlideChange]);

  let ast: PandocAST | null = null;
  let parseError: string | null = null;

  try {
    ast = JSON.parse(astJson);
  } catch (err) {
    parseError = err instanceof Error ? err.message : String(err);
  }

  // Parse blocks into slides
  const slides = ast ? parseSlides(ast) : [];

  // Clamp the slide index during render (bd-cp9wzu6o): an edit can shrink
  // the deck out from under the current slide, and an out-of-bounds index
  // must never commit. Uncontrolled mode also self-corrects the stored
  // index during render; in controlled mode the parent owns the value (it
  // self-corrects on the next navigation), so only the display clamps here.
  const clampedSlide = slides.length > 0 ? Math.min(currentSlide, slides.length - 1) : currentSlide;
  if (controlledSlide === undefined && internalSlide !== clampedSlide) {
    setInternalSlide(clampedSlide);
  }

  // Keyboard navigation
  useEffect(() => {
    if (parseError !== null) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'ArrowLeft') {
        setCurrentSlide(prev => Math.max(0, prev - 1));
      } else if (e.key === 'ArrowRight') {
        setCurrentSlide(prev => Math.min(slides.length - 1, prev + 1));
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [parseError, slides.length, setCurrentSlide]);

  const goToPrevSlide = () => setCurrentSlide(prev => Math.max(0, prev - 1));
  const goToNextSlide = () => setCurrentSlide(prev => Math.min(slides.length - 1, prev + 1));

  if (!ast) {
    return (
      <div className="error" style={{ padding: '20px', color: 'red' }}>
        Failed to parse AST: {parseError}
      </div>
    );
  }

  return (
    <div
      style={{
        position: 'absolute',
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        background: '#191919'
      }}
    >
      {/* AspectRatioScaler handles sizing and scaling */}
      <AspectRatioScaler width={1050} height={700} backgroundColor="#191919">
        <div
          style={{
            width: '1050px',
            height: '700px',
            background: '#fff',
            boxShadow: '0 0 30px rgba(0,0,0,0.5)',
            position: 'relative',
            overflow: 'hidden'
          }}
        >
          {slides.length > 0
            ? renderSlide(slides[clampedSlide], currentFilePath, onNavigateToDocument)
            : null}
        </div>
      </AspectRatioScaler>

      {/* Navigation buttons (hidden when no slides) */}
      {slides.length > 1 && (
        <div style={{
          position: 'absolute',
          bottom: '20px',
          right: '20px',
          display: 'flex',
          gap: '10px',
          zIndex: 100
        }}>
          <button
            onClick={goToPrevSlide}
            disabled={clampedSlide === 0}
            style={{
              padding: '10px 15px',
              fontSize: '18px',
              background: '#2a76dd',
              color: '#fff',
              border: 'none',
              borderRadius: '5px',
              cursor: currentSlide === 0 ? 'not-allowed' : 'pointer',
              opacity: currentSlide === 0 ? 0.5 : 1
            }}
          >
            ←
          </button>
          <button
            onClick={goToNextSlide}
            disabled={clampedSlide === slides.length - 1}
            style={{
              padding: '10px 15px',
              fontSize: '18px',
              background: '#2a76dd',
              color: '#fff',
              border: 'none',
              borderRadius: '5px',
              cursor: currentSlide === slides.length - 1 ? 'not-allowed' : 'pointer',
              opacity: currentSlide === slides.length - 1 ? 0.5 : 1
            }}
          >
            →
          </button>
        </div>
      )}

      {/* Slide counter (hidden when no slides) */}
      {slides.length > 0 && (
        <div style={{
          position: 'absolute',
          bottom: '20px',
          left: '20px',
          color: '#fff',
          fontSize: '14px',
          fontFamily: 'sans-serif'
        }}>
          {clampedSlide + 1} / {slides.length}
        </div>
      )}
    </div>
  );
}
