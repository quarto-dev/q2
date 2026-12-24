<!--

## Quarto-Hub Changelog

Do not include refactors in this list. It's meant as a summary of user-facing changes.

Changelog entry format:

### YYYY-MM-DD

- [`<hash>`](https://github.com/quarto-dev/q2/commits/<hash>): One-sentence description

Group commits by date under level-three headers. Entries within each date should
be in reverse chronological order (latest first).

⚠️  This file is rendered through the qmd pipeline in the About tab, and the
test `changelogRender.wasm.test.ts` gates it in CI. Prose is qmd, not plain
text: a lone `~`, `_`, `^`, or `$` is a markup delimiter and an unclosed one
fails the parse (e.g. `[Q-2-17] Unclosed Subscript`), turning the whole TS
Test Suite red. Escape them (`\~`) or reword (e.g. "about 37 MB", not "~37MB").
After editing, run `cd hub-client && npm run test:wasm` before committing — no
WASM rebuild is needed for a changelog-only edit.

-->

### 2026-12-24

- [`4776ecc25`](https://github.com/quarto-dev/q2/commits/4776ecc25): HTML documents that set no theme now use the new `clay` theme, and the preview loads its fonts. Use `theme: quarto-1-default` for the previous look

### 2026-12-23

- [`45b106d97`](https://github.com/quarto-dev/q2/commits/45b106d97): Update the pandoc loader test so only documents without Quarto 2 nodes are expected to render the same without the host profile
- [`3f36b5c94`](https://github.com/quarto-dev/q2/commits/3f36b5c94): Downloading a `.typ` of a document with margin citations and `citeproc: true` no longer fails to find the bibliography

### 2026-12-22

- [`336ac7a25`](https://github.com/quarto-dev/q2/commits/336ac7a25): Documents that use a journal or other format extension's Typst template now show a live PDF preview and download as a PDF with the extension's own styling.

### 2026-12-19

- [`b60245aa9`](https://github.com/quarto-dev/q2/commits/b60245aa9): The HTML preview no longer starts a render, or updates its state, after it has been closed

### 2026-12-17

- [`fe4bcbbcd`](https://github.com/quarto-dev/q2/commits/fe4bcbbcd): Markup and Preview now show full-width panes, while Split stays selected as the divider moves and recenters when clicked

### 2026-12-16

- [`69037aa32`](https://github.com/quarto-dev/q2/commits/69037aa32): `build:wasm` now checks the wasm-bindgen CLI version on checkouts with CRLF line endings, and stops before building when `Cargo.lock` cannot be read or has no wasm-bindgen entry
- [`6703a4ec0`](https://github.com/quarto-dev/q2/commits/6703a4ec0): Keep "Project not found" on the classic project selector when the project list also failed to load
- [`0cb71f019`](https://github.com/quarto-dev/q2/commits/0cb71f019): Make Retry reopen the project that just failed when its author lookup hits a server or network error, not an earlier one

### 2026-12-15

- [`4576929f1`](https://github.com/quarto-dev/q2/commits/4576929f1): Keep the project list error and its Retry on the projects home when a missing project is reported at the same time
- [`d0bc65e0d`](https://github.com/quarto-dev/q2/commits/d0bc65e0d): Keep "Project not found" on the projects home instead of the offline message when another project was open, without a Retry for an earlier project
- [`93c097876`](https://github.com/quarto-dev/q2/commits/93c097876): Offer Retry on the projects home when a saved project opened from its own address (a `#/p/` URL, not an invitation link) fails to connect or load, and keep the error when another project was open
- [`14e6d2bff`](https://github.com/quarto-dev/q2/commits/14e6d2bff): Show the error on the projects home when a project fails to open, instead of returning there silently

### 2026-12-14

- [`30bc5c994`](https://github.com/quarto-dev/q2/commits/30bc5c994): When a `q2 preview` session ends, the editor page now stays open instead of returning to the project selector
- [`6ccbb1940`](https://github.com/quarto-dev/q2/commits/6ccbb1940): The markup, split, and preview buttons in the document header are disabled when no file is open
- [`71543078e`](https://github.com/quarto-dev/q2/commits/71543078e): Embedded hosts can now use the responsive sidebar drawer and its controller hook in their own layouts

### 2026-12-10

- [`51d1a0220`](https://github.com/quarto-dev/q2/commits/51d1a0220): Comments in the preview editor can now be edited from their bubble with the new edit button
- [`96d94ba0e`](https://github.com/quarto-dev/q2/commits/96d94ba0e): Embedded editors now preserve project and replay state correctly, restore dialog focus reliably, and fit narrow hosts more consistently
- [`53e728c7f`](https://github.com/quarto-dev/q2/commits/53e728c7f): Fullscreen preview now focuses the main content without revealing the skip-to-content link until keyboard navigation reaches it
- [`708494bc9`](https://github.com/quarto-dev/q2/commits/708494bc9): Embedded hosts can now compose the editor from reusable parts with isolated styles, accessible controls, and browser-verified preview editing and collaboration

### 2026-12-09

- [`f3d5906b6`](https://github.com/quarto-dev/q2/commits/f3d5906b6): `build:wasm` skips the build when CI restored the WASM from cache
- [`5dae90da9`](https://github.com/quarto-dev/q2/commits/5dae90da9): Embedded hosts can now compose the full editor or selected sections, with responsive container layouts, accessible sidebar disclosures, and fewer unnecessary chrome updates
- [`4269da984`](https://github.com/quarto-dev/q2/commits/4269da984): Embedded editor parts now share document, preview, outline, and history behavior, with labelled empty states and unresolved project links rendered as text when file creation is unavailable
- [`0c88c826f`](https://github.com/quarto-dev/q2/commits/0c88c826f): File creation, import, upload, move, and deletion now share consistent in-app confirmation and error feedback across the editor and embedded components
- [`16378fbc6`](https://github.com/quarto-dev/q2/commits/16378fbc6): The editor now restores cursor, selection, scroll, and folding when switching files or branches or leaving fullscreen, and shares project session state across embedded components
- [`41941314e`](https://github.com/quarto-dev/q2/commits/41941314e): Editor split panes can now be resized with the keyboard, and fullscreen preview moves focus into the preview and restores it to the header on exit

### 2026-12-07

- [`dafa41cc2`](https://github.com/quarto-dev/q2/commits/dafa41cc2): Auto-save notifications now disappear on schedule even while other interface updates continue
- [`52d0c7f32`](https://github.com/quarto-dev/q2/commits/52d0c7f32): Browser-local branch merges and new project creation now wait for IndexedDB saves, preventing lost changes on immediate reloads
- [`49f30175e`](https://github.com/quarto-dev/q2/commits/49f30175e): The browser-local editor can now be built as a standalone static site with bundled document conversion, PDF preview, persistent browser projects, and cross-origin preview isolation
- [`b6fb05977`](https://github.com/quarto-dev/q2/commits/b6fb05977): `q2 preview` now previews TeX output: a `format: pdf` document shows as a live PDF, a `format: latex` document shows its LaTeX source read-only, and "Download as" offers both the `.tex` source and the PDF, labeled "PDF via Typst (.pdf)" and "PDF via LaTeX (.pdf)". While the PDF builds, the pane shows the current stage, and a failed build lists its hints and diagnostics. The browser-only editor does not offer these formats.

### 2026-12-06

- [`b7c08ae2f`](https://github.com/quarto-dev/q2/commits/b7c08ae2f): Browser-local projects now support safe create/edit/reload workflows with sandboxed previews, browser conversion, single-tab locking, and rescue downloads when persistence fails
- [`30fac33f1`](https://github.com/quarto-dev/q2/commits/30fac33f1): Preview editor sessions now open shared projects instead of cancelling the connection while removing the document ID from the URL
- [`c171e63c9`](https://github.com/quarto-dev/q2/commits/c171e63c9): Browser-local projects now use fewer IndexedDB reads and transactions when saving, loading branches, and deleting data

### 2026-12-04

- [`bad8ce5d2`](https://github.com/quarto-dev/q2/commits/bad8ce5d2): Browser-local editing now flushes project, collection, and branch writes to IndexedDB at save and close boundaries, and safely reclaims deleted local data without removing shared documents
- [`fe39a6761`](https://github.com/quarto-dev/q2/commits/fe39a6761): Signing out now stops pending project, collection, and example-seeding work without duplicate disconnects or follow-up authentication probes
- [`e6836edf2`](https://github.com/quarto-dev/q2/commits/e6836edf2): Hubs with authentication configured now require sign-in before opening projects or sync connections, while signed-out invite links preserve their destination without exposing the document ID in the URL
- [`09fb5d388`](https://github.com/quarto-dev/q2/commits/09fb5d388): With `crossref: {chapters: true}`, figure and section numbers restart at each chapter (Figure 2.1 rather than Figure 3), and a chapter page's Download menu offers `Download book as Word`, which saves the whole book as one .docx numbered the same way

### 2026-11-24

- [`d1ef77b2e`](https://github.com/quarto-dev/q2/commits/d1ef77b2e): The preview now renders code folding (`code-fold`, `code-summary`), line numbers (`code-line-numbers`, `.number-lines`) and code annotations; clicking an annotation number highlights its lines

### 2026-11-17

- [`e3a801cac`](https://github.com/quarto-dev/q2/commits/e3a801cac): Projects whose `_quarto.yml` does not declare `quarto-required: "^2"` now show a warning (Q-5-53), since such projects are presumed to be Quarto 1 projects; new projects declare it
- [`74930907d`](https://github.com/quarto-dev/q2/commits/74930907d): Comments in user-supplied tree-sitter grammars whose query also tags them for spell checking (`@spell`) are now colored as comments in the preview
- [`0093f3443`](https://github.com/quarto-dev/q2/commits/0093f3443): PowerShell code blocks (`powershell`, `ps1`) are now syntax-highlighted
- [`2773a34b3`](https://github.com/quarto-dev/q2/commits/2773a34b3): INI, TOML (also `conf`), XML and Dockerfile code blocks are now syntax-highlighted

### 2026-11-16

- [`17792be75`](https://github.com/quarto-dev/q2/commits/17792be75): In preview comments, Shift+Enter now starts a new line in a comment (Enter still adds it), and pasting text with blank lines into a comment no longer breaks the document
- [`087d309a6`](https://github.com/quarto-dev/q2/commits/087d309a6): Math in the sandboxed preview now renders with KaTeX 0.19.1, matching the version used by `q2 render`

### 2026-11-13

- [`05b9c3bd1`](https://github.com/quarto-dev/q2/commits/05b9c3bd1): Typing with the authors overlay on no longer slows down as the document grows
- [`5a8f1d60d`](https://github.com/quarto-dev/q2/commits/5a8f1d60d): Authors overlay now follows every edit immediately, so it no longer shows the wrong author while people are typing, and on a local branch it shows the branch's own authorship
- [`d7aaeb3d3`](https://github.com/quarto-dev/q2/commits/d7aaeb3d3): Authors overlay in replay now shows who wrote each word at that point in history, instead of the final document's authorship laid over earlier text

### 2026-11-12

- [`2ec078671`](https://github.com/quarto-dev/q2/commits/2ec078671): Task-list items in the preview now show their checkbox in place of the bullet (also in lists that mix tasks and plain items), and an empty `- [ ] ` item shows its checkbox as soon as you type it.

### 2026-11-10

- [`f2b971353`](https://github.com/quarto-dev/q2/commits/f2b971353): Collaborator display names now accept full Connect first/last-name combinations (up to 513 Unicode code points) and remain readable in presence, version history, tooltips, and attribution on narrow screens.
- [`525fbe559`](https://github.com/quarto-dev/q2/commits/525fbe559): The Authors overlay and Word/PowerPoint downloads now load authorship for a typed document history several times faster (about 9.4 s to 1.6 s for 2,000 keystrokes in a 20,000-character document) and no longer freeze the editor while doing so, without changing attribution output.
- [`6386eb73a`](https://github.com/quarto-dev/q2/commits/6386eb73a): The Authors overlay and Word/PowerPoint downloads now avoid redundant document-history traversal and decoding, reducing measured attribution work by 3–10% for cold builds and 14–45% for incremental updates without changing attribution output.
- [`abdedc336`](https://github.com/quarto-dev/q2/commits/abdedc336): The Authors overlay and Word/PowerPoint downloads now retain the correct authorship when you type while a long document history is still loading, instead of pairing the new text with stale attribution.
- [`11af5236b`](https://github.com/quarto-dev/q2/commits/11af5236b): Semantic syntax highlighting now waits for a 300 ms pause while typing and reuses identical results, reducing measured tokenization work during edit bursts by 47–65% without delaying immediate base highlighting.
- [`c7bc73610`](https://github.com/quarto-dev/q2/commits/c7bc73610): Previews with editing off and comments hidden now skip an unused source-AST parse and serialization, cutting render time and response size by about half in the measurement fixture; enabling editing or showing comments still captures the baseline needed for edits, and comments are read-only until that baseline arrives.

### 2026-11-09

- [`01b51b131`](https://github.com/quarto-dev/q2/commits/01b51b131): Upgrade pandoc to 3.13 for "Download as" and document import; imported Word tables keep each column's alignment again, imported RTF no longer drops the letter after a non-ASCII character, and in Word output a list item with several paragraphs stays a single list.
- [`3010beb04`](https://github.com/quarto-dev/q2/commits/3010beb04): Multi-file project previews are about 20% faster in the measurement fixture because rendering no longer parses and serializes a source AST that it immediately discarded; preview output and editing/comment data are unchanged.
- [`641acc274`](https://github.com/quarto-dev/q2/commits/641acc274): Typing in the editor no longer pays a full document parse just to decide which preview to show — the format check is now a sub-millisecond resolver call, cutting the per-keystroke cost of a live editing session by about a fifth. While a `q2-*` format name is being typed (say `q2-slides`), the pane now says immediately that the partial name can't be shown instead of holding the previous preview, matching what typing `docx` or `revealjs` already did.

### 2026-11-03

- [`9e9f81418`](https://github.com/quarto-dev/q2/commits/9e9f81418): The PDF preview no longer shows a spurious "The PDF viewer drew nothing within 30 s" error over a correctly updated PDF after a quick edit during a slow compile: a compiled PDF that a newer one replaced before it reached the screen is now dropped quietly instead of timing out later.

### 2026-11-02

- [`58f7f99f8`](https://github.com/quarto-dev/q2/commits/58f7f99f8): The preview can now show code output from a Jupyter run recorded by q2 (including Jupyter inline expressions such as `{python} 1+1`), alongside the previous capture format

### 2026-10-30

- [`8acbc6d63`](https://github.com/quarto-dev/q2/commits/8acbc6d63): Comments can now be added and resolved with the Edit toggle off. Pressing Enter used to discard the comment silently.
- [`56494f69c`](https://github.com/quarto-dev/q2/commits/56494f69c): The "Copy share link" command in the Files tab's context menu now copies a link other people can open, pointing at the clicked file, instead of a URL that only works in your own browser.

### 2026-10-29

- [`f4768a2a9`](https://github.com/quarto-dev/q2/commits/f4768a2a9): Typing bursts no longer run one full preview render per keystroke — queued renders now coalesce latest-wins, so a fast typing burst renders at most twice (the in-flight render plus the latest), cutting burst render work about 80% in measurements.
- [`d3b294042`](https://github.com/quarto-dev/q2/commits/d3b294042): Added opt-in performance gauges to the preview render path (renders, envelope parsing, VFS writes, semantic tokens), enabled with QUARTO_PERF_STATS=1, localStorage quartoPerfStats=1, or a perf=1 URL parameter and dumped with window.quartoPerfDump() — the measurement baseline for upcoming typing-latency work.

### 2026-10-27

- [`6a4a0d214`](https://github.com/quarto-dev/q2/commits/6a4a0d214): Fixed the "Connection lost - working offline" banner never clearing after the connection is restored, and the share dialog once again selects the link text shortly after it opens (the select-all had silently stopped firing).
- [`f25064aa0`](https://github.com/quarto-dev/q2/commits/f25064aa0): The version history drawer labels steps with no recorded author "anonymous" and steps with no recorded timestamp "unknown", instead of rendering a bare `0`.

### 2026-10-26

- [`be6300e0f`](https://github.com/quarto-dev/q2/commits/be6300e0f): The `q2-sandboxed-preview` iframe now loads from `https://quarto-dev.github.io/q2-sandbox/` instead of `https://quarto-dev.github.io/q2/`, which will host the Quarto 2 documentation.

### 2026-10-23

- [`ed9fbe476`](https://github.com/quarto-dev/q2/commits/ed9fbe476): The replay drawer is redesigned: it's now called "Version history", the history waveform follows the theme with the unreplayed portion faded and a clear playhead, transport buttons are proper icons with keyboard shortcuts in their tooltips, and restoring an older state is a prominent "Restore this version" button.

### 2026-10-22

- [`10c2aaf81`](https://github.com/quarto-dev/q2/commits/10c2aaf81): A navbar logo, favicon or logo link bundled with an extension's custom project type now loads on every page, including pages in subdirectories, and navbar links set by the extension point at the project's pages instead of into the extension's folder.
- [`2270d690e`](https://github.com/quarto-dev/q2/commits/2270d690e): The preview now shows the same "Skip to main content" link as rendered pages, and following it (or any in-page link to a focusable target) moves keyboard focus there.
- [`0dd67e3e0`](https://github.com/quarto-dev/q2/commits/0dd67e3e0): Websites can list draft pages by path or glob pattern with `drafts` (or `website: drafts`), as an alternative to `draft: true` in each page.
- [`c1c7b49b2`](https://github.com/quarto-dev/q2/commits/c1c7b49b2): Rendered websites no longer link to draft pages: drafts are dropped from the navbar, sidebar, page footer, listings, feeds and the sitemap, and links to them in page text keep their words but lose the link. Set `draft-mode: visible` to keep them linked; previews still show everything.
- [`79f9ef3af`](https://github.com/quarto-dev/q2/commits/79f9ef3af): Rendered websites now publish draft pages as blank, unindexed pages by default, matching Quarto 1's `draft-mode: gone`; use `draft-mode: unlinked` to render them with the "Draft" banner instead. `draft-mode` can be set per directory or per page, and previews always show drafts in full.

### 2026-10-21

- [`a43fb04b1`](https://github.com/quarto-dev/q2/commits/a43fb04b1): The placeholder shortcode no longer calls the retired svg2png.deno.dev service. It uses SVG for HTML and Typst, and a PNG drawn locally with typst for LaTeX and Word output; where typst is unavailable, as in the browser, a PNG placeholder now reports a clear error instead of failing obscurely.
- [`f4c4ec189`](https://github.com/quarto-dev/q2/commits/f4c4ec189): A figure whose caption is also its image's alt text is announced once by screen readers: the caption is hidden from assistive technology and the image keeps its alt text.
- [`9a141cf61`](https://github.com/quarto-dev/q2/commits/9a141cf61): Rendered HTML pages start with a "Skip to main content" link, hidden until a keyboard user tabs to it, that jumps past the navbar and sidebar to the page content; the link text follows the document language.
- [`08a1d37da`](https://github.com/quarto-dev/q2/commits/08a1d37da): An image's `fig-alt` now becomes its alt text in the preview and in every rendered format (HTML, slides, Word, Typst), instead of being dropped.
- [`b7126df57`](https://github.com/quarto-dev/q2/commits/b7126df57): Sync the Quarto 1 filters, Typst templates, translations and knitr scripts with Quarto 1.11.6: Typst documents can show lists of figures and tables, inline images with alt text keep their pixel sizes, Azerbaijani is available, and keyboard focus rings return on toolbar buttons.
- [`57087e9bd`](https://github.com/quarto-dev/q2/commits/57087e9bd): Upgrade pandoc to 3.12.1 for "Download as" and document import; Word output now styles the paragraph after a figure, table or callout as "First Paragraph", and importing Word documents with nested comments pairs each comment with its own text again.
- [`f89adae50`](https://github.com/quarto-dev/q2/commits/f89adae50): Upgrade mermaid to 12.2.0; diagrams without an explicit layout now use the ELK layout and mermaid's new default look.
- [`8e2bc84aa`](https://github.com/quarto-dev/q2/commits/8e2bc84aa): Upgrade KaTeX to 0.19.0 in the preview and in rendered pages.
- [`b0bd4e353`](https://github.com/quarto-dev/q2/commits/b0bd4e353): Upgrade the PDF preview viewer to pdf.js 6.4.299.
- [`a3b6b4f79`](https://github.com/quarto-dev/q2/commits/a3b6b4f79): Upgrade reveal.js to 6.0.2 for presentation preview and rendering.
- [`6e3157e01`](https://github.com/quarto-dev/q2/commits/6e3157e01): Widen the WebKit timeout for the PDF preview status indicator in the pandoc-pdf-viewer harness spec, fixing a CI flake (bd-ynqwyyi7).

### 2026-10-20

- [`2b566a68e`](https://github.com/quarto-dev/q2/commits/2b566a68e): Screen readers now see a single PDF preview frame while a typst document recompiles, instead of the visible one plus the one still loading underneath.
- [`4540c20c2`](https://github.com/quarto-dev/q2/commits/4540c20c2): Upgrade KaTeX to 0.18.9, which keeps trailing rows in `align` environments.

### 2026-10-15

- [`9ee269ea0`](https://github.com/quarto-dev/q2/commits/9ee269ea0): The "Link another browser" dialog now says what it actually shares — its warning reads "access and edit every project in your project list" instead of the single-project wording, since the link carries the whole project list.
- [`fb4daf6b7`](https://github.com/quarto-dev/q2/commits/fb4daf6b7): Remove the stale "collections UI exploration" label shown next to the build hash in the projects home footer.

### 2026-10-16

- [`c25ecaf92`](https://github.com/quarto-dev/q2/commits/c25ecaf92): Preview no longer freezes in Firefox after you leave old editor tabs open; stale tabs used to block the live-update connection of the tab you were using.
- [`e0de5295b`](https://github.com/quarto-dev/q2/commits/e0de5295b): A document now renders to the same format in the live preview, the static preview and `q2 render`, following your project's `_quarto.yml` and any `--to`, `-M` or `--profile` you pass.
- [`f03100fa1`](https://github.com/quarto-dev/q2/commits/f03100fa1): `q2 preview --ui editor` shows a `format: typst` document as a PDF in the preview pane and re-renders it as you edit.
- [`286bb6a8c`](https://github.com/quarto-dev/q2/commits/286bb6a8c): In `q2 preview --ui editor`, Download as offers odt, Typst source and PDF alongside docx, pptx and EPUB. Pages in a book can download the whole book or just that chapter, with a notice (`Q-5-48`) if the page isn't part of the book. The Import button now works too, reading docx, odt, rtf, epub and pptx files with your installed pandoc.

### 2026-10-07

- [`75eb053bc`](https://github.com/quarto-dev/q2/commits/75eb053bc): Share links produced by the Quarto Hub MCP server (for example by create_project) now always carry the sync server, file, and project name the app requires, so opening one shows the invite page instead of the "This share link is incomplete" error.

### 2026-10-06

- [`b151baf25`](https://github.com/quarto-dev/q2/commits/b151baf25): In the rich-text editor, the highlight, delete and insert buttons are disabled until text is selected; selecting exactly a marked stretch enables only its own button, and pressing it removes the mark.
- [`4e3a823a8`](https://github.com/quarto-dev/q2/commits/4e3a823a8): Highlighted, deleted and inserted text (`[!! ]`, `[-- ]`, `[++ ]`) is now edited in place in the rich-text editor, with the brackets hidden and the same colors as the rendered marks.
- [`8282647d2`](https://github.com/quarto-dev/q2/commits/8282647d2): Added highlight, delete and insert buttons to the rich-text editor's toolbar, which mark the selected text as an editorial change.

### 2026-10-04

- [`709346482`](https://github.com/quarto-dev/q2/commits/709346482): The "Download as" status panel (its finished message and warnings) and the Render Error popup each have a copy button, so you can copy the text.
- [`9b287020a`](https://github.com/quarto-dev/q2/commits/9b287020a): "Download as" Word now carries your editorial marks as real Word markup: `[++ ]` and `[-- ]` become tracked insertions and deletions, `[!! ]` a highlight, and `[>> ]` a comment (with its author and date: the ones you give, otherwise the name of whoever wrote it and when, taken from the document's history, and "unknown" only when neither is available), including comments on a stretch of text with their replies. PowerPoint downloads show each mark as formatted text.
- [`0cd56d431`](https://github.com/quarto-dev/q2/commits/0cd56d431): Added Import to the Files sidebar, next to "Add asset": choose a Word (.docx), OpenDocument (.odt), RTF, EPUB or PowerPoint (.pptx) file, or drop one anywhere in the hub window, and it is converted to a Quarto document in the browser. A dialog proposes the folder and name and never overwrites (a taken name moves on to "name 2"); the images go into a `name_media` folder beside the document; tracked changes and Word comments become editorial marks; and a report lists anything that could not be carried over. Files up to 25 MB are accepted, the first import fetches the converter (about 16 MB, kept for next time), and files dropped inside a folder or into the "Add asset" dialog are still stored as they are.
- [`0cd56d431`](https://github.com/quarto-dev/q2/commits/0cd56d431): Fixed images in the preview and slides when the image path has a space or other percent-encoded character (for example the `name 2_media` folder an import creates when a name is already taken); previously they showed as broken images.

### 2026-10-03

- [`d73843424`](https://github.com/quarto-dev/q2/commits/d73843424): The PDF preview now keeps two warm pandoc workers ready and lets a newer edit start while an older render finishes, so the preview refreshes in about 270 ms (Chromium) or 320 ms (Safari engine) after the pause in typing instead of about 380 or 580 ms, and a slow render is no longer thrown away when you keep typing. Download as PDF is unchanged.
- [`a0397b781`](https://github.com/quarto-dev/q2/commits/a0397b781): "Download as" now covers books: on a chapter of a book project, Typst, PDF and EPUB offer "Download book as" (every chapter in one file, named after the book, with "Rendering chapter i of N" progress and a "Book downloaded" summary) and "This chapter only"; Word and PowerPoint still download the open chapter, and a page outside the book downloads alone. The menu also gains PowerPoint, EPUB and Typst source, and documents inside a `_quarto.yml` project download.

### 2026-10-02

- [`6d84607ac`](https://github.com/quarto-dev/q2/commits/6d84607ac): A document whose format is `pdf` now previews as a PDF in the preview pane, in a built-in viewer: choose "Show PDF preview" once (the first use fetches about 33 MB), and the PDF recompiles shortly after you stop typing, keeping your page and zoom. If a change breaks the build, the last good PDF stays on screen under an error message.
- [`5e4495cb8`](https://github.com/quarto-dev/q2/commits/5e4495cb8): Added PDF to the "Download as" menu: the document is converted to Typst and compiled to a PDF in the browser, with progress and cancel across both steps and a note that the first PDF fetches about 33 MB of converter and fonts.
- [`5985b2a3b`](https://github.com/quarto-dev/q2/commits/5985b2a3b): Added a "Download as" button to the document top bar: choose Word and the open document is converted to a .docx file in the browser, with a progress panel, a cancel button and a summary of any warnings. A document whose own format is Word shows a click-only "Download Word" button in place of the preview, and formats that cannot be previewed or downloaded disable the button and explain why.

### 2026-09-30

- [`b6795880f`](https://github.com/quarto-dev/q2/commits/b6795880f): Added an end-to-end suite that signs two users in against a real authenticated hub and proves every edit is credited to the right author, two tabs of one account can no longer collide, and documents written before the author-ID transition still show continuous credit.
- [`d2e3773b8`](https://github.com/quarto-dev/q2/commits/d2e3773b8): The Authors overlay and history replay now show one continuous identity for each person across documents edited before and after the author-ID transition — older edits keep their original credit, and the "me" highlight matches your steps from both eras.
- [`9da27a917`](https://github.com/quarto-dev/q2/commits/9da27a917): Your edits now carry a stable per-project author identity that stays credited to you across tabs and devices, and two tabs of the same account editing at once can no longer wedge a document with a duplicate-sequence conflict.

### 2026-09-28

- [`e474421`](https://github.com/quarto-dev/q2/commits/e474421): The browser tab title now returns to "Quarto Hub" after leaving a project, instead of keeping the last-opened file and project name on the project selector.
- [`9fff3e98`](https://github.com/quarto-dev/q2/commits/9fff3e98): Live updates now recover on their own after the computer wakes from sleep or the network changes: the sync connection force-reconnects and open files catch up without a page refresh.
- [`4d1181fd`](https://github.com/quarto-dev/q2/commits/4d1181fd): Math in the preview now renders with KaTeX 0.18.7, which adds `\reflectbox` and `\mapsfrom` and keeps equation tags on an empty final row of an array.

### 2026-09-24

- [`dce0c5a5`](https://github.com/quarto-dev/q2/commits/dce0c5a5): Listing pages whose posts declare a front-matter `image:` (for example the Blog template's `index.qmd`) now render in the preview instead of failing with "output destination ... is not under any allowed root".
- [`3ab4cdc0`](https://github.com/quarto-dev/q2/commits/3ab4cdc0): Menu rows highlight more visibly on hover and for the current keyboard item.
- [`d3a87667`](https://github.com/quarto-dev/q2/commits/d3a87667): The ＋ New menu's Templates and Examples groups now say what they hold, only one group is open at a time, the current item is tinted, and a group stays open while the pointer moves into it.
- [`e4342b12`](https://github.com/quarto-dev/q2/commits/e4342b12): Submenus under ＋ New open to the left when they would otherwise run off the right edge of the window.
- [`8af953fc`](https://github.com/quarto-dev/q2/commits/8af953fc): The ＋ New menu is now grouped into Templates (skeletons: Default, Website, Blog, and a new Presentation deck) and Examples (the welcome tour and the four seeded example projects), each in its own submenu.

### 2026-09-22

- [`0ca6449`](https://github.com/quarto-dev/q2/commits/0ca6449): Upgrade KaTeX to 0.18.5 in the preview and rendered output

### 2026-09-19

- [`32a96ec6`](https://github.com/quarto-dev/q2/commits/32a96ec6): New users now start with an "Examples / Templates" collection: four example projects (Meeting Notes, Website, Article, Presentation) are created on first run as your own editable copies, each ending with a link to the getting started guide.

### 2026-09-18

- [`0c0fcde`](https://github.com/quarto-dev/q2/commits/0c0fcde): Hephaestus plot documents (`.hep`) render live in q2-preview documents and revealjs decks, laid out at the width they get and re-flowing on resize (bd-sxiv2tio)

### 2026-09-17

- [`d0b3994`](https://github.com/quarto-dev/q2/commits/d0b3994): Sync stack moves to automerge-repo 2.6.0-alpha.5: a collection the sync server lacks is reported as "not found" again (rather than "sync unreachable"), and the debug page's document badge shows "unavailable" for docs the server does not have (bd-d08gpqvu)
- [`07b2112`](https://github.com/quarto-dev/q2/commits/07b2112): Upgrade @automerge/automerge to 3.5.0 (bd-d08gpqvu)

### 2026-09-15

- [`267d24f`](https://github.com/quarto-dev/q2/commits/267d24f): Sass cache validates `@import`ed partials, so editing one recompiles the theme instead of serving stale CSS (bd-m3hga05o)
- [`440098e41`](https://github.com/quarto-dev/q2/commits/440098e41): New users go straight from sign-in to their (empty) project list — the project set is created automatically, and the "Create New Project Set" screen is gone; a connection failure shows a Try again card instead
- [`837bba995`](https://github.com/quarto-dev/q2/commits/837bba995): The invite landing cards carry the same disclaimer as the landing page, and the About tab's "More information" now opens with it.
- [`17541e5e1`](https://github.com/quarto-dev/q2/commits/17541e5e1): The quarto-hub.com landing page now carries a disclaimer above the sign-in button: use test data, not real data, and nothing entered in the demo is protected or returned.

### 2026-09-11

- [`80a4e8c5`](https://github.com/quarto-dev/q2/commits/80a4e8c5): The quarto-hub.com landing page now says what Quarto Hub is instead of showing only a sign-in button, every "Learn more" points at the Quarto Hub site and opens in a new tab, and the card reads as raised off the page in dark mode again.

### 2026-09-10

- [`14de97b62`](https://github.com/quarto-dev/q2/commits/14de97b62): The sandboxed preview now validates the sender of every cross-frame message, so other windows can't inject content into the preview or the document.
- [`9f7efd8a9`](https://github.com/quarto-dev/q2/commits/9f7efd8a9): Custom render-components (user TSX overrides) and the code-copy button now work in the sandboxed preview.
- [`0d5967f2a`](https://github.com/quarto-dev/q2/commits/0d5967f2a): The sandboxed preview now supports editor-preview scroll sync, click-to-source navigation, document links, slide navigation, and live editing — matching the standard preview.
- [`0f17a8b2c`](https://github.com/quarto-dev/q2/commits/0f17a8b2c): q2-preview task lists: the checkbox and its item text render on one line again, and loose (blank-line-separated) task items now get checkboxes too
- [`8f2e5802`](https://github.com/quarto-dev/q2/commits/8f2e5802): Comment bubbles in the live preview no longer wrap each block in an extra element, so theme styling of blockquote headings, callout bodies, list items and tabsets now matches the rendered site; bubbles keep their font on slide decks and are slightly larger there
- [`42d91ad9`](https://github.com/quarto-dev/q2/commits/42d91ad9): Draft pages (`draft: true`) now show the "Draft" banner in the live preview, localized like the rendered site

### 2026-09-09

- [`6d0aa438`](https://github.com/quarto-dev/q2/commits/6d0aa438): The live preview now renders every plain document (no `format:` key, or `format: html`) through the q2-preview renderer, the same one `q2 preview` uses, so comments, the Edit pill, Authors, and the printable version are available without opting in; add `format: q2-html-render` to a document to keep the previous full-page HTML preview instead
- [`93b146c`](https://github.com/quarto-dev/q2/commits/93b146c): Edit pill in the document bottom bar turns q2-preview block editing on/off (off makes links plain links); the choice persists
- [`0242ab91`](https://github.com/quarto-dev/q2/commits/0242ab91): Resolving the last comment on a block in the q2-preview no longer leaves an empty bubble behind or a block glow that never clears

### 2026-09-08

- [`113f4a34`](https://github.com/quarto-dev/q2/commits/113f4a34): A collection invite no longer claims "0 files" for a project the sender has never opened locally — those rows now show the project name on its own, since a zero there means the file count simply isn't known yet.
- [`4b8bc49c`](https://github.com/quarto-dev/q2/commits/4b8bc49c): Invite cards now name Quarto Hub on the top line so recipients can see where the link leads, drop the redundant "Join to collaborate on …" line above the Google button, and copying a project's share link fetches its file summary first when one isn't cached — so invites for projects you haven't opened locally no longer arrive with an empty preview.
- [`c2f1a1ef`](https://github.com/quarto-dev/q2/commits/c2f1a1ef): Invite cards now read "<name> invites you to collaborate on …" for both collections and projects, and the "New to Quarto Hub?" explainer is a small footnote with a "Learn more" link below the button rather than a panel above it.
- [`c0a6230e`](https://github.com/quarto-dev/q2/commits/c0a6230e): WASM tests that render now wire the dart-sass VFS importer, since a theme compile failure is a hard error (Q-14-6) instead of a silent fallback to default CSS

### 2026-09-03

- [`6a3e535e`](https://github.com/quarto-dev/q2/commits/6a3e535e): A share link is now presented as an invitation to the whole project rather than to one document: the card says "project invitation", names the project in its call to action, and lists the project's contents in place of the empty ruled-paper thumbnail — which is omitted entirely when the project holds a single file. File counts also read "1 file" rather than "1 files".
- [`ea9b46ec`](https://github.com/quarto-dev/q2/commits/ea9b46ec): Invite cards and the editor welcome banner now render correctly in dark mode — the preview box's dividers were drawn in a light-only brand color, which showed as near-white grid lines on the dark card, and several surfaces were painted with translucent tints.
- [`546fdd37`](https://github.com/quarto-dev/q2/commits/546fdd37): The sandboxed preview bundle is rebuilt from its current sources — math rendering there is back on KaTeX 0.18.4, which a later bundle rebuild had quietly reverted to 0.18.2, and the preview's service worker no longer caches assets for offline use.

### 2026-09-02

- [`ee47e8ec`](https://github.com/quarto-dev/q2/commits/ee47e8ec): Fix `render-components:` custom TSX overrides silently not loading for revealjs presentations.

### 2026-09-01

- [`027b4d15`](https://github.com/quarto-dev/q2/commits/027b4d15): The "People & invite…" item in a collection's actions menu now opens the members and invite popover; previously the click was silently swallowed.
- [`2fe033f6`](https://github.com/quarto-dev/q2/commits/2fe033f6): The projects home header now shows the real Quarto logo instead of a placeholder stacked-bars mark.
- [`40a4a5e2`](https://github.com/quarto-dev/q2/commits/40a4a5e2): Invite cards now say "Join to collaborate on …" above the Google sign-in button when you're signed out, and simply "Open …" when you're already signed in.
- [`f0b5ac14`](https://github.com/quarto-dev/q2/commits/f0b5ac14): Joining a collection invite now lands on the projects home screen with the joined collection at the top, instead of opening a document's editor; the welcome banner appears on the first project you open from that collection.
- [`1b07531b`](https://github.com/quarto-dev/q2/commits/1b07531b): Adding a project to a collection now carries its cached file counts and contributors along, so collection cards and invite previews no longer show "0 files" for a populated project until its next open.
- [`720c263e`](https://github.com/quarto-dev/q2/commits/720c263e): Collection and document invite links now land on a unified invitation card showing who invited you and a preview of what you're joining, with one click to join or open; document links no longer open the editor silently, joining uses your Google identity instead of a name form, and a one-time welcome banner orients you in the editor.
- [`e7f9fcc2a`](https://github.com/quarto-dev/q2/commits/e7f9fcc2a): Images and theme fonts now load correctly in the sandboxed preview, including same-named images in different folders and pictures in subdirectories.
- [`5684cfead`](https://github.com/quarto-dev/q2/commits/5684cfead): The `q2-sandboxed-preview` format now renders documents with the real preview renderer (headers, paragraphs, math, code highlighting, theme CSS) instead of the placeholder box view.
- [`a4c3fb9c`](https://github.com/quarto-dev/q2/commits/a4c3fb9c): The experimental branch bar's Merge button now uses the app's standard accent color in both themes, and its branch-name input shows the standard keyboard focus ring.
- [`41da392c`](https://github.com/quarto-dev/q2/commits/41da392c): Branch chips in the experimental branch bar now activate on click and via the keyboard, and deleting a branch no longer also switches to it.
- [`e4a72819`](https://github.com/quarto-dev/q2/commits/e4a72819): Math rendering upgraded to KaTeX 0.18.4 everywhere — the sandboxed preview bundle, the hub client, and the CDN link rendering emits for `html-math-method: katex` stay aligned on one version.

### 2026-08-31

- [`1bb90e78`](https://github.com/quarto-dev/q2/commits/1bb90e78): Pressing Enter in the New File dialog no longer reopens the dialog after creating the file, and pressing Enter on its Cancel button no longer creates the file.
- [`ccaa8cc9`](https://github.com/quarto-dev/q2/commits/ccaa8cc9): Math rendering now uses KaTeX 0.18.2 everywhere — the sandboxed preview bundle, the hub client, and the CDN link rendering emits for `html-math-method: katex` were all realigned onto one version.
- [`ec152307`](https://github.com/quarto-dev/q2/commits/ec152307): The "opening…" label beside a project name now uses a writing-direction-aware offset, so it will sit on the correct side under right-to-left languages.

### 2026-08-28

- [`6f2ca7ff`](https://github.com/quarto-dev/q2/commits/6f2ca7ff1): The keyboard focus ring in dark mode is now clearly visible on every surface — it was previously too close in color to dark backgrounds to see on dialogs and cards.
- [`99846282`](https://github.com/quarto-dev/q2/commits/99846282b): More text now meets WCAG AA contrast in both themes — error and warning text in the editor's diagnostics banner, preview status line, and render-error overlay; teal accent text in menus, buttons, and the join screen; links and outline buttons in dark-mode dialogs; and the replay attribution pill's hover state.
- [`7308c973`](https://github.com/quarto-dev/q2/commits/7308c9730): Buttons, status messages, and muted label text throughout the app now meet WCAG AA contrast guidelines in both themes — primary actions use a darker teal, danger buttons a deeper red, and status/warning/success text uses purpose-built shades — and the accessibility baseline is now completely clean (zero accepted violations).
- [`0c08f15d`](https://github.com/quarto-dev/q2/commits/0c08f15d4): The dev-harness test suite now runs against the production bundle (about 10x faster in CI), and the dev-harness code is no longer included in production builds or the preview app embedded in the q2 binary.
- [`4c137558`](https://github.com/quarto-dev/q2/commits/4c137558b): Fixed a test-harness race that could stall app boot on a fresh profile — the cause of the intermittent beforeEach timeouts in CI.
- [`5599a22d`](https://github.com/quarto-dev/q2/commits/5599a22d): The dev-harness test suite no longer floods CI logs with connection-refused proxy errors — the dev server now skips the hub proxy entirely when no hub is running.
- [`28afc1e1`](https://github.com/quarto-dev/q2/commits/28afc1e1): The inline diff in the connection-status dialog now highlights deleted and inserted text with the app's Posit red and green tints instead of off-palette colours.
- [`5e7278cf`](https://github.com/quarto-dev/q2/commits/5e7278cf): Setup screens are easier to read in dark mode — the tagline and backup-hint text, and the red error banner shown when the sync server can't be reached during migration, now meet contrast guidelines.

### 2026-08-27

- [`ff9896c7`](https://github.com/quarto-dev/q2/commits/ff9896c7): The changelog and more-info viewer now follows the app's colour scheme — in dark mode the text is readable light-on-dark (and links use the app's blue) instead of near-invisible dark text on the dark dialog.
- [`e3a86d05`](https://github.com/quarto-dev/q2/commits/e3a86d05): Small-window header tidied up: at the smallest widths the view-mode switcher is hidden (the Preview button covers switching) and Share + Preview stay as plain buttons instead of a "..." menu. The sidebar toggle is now a grey chip in the sidebar's own colour, clearly separate from the title-bar buttons, and the switch-project icon is teal to mark it as the way out to your projects.
- [`38922590`](https://github.com/quarto-dev/q2/commits/38922590): A sidebar toggle button now sits at the left of the editor header at every window size — click it to hide or show the sidebar (in narrow windows it opens the sidebar as an overlay drawer). The button is muted grey so it reads as sidebar chrome, not a title-bar action.
- [`c5c5f23d`](https://github.com/quarto-dev/q2/commits/c5c5f23d): Corners are now consistent across the app — buttons, menus, cards, and dialogs share one radius scale (buttons and cards are slightly rounder).
- [`b95d5e18`](https://github.com/quarto-dev/q2/commits/b95d5e18): Narrow windows now get a designed layout: the sidebar becomes an overlay drawer (open it from the new header button, dismiss with Escape or by clicking outside), split view collapses to the editor when the window is too narrow for two panes, and the header's Share and Preview actions move into a "More actions" menu.
- [`0c751c75`](https://github.com/quarto-dev/q2/commits/0c751c75): The projects home now shows a skeleton of the page while projects load (instead of a spinner), and empty states ("No projects yet", "No files yet") gained a guiding icon.
- [`c552ff92`](https://github.com/quarto-dev/q2/commits/c552ff92): Dialogs, menus, tooltips, and toasts now animate in with a quick, subtle fade/rise — all motion respects your system's reduced-motion setting.
- [`b7f32163`](https://github.com/quarto-dev/q2/commits/b7f32163): Buttons now respond to being pressed (a small darken on click), and hover states share one consistent timing.
- [`00e57708`](https://github.com/quarto-dev/q2/commits/00e57708): Outline panel icons (headers, code cells, functions) and the replay drawer's "you" chip now use Posit brand colors instead of off-palette ones.
- [`e0e2d2bbc`](https://github.com/quarto-dev/q2/commits/e0e2d2bbc): Paste images directly into the source editor — Cmd/Ctrl-V with an image on the clipboard (a screenshot, a copied image, or a copied image file) uploads it next to the current document under an automatic content-based name and inserts the image reference at the cursor, with no dialog; selected text becomes the alt text. Text pastes and text-plus-image pastes (like spreadsheet cells) behave exactly as before, and SVG files still go through the upload dialog.
- [`e279bc9c9`](https://github.com/quarto-dev/q2/commits/e279bc9c9): `local-prod:nginx` now accepts `--port` like plain `local-prod`, and starts correctly when `OIDC_CLIENT_ID` in your shell enables hub auth — the readiness check previously failed on the hub's 401 even though the hub was up.

### 2026-08-26

- [`ca959a67`](https://github.com/quarto-dev/q2/commits/ca959a67): Comment bubbles now render comments richly — emphasis, inline code, quotes, links (external links open in a new tab, document links navigate the preview), and images (clamped to the bubble). Content that has no sensible bubble form, like nested editorial marks, shows an explicit "unsupported content" chip instead of rendering incorrectly.
- [`00e0617a`](https://github.com/quarto-dev/q2/commits/00e0617a): Comment bubbles now show the comment's full text — quoted words, emphasis, and inline code inside a comment were previously dropped from the bubble.
- [`20fa2ba9a`](https://github.com/quarto-dev/q2/commits/20fa2ba9a): Small and narrow windows now degrade gracefully: dialogs cap their height and scroll internally instead of clipping their buttons, menus and popovers never exceed the window width, the projects-home header and editor header wrap onto two rows, and project names in the list keep a readable minimum width instead of being squeezed away.
- [`83c818f5c`](https://github.com/quarto-dev/q2/commits/83c818f5c): Failed loads now offer a working retry — a project list that fails to load or a project that fails to open shows "Try again", and a failed renderer boot offers Reload. Loading screens show a proper spinner instead of bare text.
- [`83c818f5c`](https://github.com/quarto-dev/q2/commits/83c818f5c): The app now honors the system "reduce motion" accessibility setting, collapsing all transitions and animations throughout.
- [`7a7398200`](https://github.com/quarto-dev/q2/commits/7a7398200): Copy cleanup across the app chrome: consistent sentence case ("Copy link", "Share project"), proper ellipsis characters, and one verb per concept — the sidebar's asset button is now "Add asset", matching the dialog it opens.
- [`7a7398200`](https://github.com/quarto-dev/q2/commits/7a7398200): The About tab gains a Keyboard Shortcuts reference listing every shortcut in the app.
- [`7a7398200`](https://github.com/quarto-dev/q2/commits/7a7398200): Every interactive control now shows a visible focus ring when navigated by keyboard, and Windows High Contrast mode keeps visible boundaries on buttons, menus, dialogs, and notifications.
- [`7a7398200`](https://github.com/quarto-dev/q2/commits/7a7398200): The file tree is fully keyboard-operable: Tab moves into it once, arrow keys/Home/End navigate, folders expand and collapse with the arrow keys, typing a name jumps to it, Enter opens, and Shift+F10 opens the row's actions menu. Search results work the same way.
- [`1ccb9cc99`](https://github.com/quarto-dev/q2/commits/1ccb9cc99): All project-list dialogs (new project, rename, duplicate, connect/import, and friends) now share the accessible dialog chrome: Escape closes, Tab stays inside the dialog, and focus returns to the button that opened it.
- [`1ccb9cc99`](https://github.com/quarto-dev/q2/commits/1ccb9cc99): Tooltips are now styled and keyboard-accessible throughout — hover shows them after a short delay, keyboard focus shows them immediately, and Escape dismisses.
- [`1ccb9cc99`](https://github.com/quarto-dev/q2/commits/1ccb9cc99): File rows in the sidebar gain a visible ⋯ actions button (on hover or keyboard focus), and all menus are now fully keyboard-operable: arrow keys, Home/End, type-ahead, submenus, and Escape.

### 2026-08-25

- [`d124b72f`](https://github.com/quarto-dev/q2/commits/d124b72f): The comment-display toggle in the bottom bar now shows a count badge with the number of outstanding comments on the current document, so you can see at a glance whether a page has open comments without scanning it.

### 2026-08-22

- [`0de96cd7a`](https://github.com/quarto-dev/q2/commits/0de96cd7a): Clicking in either preview pane now lines the source editor up with what you clicked: the first line of that block's source sits at the same height on screen as the block itself, so the two panes read side by side. Previously the q2-preview did nothing at all when you clicked a block, and the HTML preview scrolled your line to the middle of the editor. Selecting text that came from an included file also no longer moves your cursor to an unrelated line of the file you are editing.

### 2026-08-21

- [`837de60b`](https://github.com/quarto-dev/q2/commits/837de60b): Fix deleted projects reappearing on the next page load — deleting a project now records a tombstone that syncs with the project set, so the on-load reconciler purges the stale local copy instead of resurrecting it, on every browser.

### 2026-08-19

- [`6ddab98b`](https://github.com/quarto-dev/q2/commits/6ddab98b): Fix the hub app getting stuck on old versions (GH #447) — the app now checks for updates hourly and whenever a backgrounded tab is revisited, hidden tabs reload themselves onto the new version automatically, and visible tabs get an "Update available" toast with a Reload button instead of being reloaded mid-edit. Offline caching is slimmer too: the install-time cache drops from about 56 MB to about 14 MB because the WASM parser, Monaco editor workers, and the sass compiler now live in on-demand caches, so updates are far less likely to fail to install.
- [`b62746e7`](https://github.com/quarto-dev/q2/commits/b62746e7): Sidebar cleanup — the Project tab no longer duplicates the header's switch-project button, Screenshot Preview moves from Settings to the Project tab next to Export ZIP, the Settings tab drops its Editor/Preview section headings so the toggles read as one flat list, and the Files header's New, Upload, and Print actions become equal-width icon buttons that always share one row (Print last).
- [`e71b1ac5`](https://github.com/quarto-dev/q2/commits/e71b1ac5): WCAG 2.2 accessibility pass — dialogs are announced as dialogs with titles, Tab stays inside an open dialog and focus returns to the button that opened it, a "Skip to main content" link leads the tab order, view-toggle and dialog close buttons meet the 24px minimum target size, and keyboard focus is always visible.
- [`63f2a178`](https://github.com/quarto-dev/q2/commits/63f2a178): Tint the editor file sidebar with the same posit-blue alpha family as the other editor bars, so it no longer reads neutral gray next to them.

### 2026-08-18

- [`a8944df3`](https://github.com/quarto-dev/q2/commits/a8944df3): Fix the `q2-sandboxed-preview` pane in dark mode — its document paints no background of its own, so the newly theme-following preview pane turned its canvas dark and hid the text; the iframe now keeps a light canvas in both themes.
- [`af0161a5`](https://github.com/quarto-dev/q2/commits/af0161a5): Align the editor UI with the projects-home visual language — white surfaces with hairline borders in light mode, a desaturated slate ramp in dark mode, teal primary actions, blue secondary links, and soft error treatments replace the filled blue-gray chrome and off-brand indigo/purple accents.
- [`510b3ae7`](https://github.com/quarto-dev/q2/commits/510b3ae7): q2-preview render components now receive headings wrapped in section Divs, matching the rest of the pipeline; the bundled `kanban_rc.jsx` sample and the component README were updated to read that shape.

### 2026-08-14

- [`9b60bbe2`](https://github.com/quarto-dev/q2/commits/9b60bbe2): Keep the WASM-driven theme/SASS cache in memory during `q2 preview` sessions (viewer and editor alike), so preview origins leave no IndexedDB databases behind at all.
- [`f2db6bce`](https://github.com/quarto-dev/q2/commits/f2db6bce): Keep all browser storage in memory for `q2 preview --ui editor` sessions, so each ephemeral preview origin no longer accumulates a stale IndexedDB document cache and project entries; reloading the editor now rebuilds the session from the preview server's boot config.

### 2026-08-12

- [`e5769e5b`](https://github.com/quarto-dev/q2/commits/e5769e5b): Bump the samod sync library to 0.13.0 and the JS automerge package to 3.4.1.

### 2026-08-09

- [`6ffe5211`](https://github.com/quarto-dev/q2/commits/6ffe5211): The ephemeral-session banner's config fetch now retries once on a transient network failure, so a dropped first request (for example a `--join` guest's tunnel mid-handshake) no longer hides the banner for the whole session.
- [`4111452f`](https://github.com/quarto-dev/q2/commits/4111452f): The editor shows a persistent "Ephemeral session — edits won't be saved to disk" banner when the serving `q2 preview` was started without `--allow-edit`; guests of a shared session see it too.
- [`bcfbb47f`](https://github.com/quarto-dev/q2/commits/bcfbb47f): `q2 preview --ui editor` boots skip the project-set setup and migration screens and land straight in the previewed document.
- [`9dfce50e`](https://github.com/quarto-dev/q2/commits/9dfce50e): `q2 preview --ui editor` serves the full collaborative editor (Monaco, file sidebar, live preview pane) from the preview server, to the host and any `--join` guests alike.

### 2026-08-07

- [`279d7e5e`](https://github.com/quarto-dev/q2/commits/279d7e5e): `.md` files are now first-class source files: they sync into hub projects, get live preview, outline, folding, diagnostics, and qmd highlighting in the editor, and cross-document links into `.md` pages navigate like `.qmd` ones.

### 2026-08-04

- [`2c21233c`](https://github.com/quarto-dev/q2/commits/2c21233c): Importing a project list now shows the projects immediately — previously "Imported 30 project(s)" displayed nothing until the page was reloaded.
- [`2c21233c`](https://github.com/quarto-dev/q2/commits/2c21233c): The project-list export now includes your collections, and importing it restores them — the file records each collection's synced-document pointer, so an import re-joins the collection and its name and membership sync back automatically.

### 2026-08-03

- [`bd8f5206`](https://github.com/quarto-dev/q2/commits/bd8f5206): The session-expiry re-check now schedules only from the server-reported expiry; `/auth/me` gained a `credential` field distinguishing sliding sessions from fixed-expiry Bearer tokens, and the obsolete 1-hour fallback lifetime was removed.

### 2026-07-30

- [`9e65fcdc`](https://github.com/quarto-dev/q2/commits/9e65fcdc): `quartoDebug.openServerInspector()` embeds the standalone Automerge debugger next to the editor, pre-pointed at the current project, so the sync server's view of a document can be compared against the editor's own.
- [`12412aba`](https://github.com/quarto-dev/q2/commits/12412aba): `quartoDebug.openInspector()` opens a live inspector panel inside the editor — document viewer, sync status, presence, consistency doctor, and message log over the session's own synced state (loaded on demand, never part of the normal page load).
- [`41432f73`](https://github.com/quarto-dev/q2/commits/41432f73): The console debug API gained `quartoDebug.am.doctor()` — a one-call cross-layer consistency check (editor text vs synced document vs virtual filesystem) — and `quartoDebug.am.messages()`, which observes the editor's own sync-protocol traffic.
- [`1d30f39a`](https://github.com/quarto-dev/q2/commits/1d30f39a): The console debug API (`window.quartoDebug`) gained an `am` namespace for inspecting the live Automerge state (documents, heads, history, sync status, presence), plus a `help()` guide covering the whole API.
- [`d947fab2`](https://github.com/quarto-dev/q2/commits/d947fab2): Joining a shared collection now explains what actually went wrong — expired sign-in, no connection, or a collection missing from the sync server — instead of a cryptic "Document is unavailable", and a slow connection no longer makes the join fail spuriously.
- [`047903c3`](https://github.com/quarto-dev/q2/commits/047903c3): The out-of-date sign-in message no longer asks you to reload the page, which the app's cached bundle would have ignored; it now tells you the app is updating and to try again in a few minutes.
- [`d2582ed9`](https://github.com/quarto-dev/q2/commits/d2582ed9): A failed sign-in now says what actually went wrong — an interrupted sign-in asks you to try again, an out-of-date app says it is out of date, and only a genuinely refused account is told it is not authorized.

### 2026-07-29

- [`d866c6ae`](https://github.com/quarto-dev/q2/commits/d866c6ae): New projects can now be created from a Blog template — a listing home page, two starter posts with images, an about page, and an RSS-ready configuration.

### 2026-07-28

- [`807fd96c`](https://github.com/quarto-dev/q2/commits/807fd96c): Signing in with Google is now tied to the specific sign-in you started, so a copied Google token can no longer be used to open a session on your behalf.
- [`9a673bbc`](https://github.com/quarto-dev/q2/commits/9a673bbc): Sign-in sessions are now stored in a host-locked browser cookie (`__Host-`), which a neighbouring subdomain cannot plant or overwrite. You will be asked to sign in once more after this update.

### 2026-07-27

- [`d419d32`](https://github.com/quarto-dev/q2/commits/d419d32): Opening a document now connects to the live document straight away, so the connection indicator no longer briefly shows "Offline" before switching to "Online" on a normal connection.
- [`2b6091d8`](https://github.com/quarto-dev/q2/commits/2b6091d8): The project selector avatar now shows your profile picture when signed in, instead of a plain initials circle.
- [`e73786ed`](https://github.com/quarto-dev/q2/commits/e73786ed): When a signed-in session definitively ends (you sign out everywhere, or it reaches its 30-day maximum), the app now returns you to the sign-in screen instead of trying to silently re-authenticate through Google One Tap; day-to-day sessions still renew invisibly while you keep using the app.

### 2026-07-24

- [`ee905592`](https://github.com/quarto-dev/q2/commits/ee905592): Signed-in sessions now stay alive as long as you keep using the app — the hub issues its own sliding session (7-day idle timeout, 30-day maximum) instead of expiring hourly with the Google token, so work no longer stalls on environments where Google One Tap is blocked. The app quietly confirms the session once an hour while connected.

### 2026-07-23

- [`79f3d808`](https://github.com/quarto-dev/q2/commits/79f3d808): New-project scaffolds upgraded: website projects now include an About page, a starter stylesheet, and a navbar wired to the site title (previously the title was placed where the website pipeline never read it); default projects gain a starter document. Shared with the new `q2 create` CLI command, so projects created in the hub and on the command line match.
- [`9d6a764f`](https://github.com/quarto-dev/q2/commits/9d6a764f): The code editor is now bundled with the app instead of being fetched from a CDN when a project opens — the source pane no longer sticks at "Loading..." on slow or blocked networks, and it works fully offline.
- [`21142631`](https://github.com/quarto-dev/q2/commits/21142631): Fixed a race where opening a project sometimes showed a working preview but a blank source editor until refresh — content that arrived while the editor was still initializing is now synced into it as soon as it mounts.

### 2026-07-22

- [`6346c2c0`](https://github.com/quarto-dev/q2/commits/6346c2c0): UI exploration (branch only): the projects home's dark mode is darker and less saturated (the old navy made the Connect/Import button hard to read), right-clicking a project opens the same menu as its ⋯ button, and every collection header has a sort button (newest / oldest / A to Z).

### 2026-07-21

- [`5852d0ee`](https://github.com/quarto-dev/q2/commits/5852d0ee): Task lists render as real checkboxes in the preview, and in edit-enabled sessions clicking a checkbox updates the document source (`[ ]` to `[x]` and back). Clicking the item's text still opens the block editor without toggling the box.

### 2026-07-20

- [`4202d342`](https://github.com/quarto-dev/q2/commits/4202d342): Mermaid diagrams: a fenced code block marked `mermaid` now renders as a live diagram in the preview (both regular documents and revealjs slides), with a readable error box when the diagram source fails to parse. The diagram library loads on demand from the jsdelivr CDN, so diagram-free documents load no extra code.

### 2026-07-17

- [`4aabfdaa`](https://github.com/quarto-dev/q2/commits/4aabfdaa): Dates in the preview title block are now formatted like the rendered site: `date` and `date-modified` render in a readable long form (e.g. "July 1, 2026") by default, honor the `date-format` option (named styles like `medium` or format strings like `MMM D, YYYY`), and support the `today`, `now`, and `last-modified` keywords.
- [`25b8c870`](https://github.com/quarto-dev/q2/commits/25b8c870): The preview honors `title-block-style`: `none` shows the minimal Pandoc-style title block (plain title, author, and date lines with no styled layout), matching the rendered site; `plain` keeps the standard structure.

### 2026-07-16

- [`7907d35b`](https://github.com/quarto-dev/q2/commits/7907d35b): The preview supports title-block banner mode, matching the rendered site: with `title-block-banner` set, the title (plus subtitle, description, and category chips) renders in a full-width colored banner above the content area, with the author/date metadata grid below it.
- [`d9ff92af`](https://github.com/quarto-dev/q2/commits/d9ff92af): The preview title block now renders the complete metadata grid, matching the rendered site: category chips under the title, the `description`, "Modified" (`date-modified`) and "Doi" (linked to doi.org) entries, and a trailing "Keywords" block; `title-block-categories: false` hides the chips.

### 2026-07-15

- [`64ba0e38`](https://github.com/quarto-dev/q2/commits/64ba0e38): Dropping an image into the editor now defaults the upload to the current document's folder and inserts a correctly relativized path (e.g. `![](../photo.png)`), instead of uploading to the project root with a broken document-relative reference; sidebar drags into a subdirectory document are fixed the same way.
- [`633ab60f`](https://github.com/quarto-dev/q2/commits/633ab60f): Structured authors now render fully in the preview title block, matching the rendered site: authors with affiliations appear in a two-column Authors/Affiliations grid, names link to the author's `url` with degrees shown after the name, and email and ORCID entries render as icon links.
- [`faae3684`](https://github.com/quarto-dev/q2/commits/faae3684): The preview's title block now matches the rendered site's Quarto-1-style markup — multiple authors each get their own line under a pluralized "Authors" heading (structured author lists no longer render as garbage), a date without an author shows its "Published" entry, and the `author-title` / `published-title` / `abstract-title` options are honored.
- [`3992e45d`](https://github.com/quarto-dev/q2/commits/3992e45d): UI exploration (branch only): opening a project on a local hub without sign-in now records you as a contributor, so collection avatar chips fill in during local testing instead of staying empty.
- [`3992e45d`](https://github.com/quarto-dev/q2/commits/3992e45d): UI exploration (branch only): the Automerge debugger now opens against an auth-disabled local hub and lists every collection as its own named synced document, instead of showing only a single project set.
- [`3992e45d`](https://github.com/quarto-dev/q2/commits/3992e45d): UI exploration (branch only): project cards fade their hover action icons (peek, fork, menu) beneath long titles so they no longer overlap the text, and the empty-state now reads "Everything is in a collection".

### 2026-07-13

- [`3fc6e610`](https://github.com/quarto-dev/q2/commits/3fc6e610): Editing a block in the preview now uses one pop-up toolbar — the rich/plain switch is a Markdown-mark icon on it, the toolbar appears for every editable block (code chunks included), and the type/nesting breadcrumb folds into it, replacing the cut-off left-margin "Editing…" label and the separate floating breadcrumb.

### 2026-07-10

- [`a2391089`](https://github.com/quarto-dev/q2/commits/a2391089): UI exploration (branch only): projects can be duplicated from the projects home (project menu → Duplicate) — the copy gets all files, the name "(copy)", and the same collection as the original.
- [`02095b9a`](https://github.com/quarto-dev/q2/commits/02095b9a): UI exploration (branch only): the Peek preview no longer repeats Rename/Open/Remove (those are in the ⋯ menu) — it's a read-only preview with just a Refresh action.
- [`f0ce3a31`](https://github.com/quarto-dev/q2/commits/f0ce3a31): UI exploration (branch only): Peek is now a magnifying-glass icon next to the fork icon on each project — hover it to get a floating preview of the project (files, who's joined), instead of a menu item.
- [`214d62e4`](https://github.com/quarto-dev/q2/commits/214d62e4): UI exploration (branch only): author chips on shared collections now accumulate instead of overwriting — when a second person opens a shared project, both show as authors rather than the latest editor replacing the previous one.
- [`7a7dafdf`](https://github.com/quarto-dev/q2/commits/7a7dafdf): UI exploration (branch only): project cards no longer show placeholder "authors" — a new file starts with just you, and cards show the real people who've opened the project.
- [`645d5b53`](https://github.com/quarto-dev/q2/commits/645d5b53): UI exploration (branch only): opening a collection invite in a browser that already had a project no longer shows a confusing "migrate your project list" screen — it shows the invitation and quietly folds any existing project into your list.
- [`85108dde`](https://github.com/quarto-dev/q2/commits/85108dde): UI exploration (branch only): fixed a just-joined collection not appearing when your own project list was still empty.
- [`19c69ff3`](https://github.com/quarto-dev/q2/commits/19c69ff3): UI exploration (branch only): collections are now real synced documents rather than a per-browser list — they sync across your browsers, sharing one genuinely gives collaborators access, and a project can live in more than one collection ("Add to collection"). Existing collections migrate automatically on first load.
- [`a997d3fb`](https://github.com/quarto-dev/q2/commits/a997d3fb): UI exploration (branch only): duplicating a project now opens a dialog to rename the copy and pick its collection, and a fork button appears on hover on every project card and row.
- [`3e3e1495`](https://github.com/quarto-dev/q2/commits/3e3e1495): UI exploration (branch only): project cards now show real file counts, facepiles show the actual people seen on a project once you've opened it, and Peek is available on every project — opening instantly with the cached file list, plus a refresh that fetches details for projects never opened on this device.
- [`60abc1db`](https://github.com/quarto-dev/q2/commits/60abc1db): UI exploration (branch only): fixed "New collection" doing nothing in some browsers — creating and renaming collections now use proper dialogs, and remove/leave/delete confirmations are in-app dialogs instead of native popups.

### 2026-07-09

- [`d31e6118`](https://github.com/quarto-dev/q2/commits/d31e6118): Quoted text in the rich-text editor now appears as ordinary editable quote characters (straight `"…"` or `'…'`) instead of a non-editable pill, so you can edit inside quotes; formatting inside a quote (bold, italic) still renders live.
- [`52c92f94`](https://github.com/quarto-dev/q2/commits/52c92f94): UI exploration (branch only): projects can be downloaded as a ZIP straight from the projects home (project menu → "Download as ZIP") without opening them; the avatar-menu backup entries are now named "Export/Import project list (JSON)".
- [`1c447eea`](https://github.com/quarto-dev/q2/commits/1c447eea): UI exploration (branch only): moving a project out of a collection that's shared with other people now asks for confirmation ("you're changing other people's view of this collection"), with a "Don't show this again" opt-out. Private collections are unaffected.
- [`dbd1bc44`](https://github.com/quarto-dev/q2/commits/dbd1bc44): UI exploration (branch only): every collection header now shows avatar chips — dimmed and just you while private, glyph plus member facepile when shared. Clicking the chips opens the members popover; for a private collection, copying the invite link is what turns sharing on.
- [`b379c89d`](https://github.com/quarto-dev/q2/commits/b379c89d): UI exploration (branch only): "shelf" is now called "collection" everywhere — menus, dialogs, and invite links. Existing arrangements carry over automatically.

### 2026-07-08

- [`71b6c585`](https://github.com/quarto-dev/q2/commits/71b6c585): UI exploration (branch only): shelves can be explicitly shared — a people glyph and member facepile appear on shared shelves, opening a members popover with an invite link. Invite links carry the shelf's projects, so joining from another browser delivers them for real; a brand-new browser skips setup and is asked only for a name and cursor color. Membership itself is still local mock data.

### 2026-07-07

- [`0f338475`](https://github.com/quarto-dev/q2/commits/0f338475): UI exploration (branch only): project cards, shelf headers, and the Peek popover show collaborator facepiles (colored initial disks). Collaborators are mock data for now — real attribution needs automerge-history plumbing.
- [`1a37f9eb`](https://github.com/quarto-dev/q2/commits/1a37f9eb): UI exploration (branch only): projects can be dragged between shelves and the unshelved list, with the drop target highlighted while dragging.
- [`389af46b`](https://github.com/quarto-dev/q2/commits/389af46b): UI exploration (branch only): a shelves-based full-page projects home replaces the project-selector modal — search with Cmd+K, personal shelves to group projects, streamlined New/Connect/Import dialogs, and an avatar menu holding identity, cursor color, device linking, and JSON backup. An avatar-menu item switches back to the classic UI.
- [`4af08ef3`](https://github.com/quarto-dev/q2/commits/4af08ef3): Dragging a text selection in the preview now opens the rich-text editor with that selection already active (so Bold/Italic/Link apply immediately); a selection dragged across multiple blocks no longer opens an editor, keeping the selection available for copying.
- [`6cfc098f`](https://github.com/quarto-dev/q2/commits/6cfc098f): Raised the service-worker precache size limit so the (now about 37 MB) WASM module is cached again for offline use, and to stop continued WASM growth from breaking the production build.

### 2026-07-06

- [`5aa3ee0a`](https://github.com/quarto-dev/q2/commits/5aa3ee0a): Added an "Open printable version" (🖨 Print) button to the Files panel — it opens a standalone, self-contained copy of the current document (or slide deck) in a new tab so you can Print / Save-as-PDF with correct pagination, working around the broken in-frame print behavior.
- [`550aaeb8`](https://github.com/quarto-dev/q2/commits/550aaeb8): Fixed a rich-text editor bug where committing with Cmd/Ctrl+Enter while text was selected (for example, select-all then bold) could delete the block's content.

### 2026-07-01

- [`0b13dbcb`](https://github.com/quarto-dev/q2/commits/0b13dbcb): The preview's code-execution controls are now a single status line — executor status, "showing executed output", and the Run/Re-run and Clear-results buttons share one bar instead of stacking as two.
- [`465f41d2`](https://github.com/quarto-dev/q2/commits/465f41d2): The preview now shows executed code output for **regular documents** (the default `format: html`, including website pages), not only documents with `format: q2-preview` — so after running a document via a connected `q2` executor you see the results in the normal preview without changing the format.
- [`76a01167`](https://github.com/quarto-dev/q2/commits/76a01167): When a `q2` client is online to execute the project's code, documents with executable cells now show a **Run** button in the preview — click it to run the code on the connected machine and see the executed output; the button reflects progress ("Executing…"), errors, and when the code has changed since the last run.

### 2026-06-30

- [`42fa84de`](https://github.com/quarto-dev/q2/commits/42fa84de): The live preview now shows recorded code-execution output (when a project has it) instead of raw `{r}`/`{python}` source, and a "Clear results" control lets you remove that output for the document (and all collaborators) when you want a clean source view.
- [`21be266a`](https://github.com/quarto-dev/q2/commits/21be266a): Downloaded project ZIPs now use relative paths nested under a single project-name folder (e.g. `Demo-Playground/index.qmd`) instead of absolute paths — `unzip` no longer warns about "stripped absolute path spec" and the archive extracts into one tidy directory.

### 2026-06-25

- [`d6066dc9`](https://github.com/quarto-dev/q2/commits/d6066dc9): The editing toolbar (and breadcrumb navigator) no longer gets cut off when you edit the very first block of a document with no title — it now flips below the block when there isn't room above.
- [`15b9287c`](https://github.com/quarto-dev/q2/commits/15b9287c): The block-hierarchy navigator (◀ Dv ¶ ▶) now sits inline to the right of the rich-text formatting buttons instead of overlapping them, and `q2 preview --allow-edit` shows the navigator by default (matching the hub editor).

### 2026-06-24

- [`0ccf989a`](https://github.com/quarto-dev/q2/commits/0ccf989a): The editor no longer auto-inserts a second backtick — typing `` ` `` at the end of a word to close inline code now adds just one backtick instead of two (selecting a word and typing `` ` `` still wraps it).
- [`a6f16a1e`](https://github.com/quarto-dev/q2/commits/a6f16a1e): The live preview now opens paragraphs and headings in a rich-text (WYSIWYG) editor by default — click to edit formatted text instead of raw markdown. Toggle it off under Settings → "Rich-text editor"; other block types continue to use the plain text editor.
- [`79ea2831`](https://github.com/quarto-dev/q2/commits/79ea2831): Fixed italic/emphasis text rendering upright in the preview — reveal.js's global CSS reset was leaking onto every document and zeroing `font-style` on `<em>`/`<i>`/`<cite>`; it is now scoped to slide decks only.
- [`160c6607`](https://github.com/quarto-dev/q2/commits/160c6607): The AST preview (q2-preview) now keeps editor↔preview scroll in sync — moving the cursor scrolls the preview to that block, and scrolling the preview tracks back to the editor.

### 2026-06-23

- [`9a48dd86`](https://github.com/quarto-dev/q2/commits/9a48dd86): Added full-text search to the file sidebar — type in the search box to find files in the open project by content (with highlighted match snippets) and click a result to open it.

### 2026-06-22

- [`f4e2c25e`](https://github.com/quarto-dev/q2/commits/f4e2c25e): Slide and AST previews now restyle live when a sibling config file changes — editing `_brand.yml` (or `_quarto.yml`) in another window recompiles the deck's theme without a page reload, matching the HTML preview.
- [`5b45e8be`](https://github.com/quarto-dev/q2/commits/5b45e8be): RevealJS decks in the live editor keep cursor↔slide navigation in sync with the preview now that they render through the shared preview pipeline — moving the cursor scrolls the deck to that slide, and navigating the deck tracks back.
- [`70f5cb4c`](https://github.com/quarto-dev/q2/commits/70f5cb4c): RevealJS slides in the live editor now apply the document's compiled Quarto reveal theme — matching `quarto preview` and `quarto render` — instead of reveal.js's stock white theme (uppercase headings, centered content).

### 2026-06-19

- [`de037126`](https://github.com/quarto-dev/q2/commits/de037126): Inline block editing in the live preview pane. Click any block — a paragraph, heading, list item, div, or blockquote — to edit it in place, with the surrounding page layout staying put while you type. A breadcrumb "nesting cursor" moves the edit focus into and out of nested blocks (click a breadcrumb level, or use a keyboard chord), and a small status indicator shows whether each edit was saved, changed nothing, or hit an error. Enabled by default.

### 2026-06-17

- [`744c6ed1`](https://github.com/quarto-dev/q2/commits/744c6ed1): Editor `.qmd` syntax highlighting now appears immediately on file open, instead of after a brief debounce.
- [`13c5b98b`](https://github.com/quarto-dev/q2/commits/13c5b98b): The Monaco editor now syntax-highlights `.qmd` files via tree-sitter — qmd structure, frontmatter YAML, and code-cell interiors (comments and link/image brackets included) — driven by the same highlighter as the render path.

### 2026-06-16

- [`ff31c8ea`](https://github.com/quarto-dev/q2/commits/ff31c8ea): RevealJS presentations now apply their configured theme through Quarto's SCSS theme system on reveal.js 6, instead of always rendering the white theme.
- [`37061765`](https://github.com/quarto-dev/q2/commits/37061765): RevealJS preview now matches the render path's Quarto-1 defaults — slides top-align (no vertical centering), slide transitions are off by default, and the deck uses a 0.1 margin with linear navigation and edge controls.

### 2026-06-12

- [`3a35de43`](https://github.com/quarto-dev/q2/commits/3a35de43): Project-creation scaffolds (`create_project`) now render their templates in pure Rust (quarto-doctemplate) instead of EJS via the JS bridge; titles containing quotes, backslashes, or `&` now produce correct YAML in `_quarto.yml` and `index.qmd`.

### 2026-06-11

- [`1ecc1d8c`](https://github.com/quarto-dev/q2/commits/1ecc1d8c): Sessions whose silent sign-in renewal never completes (e.g. Google One Tap blocked) now correctly reach the login screen at token expiry, instead of silently losing both the expiry logout and all future renewal attempts.

### 2026-06-10

- [`a7bb7a08`](https://github.com/quarto-dev/q2/commits/a7bb7a08): Upgrade Automerge to 3.2.6, substantially reducing memory usage when loading documents.
- [`106ea65c`](https://github.com/quarto-dev/q2/commits/106ea65c): Upgrade @playwright/test to 1.60.0 and drop the Node 24.15.0 CI pin (fixes yauzl hang with Node >=24.16).
- [`867bebaa`](https://github.com/quarto-dev/q2/commits/867bebaa): The q2-debug and editor reveal-deck renderers now draw their reveal.js CSS from the same vendored copy `q2 render` embeds, so deck styling cannot drift between the preview surfaces and rendered output.
- [`8146aa35`](https://github.com/quarto-dev/q2/commits/8146aa35): KaTeX is now pinned to one exact version (0.16.28) across rendered output (CDN link) and the preview's bundled copy, so math renders identically in both and no longer changes when the CDN's `latest` advances.
- [`fa2cf019`](https://github.com/quarto-dev/q2/commits/fa2cf019): Opening a document after the sign-in session has expired now cleanly aborts and triggers a silent renewal, instead of opening the document with a randomized collaboration identity.
- [`465de01f`](https://github.com/quarto-dev/q2/commits/465de01f): An expired sign-in no longer presents as a permanent "working offline" state — the client now detects the rejected session, attempts silent renewal, and returns to the login screen with a "session expired" message; genuine network outages keep offline editing intact.
- [`6b8fb166`](https://github.com/quarto-dev/q2/commits/6b8fb166): Paragraphs, headings, and nested content blocks (inside callouts, fenced divs, list items, and blockquotes) in q2-preview are now click-to-edit — click any block to open an inline editor, make changes, and they save back to the QMD source automatically.
- [`13380eb8`](https://github.com/quarto-dev/q2/commits/13380eb8): Render-component authors can now access authorship data via `useNodeAttribution` and `useCurrentActor` on `__Q2_PREVIEW_RENDERER__`, enabling components that respond to who wrote each node (e.g. toggling a reactji the current user added, per-author accent colours). Requires auth + Attribution toggle on.

### 2026-06-09

- [`57bc49cf`](https://github.com/quarto-dev/q2/commits/57bc49cf): Preview renders no longer re-copy unchanged artifacts (theme CSS, fonts, shared JS) into the virtual filesystem on every keystroke — byte-identical re-writes are now skipped.
- [`749064d1`](https://github.com/quarto-dev/q2/commits/749064d1): Fix identity name defaulting to a random "Adjective Animal" instead of the authenticated user's name when a new project set is created.

### 2026-06-02

- [`301ca456`](https://github.com/quarto-dev/q2/commits/301ca456): Add "Import from ZIP" to the project selector — create a new project from an uploaded .zip archive (the inverse of "Export to ZIP").

### 2026-05-27

- [`9aa29ee1`](https://github.com/quarto-dev/q2/commits/9aa29ee1): View toggle buttons now order markup-left / preview-right (matching the editor-left / preview-right layout) instead of preview-left / markup-right.

### 2026-05-26

- [`1bc3d2cd`](https://github.com/quarto-dev/q2/commits/1bc3d2cd): Fix Monaco editor in light mode falling back to its default theme because the configured name (`light`) was not a registered Monaco theme; use `vs` instead.

### 2026-05-21

- [`6c84696d`](https://github.com/quarto-dev/q2/commits/6c84696d): Login screen and post-logout view now respect the saved `colorScheme` preference (and system `prefers-color-scheme`) instead of always rendering light on first visit and inheriting the previous session's class after logout.

### 2026-05-15

- [`e9399093`](https://github.com/quarto-dev/q2/commits/e9399093): Authorship pill in the replay bar now animates with a rotating rainbow border while attribution data is being generated, so large documents give visible feedback that work is happening before the colours appear in the preview.
- [`52281655`](https://github.com/quarto-dev/q2/commits/52281655): Authorship toggle moved from Settings → Preview to a pill in the replay bar (flush-right, visible in both collapsed and expanded states), and is no longer persisted — it resets on reload. Activation drops from three clicks to one; semantic grouping matches the rest of the per-actor UI in the replay drawer.
- [`70016298`](https://github.com/quarto-dev/q2/commits/70016298): `--attribution=git` HTML renders now derive author colours from Paul Tol's "Muted" 10-colour qualitative palette (colour-blind safe across red-green and blue-yellow deficiencies, perceptually uniform brightness on white) instead of an unconstrained HSL hue. CLI HTML output only — hub-client previews continue to colour authors from Automerge profile metadata.

### 2026-05-14

- [`8b8349c8`](https://github.com/quarto-dev/q2/commits/8b8349c8): `--attribution=git` renders now auto-inject a viewer CSS/JS pair (dotted underline, body text painted in the author's colour, hover badge) so static HTML matches the hub-client preview. The shared stylesheet lives at `resources/attribution/viewer.css` (single source of truth with the CLI), loaded into the hub-client via a virtual-module Vite plugin.

### 2026-05-13

- [`38273485`](https://github.com/quarto-dev/q2/commits/38273485): Authorship colouring and the hover badge now appear on q2-preview documents, matching q2-debug. The shared badge/stylesheet moved to `framework/`; q2-preview's dispatchers wrap nodes on hit and `PreviewDocument` mounts the hover handlers.
- [`5194cc59`](https://github.com/quarto-dev/q2/commits/5194cc59): Thread the Authorship payload through the q2-preview WASM entry point so attribution data reaches the AST iframe. Off-path the call is byte-identical to before via the new `render_page_in_project_with_attribution` wrapper.

### 2026-05-12

- [`7ceb42c0`](https://github.com/quarto-dev/q2/commits/7ceb42c0): Fix a race where Authorship colouring failed to appear on first render in q2-debug for files using `render-components`. The iframe now serializes AST updates through the in-flight component-load promise, so two updates queued during load run in arrival order.
- [`8cf443c1`](https://github.com/quarto-dev/q2/commits/8cf443c1): Add a Settings → Preview → Authorship toggle. When on, the q2-debug renderer colours each node by its last-touch Automerge actor (or git author for `--attribution=git` renders) and shows a hover badge with the author's name and a relative timestamp. Off by default; the wire path stays cold.
- [`10dd3cfc`](https://github.com/quarto-dev/q2/commits/10dd3cfc): Port the Authorship renderer-side colouring to the new framework/ + q2-debug/ split (Plan 2pre). Attribution data flows through the framework's `AttributionLookupContext`; q2-debug's Block/Inline dispatchers do the wrap and the format's `AstRenderer` handles the hover badge.
- [`91cfe944`](https://github.com/quarto-dev/q2/commits/91cfe944): `usePreference` is now cross-instance reactive — toggling a preference in Settings updates sibling consumers like the preview without a manual page refresh.

### 2026-05-10

- [`68e5ec24`](https://github.com/quarto-dev/q2/commits/68e5ec24): Custom syntax highlighting now works in Quarto Hub projects (bd-izfv) — user-supplied tree-sitter grammars under `_quarto/grammars/<lang>/` now apply to code blocks even when the qmd file lives under a `_quarto.yml` ancestor, matching the single-file render path.
- [`915f1a3a`](https://github.com/quarto-dev/q2/commits/915f1a3a): New `format: q2-preview` drives the live preview through the q2-preview pipeline — shortcodes, Lua filters, sectionize, crossref, sidebar/navbar metadata, embedded image artifacts, footnote numbering, and appendix structure. Renders through the iframe alongside q2-debug. Read-only in v1: component-driven edits (kanban drag, future comment buttons) silently no-op with a console warning.
- [`eb07797b`](https://github.com/quarto-dev/q2/commits/eb07797b): Fix iframe-host crash when typing `render-components:\n  -` (empty list bullet) into a document's YAML frontmatter; empty entries are now skipped silently.

### 2026-05-05

- [`5ecdfe48`](https://github.com/quarto-dev/q2/commits/5ecdfe48): Surface doctemplate diagnostics (e.g. `Q-10-2 Undefined variable`) through `quarto render` and the hub-client preview (bd-xdnk). Custom templates referencing undefined variables now produce ariadne-rendered warnings with accurate source locations instead of being silently dropped. Also fixes a separate pre-existing bug where the `template:` YAML key was ignored under `quarto render` because the lookup didn't handle `PandocInlines`-shaped scalars.

### 2026-05-01

- [`2441ad8d`](https://github.com/quarto-dev/q2/commits/2441ad8d): Fix bd-lnd3 — cross-document link clicks now switch the editor in website projects. The website pipeline rewrites `[About](about.qmd)` to `/.quarto/project-artifacts/about.html`; the iframe click handler reverse-maps that back to the source file for in-editor navigation.
- [`c8dcbcf6`](https://github.com/quarto-dev/q2/commits/c8dcbcf6): Hide the floating sidebar below the `lg` (992px) breakpoint instead of letting it collapse to a 26px-wide ghost column at half-pane previews and 768–991px viewports
- [`f8234d00`](https://github.com/quarto-dev/q2/commits/f8234d00): Fix bd-f5yi — narrow the iframe `nav[role="doc-toc"]` hide override to `:not(.sidebar-navigation)` so the website sidebar isn't collateral-killed by the TOC-hiding rule
- [`d656559a`](https://github.com/quarto-dev/q2/commits/d656559a): Surface sibling-page Pass-1 failures in the preview overlay with source-file attribution (bd-rqba), plus rename the misleading "references unknown document" warning to "references missing document information for"
- [`0f103490`](https://github.com/quarto-dev/q2/commits/0f103490): Surface active-page parse errors in the preview overlay (bd-mwtf) and add a dev-only `window.quartoDebug` console API for scripting projects from DevTools (bd-2rv8)

### 2026-04-30

- [`2859733b`](https://github.com/quarto-dev/q2/commits/2859733b): Harden silent auth refresh — buffer extended from 5 to 15 minutes to absorb background-tab timer throttling, and a coalesced `triggerRefresh()` lets callers recover from mid-session 401s without logout

### 2026-04-29

- [`dcac202d`](https://github.com/quarto-dev/q2/commits/dcac202d): Fix replay drawer toggle so clicking the chevron or title closes the drawer

### 2026-04-28

- [`a3ef5e8f`](https://github.com/quarto-dev/q2/commits/a3ef5e8f): Phase 9 sub-phases 9.3–9.4 — `renderToHtml` now drives the new `render_page_in_project` WASM entry point so the live preview renders the active page in the context of its surrounding project (sidebar, navbar, prev/next, cross-doc link rewriting, deduplicated theme CSS); single-file projects fall through to the same path `renderQmd` used to take, so behavior is byte-identical there. `Preview` now re-renders on any sibling-file edit (Decision 6) by depending on the `fileContents` Map identity threaded through `PreviewRouter`.

### 2026-04-24

- [`542a1686`](https://github.com/quarto-dev/q2/commits/542a1686): Defer remote edit application and presence notifications while the tab is hidden to avoid replay-animation on refocus

### 2026-04-22

- [`b0c84210`](https://github.com/quarto-dev/q2/commits/b0c84210): Remote cursor/selection tracking switched from custom OT offset transforms to Automerge cursors anchored on `['text']` — presence stays correct under concurrent edits without the transformOffset / same-line-guard machinery

### 2026-04-21

- [`b0366d07`](https://github.com/quarto-dev/q2/commits/b0366d07): Phase 4.5 UI wiring (bd-n7x2) — Preview's render loop now actually passes the project file list + content resolvers into `renderToHtml`\'s user-grammars option, so auto-discovery fires on every render from the real UI (the previous commit wired the service layer; this connects it to the component tree)
- [`2653d6ca`](https://github.com/quarto-dev/q2/commits/2653d6ca): Phase 4.5 of syntax-highlighting (bd-n7x2) — hub-client auto-discovers user-defined tree-sitter grammars from `_quarto/grammars/<name>/` (containing a `.wasm` + `highlights.scm`); `renderToHtml` grows an optional `userGrammars` option that runs discovery + cache-backed loading before each render so dropping a grammar into the project highlights matching code blocks without any further user action
- [`d3b051c3`](https://github.com/quarto-dev/q2/commits/d3b051c3): Phase 4.3 of syntax-highlighting (bd-n7x2) — `JsUserGrammars` wasm-bindgen bridge; `renderQmd` / `renderQmdContent` grow an optional `userGrammars` parameter so hub-client can route code-block highlighting through JS-side `web-tree-sitter` grammars before falling back to built-ins (wire-up to project discovery is Phase 4.5)
- [`896a676d`](https://github.com/quarto-dev/q2/commits/896a676d): Phase 4.2 of syntax-highlighting (bd-n7x2) — adds `web-tree-sitter`-based user-grammar highlighter (`loadUserGrammar` in `src/services/userGrammarHighlight.ts`); infrastructure-only, not yet wired into the render path (Phase 4.3 + 4.5 land the wasm-bindgen bridge and hub-client auto-discovery)
- [`b0177b8d`](https://github.com/quarto-dev/q2/commits/b0177b8d): Generic file uploader — any binary asset (images, PDFs, `.wasm` grammars, data files, fonts) can now be added to a project via the new "Upload" button in the file sidebar, drag-drop onto the sidebar (destination derived from drop target), or drag-drop into the editor; destination paths validated against leading `/`, `.`/`..` segments, and forbidden characters

### 2026-04-20

- [`23e020cd`](https://github.com/quarto-dev/q2/commits/23e020cd): CSS cache now invalidates automatically on any Rust-side SCSS-assembly change — replaces the manual `_vN` version knob with a build-time hash of quarto-sass source files
- [`2824fceb`](https://github.com/quarto-dev/q2/commits/2824fceb): Syntax-highlight color rules now reach users whose browsers had cached the pre-fix default CSS (cache-key version bump; previously only affected users with warm IndexedDB state)
- [`f57a8fef`](https://github.com/quarto-dev/q2/commits/f57a8fef): Fix Firefox Quirks Mode in preview iframe — stylesheets (including the new syntax-highlight colors) now apply correctly in Firefox, not just Chrome
- [`981bda93`](https://github.com/quarto-dev/q2/commits/981bda93): Documents without an explicit `theme:` entry now ship the built-in syntax-highlight color rules, matching native `quarto render` behavior
- [`2dfd24a0`](https://github.com/quarto-dev/q2/commits/2dfd24a0): Syntax highlighting for code blocks now works in the hub-client preview (12 built-in languages: bash, css, html, javascript, json, julia, lua, python, r, sql, typescript, yaml)

### 2026-04-17

- [`123ea422`](https://github.com/quarto-dev/q2/commits/123ea422): Show cross-referenceable elements (figures, tables, theorems, equations, ...) in the document outline, with rendered labels like "Figure 1: caption" and absorbing inner theorem headers so they don't appear twice

### 2026-04-16

- [`ee5d8ca0`](https://github.com/quarto-dev/q2/commits/ee5d8ca0): Reconcile orphan IDB projects into the synced project set so share-link visits reliably appear in the project list and re-adding via Connect is idempotent
- [`5c45260a`](https://github.com/quarto-dev/q2/commits/5c45260a): Suppress noisy 'lua error' panic stack traces in the browser console (expected Lua control flow no longer reaches console.error)
- [`26110945`](https://github.com/quarto-dev/q2/commits/26110945): Add Automerge debugger entry at /debug.html with Server and Local IndexedDB modes

### 2026-04-15

- [`3162a627`](https://github.com/quarto-dev/q2/commits/3162a627): Attempt silent token refresh on visibility change before logging out

### 2026-04-09

- [`adc5d92c`](https://github.com/quarto-dev/q2/commits/adc5d92c): Fix remote cursor cross-line flash when typing at end of line

### 2026-04-07

- [`937e6a17`](https://github.com/quarto-dev/q2/commits/937e6a17): Fix invisible buttons and text on project set migration screen in light theme
- [`ca8e2dc0`](https://github.com/quarto-dev/q2/commits/ca8e2dc0): Show project selector UI during project set connection instead of blank page

### 2026-04-06

- [`373aa83a`](https://github.com/quarto-dev/q2/commits/373aa83a): Add async Lua execution with fetch_url support and JS fetch shim for WASM
- [`5cb7a672`](https://github.com/quarto-dev/q2/commits/5cb7a672): Fix stale closure preventing new projects from being added to synced project set

### 2026-04-02

- [`efecf764`](https://github.com/quarto-dev/q2/commits/efecf764): Refactor color scheme to auto/dark/light with browser detection and global CSS variables
- [`9426038b`](https://github.com/quarto-dev/q2/commits/9426038b): Add Automerge-backed project set for cross-browser project list sync
- [`a6fefb74`](https://github.com/quarto-dev/q2/commits/a6fefb74): Fix first keystroke lost after selection in Monaco editor

### 2026-04-01

- [`f4368a14`](https://github.com/quarto-dev/q2/commits/f4368a14): Extract useAutomergeSync hook from Editor.tsx with tests

### 2026-03-31

- [`6b2042fb`](https://github.com/quarto-dev/q2/commits/6b2042fb): Prevent characters landing at wrong positions during concurrent editing
- [`40faca40`](https://github.com/quarto-dev/q2/commits/40faca40): Fix first character lost when typing to replace a selection
- [`d984d121`](https://github.com/quarto-dev/q2/commits/d984d121): Add name labels next to remote cursors with per-peer style management
- [`4127888b`](https://github.com/quarto-dev/q2/commits/4127888b): OT-based cursor tracking for collaborative presence
- [`379241ed`](https://github.com/quarto-dev/q2/commits/379241ed): Fix `updateText` replaced with positional splice for CRDT sync

### 2026-03-30

- [`71ef75de`](https://github.com/quarto-dev/q2/commits/71ef75de): Share links auto-connect without manual project setup

### 2026-03-25

- [`6f55d7d1`](https://github.com/quarto-dev/q2/commits/6f55d7d1): Fix: initialize IndexedDB with upgrade callback regardless of call order
- [`014a0944`](https://github.com/quarto-dev/q2/commits/014a0944): Fix: prevent remote edits from being silently deleted on concurrent updates

### 2026-03-24

- [`bb5764a5`](https://github.com/quarto-dev/q2/commits/bb5764a5): Add browser document storage for offline document editing

### 2026-03-23

- [`14e29996`](https://github.com/quarto-dev/q2/commits/14e29996): Fix: use HMAC actor ID from first change in project creation

### 2026-03-21

- [`d20e3405`](https://github.com/quarto-dev/q2/commits/d20e3405): Per-project actor IDs via HMAC-SHA256

### 2026-03-20

- [`7e77f715`](https://github.com/quarto-dev/q2/commits/7e77f715): Include extensions in project discovery and improve e2e tests
- [`27ba12d6`](https://github.com/quarto-dev/q2/commits/27ba12d6): Fix: route `format: revealjs` to ReactPreview
- [`871c5e9c`](https://github.com/quarto-dev/q2/commits/871c5e9c): revealjs and slide cursor sync improvement
- [`78995642`](https://github.com/quarto-dev/q2/commits/78995642): Refactor preview, reactpreview, and previewrouter to handle respective concerns better
- [`30b14f93`](https://github.com/quarto-dev/q2/commits/30b14f93): Add missing reveal.js dependencies (reveal.js, @revealjs/react, reveal.js-menu)
- [`b6b9013f`](https://github.com/quarto-dev/q2/commits/b6b9013f): Actor identity mapping: resolve screen names in replay
- [`01c54f9c`](https://github.com/quarto-dev/q2/commits/01c54f9c): Add revealjs menu so it feels more like quarto revealjs
- [`0cfd9e71`](https://github.com/quarto-dev/q2/commits/0cfd9e71): Add react revealjs renderer
- [`484abb71`](https://github.com/quarto-dev/q2/commits/484abb71): Add example custom render components
- [`c05276b8`](https://github.com/quarto-dev/q2/commits/c05276b8): Fix build errors caused by prev commit
- [`d6eb0604`](https://github.com/quarto-dev/q2/commits/d6eb0604): Experimental q2-debug custom render components
- [`3375b86e`](https://github.com/quarto-dev/q2/commits/3375b86e): Replay performance: incremental editor updates during playback
- [`e291d551`](https://github.com/quarto-dev/q2/commits/e291d551): Fix crash when slide index exceeds available slides after deletion

### 2026-03-19

- [`3ff0f585`](https://github.com/quarto-dev/q2/commits/3ff0f585): Add Lua WASM support
- [`871e3b0e`](https://github.com/quarto-dev/q2/commits/871e3b0e): Replay UI improvements
- [`a6bceb18`](https://github.com/quarto-dev/q2/commits/a6bceb18): Implement persistent identity

### 2026-03-18

- [`18f94117`](https://github.com/quarto-dev/q2/commits/18f94117): Scroll sync editor and preview in replay mode
- [`6e54d4a7`](https://github.com/quarto-dev/q2/commits/6e54d4a7): Fix preview unmount/remount cycle on every keystroke
- [`1e901f03`](https://github.com/quarto-dev/q2/commits/1e901f03): Add `q2-debug` format with comment prototype
- [`3e0c7bec`](https://github.com/quarto-dev/q2/commits/3e0c7bec): Move toggle buttons to top header bar

### 2026-03-17

- [`120af933`](https://github.com/quarto-dev/q2/commits/120af933): Move view toggle control to bottom
- [`9ba0f20f`](https://github.com/quarto-dev/q2/commits/9ba0f20f): Synthesize format key in merged metadata after MetadataMergeStage
- [`da45e1b5`](https://github.com/quarto-dev/q2/commits/da45e1b5): Extract replay logic into `quarto-sync-client`

### 2026-03-16

- [`10bb2e38`](https://github.com/quarto-dev/q2/commits/10bb2e38): Clean up leftover code in hub-client
- [`57c53daa`](https://github.com/quarto-dev/q2/commits/57c53daa): Add replay support for Quarto Hub

### 2026-03-13

- [`6708f1bf`](https://github.com/quarto-dev/q2/commits/6708f1bf): Fix: preserve share link hash across auth redirect

### 2026-03-12

- [`7b56f5dd`](https://github.com/quarto-dev/q2/commits/7b56f5dd): Add project metadata support
- [`6400a521`](https://github.com/quarto-dev/q2/commits/6400a521): Add quoted node handling

### 2026-03-11

- [`ba8b95da`](https://github.com/quarto-dev/q2/commits/ba8b95da): Replace fixed 2s sleep with document readiness poll in E2E tests (38% faster)
- [`a02e91db`](https://github.com/quarto-dev/q2/commits/a02e91db): Add smoke-all Playwright E2E tests through full Automerge pipeline (34 tests)
- [`239aa927`](https://github.com/quarto-dev/q2/commits/239aa927): Disable Monaco editor autocomplete suggestions by default

### 2026-03-10

- [`87a69845`](https://github.com/quarto-dev/q2/commits/87a69845): Restore SASS cache quality (SHA-256, LRU eviction, hash-before-assemble); remove dead SassCacheManager code

### 2026-03-09

- [`60577f2e`](https://github.com/quarto-dev/q2/commits/60577f2e): Add WASM test for runtime metadata theme override (themeCss.wasm.test.ts)
- [`9c41011a`](https://github.com/quarto-dev/q2/commits/9c41011a): Remove pre-pipeline CSS compilation; theme CSS now produced by CompileThemeCssStage in render pipeline

### 2026-02-27

- [`aca66fbe`](https://github.com/quarto-dev/q2/commits/aca66fbe): Google OAuth2 authentication for Quarto Hub

### 2026-02-26

- [`04d2ed1b`](https://github.com/quarto-dev/q2/commits/04d2ed1b): Fix slide renderer crash on empty slides document
- [`45e211e1`](https://github.com/quarto-dev/q2/commits/45e211e1): Fix slide thumbnails showing in outline pane for non-slide documents

### 2026-02-25

- [`6b038fb0`](https://github.com/quarto-dev/q2/commits/6b038fb0): Add slides support with live preview, outline thumbnails, and cursor-driven navigation

### 2026-02-17

- [`9dcdd68c`](https://github.com/quarto-dev/q2/commits/9dcdd68c): Fix grammar to support empty lists

### 2026-02-13

- [`c23562c0`](https://github.com/quarto-dev/q2/commits/c23562c0): Fix nested tight lists incorrectly marked as loose (Para vs Plain)
- [`59623fcc`](https://github.com/quarto-dev/q2/commits/59623fcc): Improve file rename UX: select-all on start, no-op on same name
- [`35513dbd`](https://github.com/quarto-dev/q2/commits/35513dbd): Add editable filenames with whitespace/dot sanitization to upload dialog

### 2026-02-12

- [`f94cdc91`](https://github.com/quarto-dev/q2/commits/f94cdc91): Add new file templates feature with project-specific .qmd templates in `_quarto-hub-templates`

### 2026-02-11

- [`21d81563`](https://github.com/quarto-dev/q2/commits/21d81563): Add project ZIP export to quarto-sync-client and hub-client
- [`0dbd3fcc`](https://github.com/quarto-dev/q2/commits/0dbd3fcc): Fix diagnostic popups clipped by navbar near top of editor

### 2026-02-04

- [`3ed1c1bf`](https://github.com/quarto-dev/q2/commits/3ed1c1bf): Make default sync server configurable via VITE_DEFAULT_SYNC_SERVER env var
- [`bd2580a2`](https://github.com/quarto-dev/q2/commits/bd2580a2): Pre-fill new file dialog with current file's directory path

### 2026-02-03

- [`d3a33885`](https://github.com/quarto-dev/q2/commits/d3a33885): Add shareable project URLs with security warnings for cross-device collaboration

### 2026-02-02

- [`e9bb9c16`](https://github.com/quarto-dev/q2/commits/e9bb9c16): Fix vitest tests failing on fresh clone by resolving workspace packages to source

### 2026-02-01

- [`a5261499`](https://github.com/quarto-dev/q2/commits/a5261499): Resolve meta shortcodes in document outline (headers like `# {{< meta title >}}` now show resolved values)
- [`6c300f58`](https://github.com/quarto-dev/q2/commits/6c300f58): Add meta shortcode resolution to rendering pipeline

### 2026-01-29

- [`f80ccc58`](https://github.com/quarto-dev/q2/commits/f80ccc58): Add SCSS resources versioning for cache invalidation
- [`976c4a9b`](https://github.com/quarto-dev/q2/commits/976c4a9b): Add SCSS styling for editorial marks
- [`dfcb6b90`](https://github.com/quarto-dev/q2/commits/dfcb6b90): Add collapsible sections to OutlinePanel
- [`03fa5765`](https://github.com/quarto-dev/q2/commits/03fa5765): Add collapsible nested folder tree to FileSidebar
- [`0c6ed3e6`](https://github.com/quarto-dev/q2/commits/0c6ed3e6): Restrict preview and QMD features to .qmd files only
- [`56e61953`](https://github.com/quarto-dev/q2/commits/56e61953): Add deep linking support with URL-based file navigation and multi-tab support
- [`1dcd6bae`](https://github.com/quarto-dev/q2/commits/1dcd6bae): Add WASM end-to-end tests for compute_theme_content_hash
- [`d4160a0c`](https://github.com/quarto-dev/q2/commits/d4160a0c): Implement content-based merkle hash for SASS cache keys to fix stale CSS when editing custom themes
- [`9715102c`](https://github.com/quarto-dev/q2/commits/9715102c): Fix custom SCSS theme file resolution by passing document path through rendering pipeline

### 2026-01-28

- [`bad2aab6`](https://github.com/quarto-dev/q2/commits/bad2aab6): Add TOC rendering support to hub-client
- [`8867e5dc`](https://github.com/quarto-dev/q2/commits/8867e5dc): Fix theme changes not updating preview and reduce flash of unstyled content

### 2026-01-27

- [`7053e539`](https://github.com/quarto-dev/q2/commits/7053e539): Add bootstrap-test-fixtures command and generate initial E2E fixtures
- [`d470b1b3`](https://github.com/quarto-dev/q2/commits/d470b1b3): Add utility tests (stripAnsi, diagnosticToMonaco) and E2E fixture script
- [`d7e55db9`](https://github.com/quarto-dev/q2/commits/d7e55db9): Add testing infrastructure with mock utilities and Playwright E2E setup

### 2026-01-26

- [`fe5d0523`](https://github.com/quarto-dev/q2/commits/fe5d0523): Add support for SCSS compilation

### 2026-01-22

- [`efb6ac6e`](https://github.com/quarto-dev/q2/commits/efb6ac6e): Divert ctrl/cmd+s to pop up a toast instead of triggering browser save dialog
- [`ee0c6ce0`](https://github.com/quarto-dev/q2/commits/ee0c6ce0): Fix paste handling to prevent Monaco snippet expansion artifacts

### 2026-01-20

- [`2977a1db`](https://github.com/quarto-dev/q2/commits/2977a1db): Fix OutlinePanel crashes and flash on refresh
- [`2e73417`](https://github.com/quarto-dev/q2/commits/2e73417): Add LSP infrastructure and document outline panel

### 2026-01-16

- [`45da7f5`](https://github.com/quarto-dev/q2/commits/45da7f5): Fix cursor jump bug during rapid typing by switching Monaco to uncontrolled mode
- [`f371d82`](https://github.com/quarto-dev/q2/commits/f371d82): Fix preview link handling for external links and cross-document anchors
- [`f447654`](https://github.com/quarto-dev/q2/commits/f447654): Add persistent user preferences with zod validation (scroll sync, error overlay)
- [`4b9db07`](https://github.com/quarto-dev/q2/commits/4b9db07): Update browser tab title and favicon for Quarto Hub

### 2026-01-14

- [`fb347c8`](https://github.com/quarto-dev/q2/commits/fb347c8): Extract Automerge schema and sync client into reusable packages

### 2026-01-12

- [`55ade12`](https://github.com/quarto-dev/q2/commits/55ade12): Add Create New Project feature with project type selection
- [`1c52e8e`](https://github.com/quarto-dev/q2/commits/1c52e8e): Rename 'Add New Project' to 'Connect to Project'

### 2026-01-10

- [`6c429f3`](https://github.com/quarto-dev/q2/commits/6c429f3): Fix scroll sync rescrolling when editing documents with images
- [`e1801af`](https://github.com/quarto-dev/q2/commits/e1801af): Add internal drag-drop from Files pane to editor for images and qmd links
- [`7fed669`](https://github.com/quarto-dev/q2/commits/7fed669): Fix race condition in image drop markdown insertion
- [`eed9975`](https://github.com/quarto-dev/q2/commits/eed9975): Add drag-drop image upload to Monaco editor with markdown insertion
- [`81fed79`](https://github.com/quarto-dev/q2/commits/81fed79): Add More Information modal and refactor markdown viewer
- [`b0ddb29`](https://github.com/quarto-dev/q2/commits/b0ddb29): Add changelog view to About tab
- [`e6f742c`](https://github.com/quarto-dev/q2/commits/e6f742c): Refactor navigation to VS Code-style collapsible sidebar sections

### 2026-01-09

- [`bafe8d0`](https://github.com/quarto-dev/q2/commits/bafe8d0): Add file rename support
- [`50a6ef1`](https://github.com/quarto-dev/q2/commits/50a6ef1): Add file management UI with sidebar and upload dialog
- [`8e49c2b`](https://github.com/quarto-dev/q2/commits/8e49c2b): Add VFS binary file reading for preview images
- [`1709572`](https://github.com/quarto-dev/q2/commits/1709572): Add binary document support to hub-client

### 2026-01-08

- [`9660689`](https://github.com/quarto-dev/q2/commits/9660689): Fix preview not updating after undo or identical HTML renders
- [`5f61597`](https://github.com/quarto-dev/q2/commits/5f61597): Retain last good preview when markdown syntax errors occur

### 2026-01-07

- [`27feb31`](https://github.com/quarto-dev/q2/commits/27feb31): Add git commit hash display to project selector page
- [`2541f22`](https://github.com/quarto-dev/q2/commits/2541f22): Fix race condition in automerge sync causing document unavailable errors

### 2026-01-06

- [`806703b`](https://github.com/quarto-dev/q2/commits/806703b): Add PipelineStage abstraction for unified async render pipeline
