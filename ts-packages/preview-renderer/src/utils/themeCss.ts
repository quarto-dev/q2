import { vfsReadBinaryFile, vfsReadFile } from '@quarto/preview-runtime';
import { DEFAULT_CSS_ARTIFACT_PATH, THEME_CSS_PUBLISHED_PATHS } from '../types/artifactPaths';
import { inlineCssUrls } from './makeSelfContainedHtml';

/** Reads for {@link inlineCssUrls}, from the VFS. */
const vfsReaders = {
  readText: (path: string): string | null => {
    const result = vfsReadFile(path);
    return result.success ? (result.content ?? null) : null;
  },
  readBinaryBase64: (path: string): string | null => {
    const result = vfsReadBinaryFile(path);
    return result.success ? (result.content ?? null) : null;
  },
};

/**
 * The compiled theme, or `null` when there is none. The fonts that ship beside
 * it (`url(fonts/…)`, from a built-in theme or a brand) are inlined, because
 * the preview iframes load the text from a `blob:` URL, against which a
 * relative URL does not resolve.
 */
export function readThemeCss(): string | null {
  const css = vfsReaders.readText(DEFAULT_CSS_ARTIFACT_PATH);
  if (!css) return null;
  return THEME_CSS_PUBLISHED_PATHS.reduce(
    (text, path) => inlineCssUrls(text, path, vfsReaders),
    css,
  );
}
