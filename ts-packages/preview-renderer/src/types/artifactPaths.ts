/**
 * VFS path for the compiled theme CSS artifact. Mirrors
 * `DEFAULT_CSS_ARTIFACT_PATH` in `crates/quarto-core/src/pipeline.rs:85`.
 *
 * Consumer: parent-side `Q2PreviewIframe`, which reads the VFS text
 * and posts it via `UPDATE_THEME`. The iframe entry never imports this
 * constant — it only handles whatever CSS text the parent posts.
 *
 * Sync convention: when the Rust constant changes, update this file
 * and re-run hub-client tests. Matches the `types/diagnostic.ts` ↔
 * `DiagnosticMessage` pattern.
 */
export const DEFAULT_CSS_ARTIFACT_PATH = '/.quarto/project-artifacts/styles.css';

/**
 * The paths at which the theme CSS may really have been published. A
 * relative URL in it, such as `fonts/x.woff2`, resolves against one of these
 * and not against {@link DEFAULT_CSS_ARTIFACT_PATH}, which can be a copy.
 * Mirrors `theme_artifact_dir` and `REVEAL_THEME_ARTIFACT_DIR` in
 * `crates/quarto-core/src/stage/stages/compile_theme_css.rs`: a single
 * document, a project, and a reveal.js deck.
 */
export const THEME_CSS_PUBLISHED_PATHS = [
  DEFAULT_CSS_ARTIFACT_PATH,
  '/.quarto/project-artifacts/quarto/styles.css',
  '/.quarto/project-artifacts/revealjs/styles.css',
];
