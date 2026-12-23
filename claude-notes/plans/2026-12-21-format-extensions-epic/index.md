---
title: 'Format extensions: plans'
date: 2026-12-21
description: 'The individual plans of the format extensions epic, by block, with their dependencies.'
status: draft
---

The plans of the [format extensions epic](../2026-06-22-format-extensions.md). The epic holds the goals, the gap table and the decision labels; each plan below holds its own checklist (tests first), scope, details and acceptance. Every dependency is a whole completed plan. The pre-split epic document, with the full review history behind every decision, is in git: `git log -- claude-notes/plans/2026-06-22-format-extensions.md` (the last full version is the commit before the one that turned it into an outline).

Plans that share files are listed here in the order they should land; plans ordered by a dependency are not repeated. This is the input for the scheduler's hot-file chains, not a dependency: the plans do not need each other's output, only an order for their edits.

- `extension/read.rs` (`parse_formats`): 1.2, then 1.3, then 1.4 (1.4 edits only the key-table constants, so conflicts are small). `extension/discover.rs`: 1.2 (if the `Err` hook lands there), 1.3, then 2.4.
- `stage/stages/metadata_merge.rs` (`prepare_layer` and the stage `run`): 2.1, 2.2, 2.3 (2.3 depends on 2.2), 2.4, then 3.4 and 5.1, which add checks to the diagnostics function that 2.4 creates. `quarto-config/src/format.rs`: 2.2 then 2.3 (the same unit test). `metadata_layers.rs`: 2.1 then 2.4. `stage/context.rs`: 2.4 then 3.1a.
- `pandoc_request/formats.rs`: 3.1a, 3.2, 3.3, then 6.3. `render_to_file.rs`, `commands/preview_static.rs` and `quarto-test/src/runner.rs`: 3.1a then 3.2. `commands/render.rs`: 3.1a then 3.4. `early/mod.rs`: 2.1 then 3.2. `wasm-quarto-hub-client/src/lib.rs` and `pandoc_request/render.rs`: 3.2, 6.3, then 6.4.
- `tex_compile/config_map.rs` and `tex_compile/mod.rs`: 5.1 then 5.3 (and 5.4 for `mod.rs`). `pampa/src/lua/host_context.rs`, `quarto_doc.rs` and `stage/stages/user_filters.rs`: 5.2 then 5.4. `pandoc_target/typst.rs`: 5.3 then 6.2.
- `stage/stages/typst_compile.rs`: 6.1, then 6.2 (6.2's copy guard goes after 6.1's staging block). `downloadController.ts`, `downloadController.test.ts` and `hub-client/changelog.md`: 6.3 then 6.4; the changelog also embeds each plan's commit hash, so a rebase needs the hashes corrected.
- `quarto-preview/src/render_helper.rs` and `route_tests.rs`: 7.2 then 7.3. `quarto-preview/tests/integration/tex_pdf.rs`: 7.2 then 8.6.
- Every plan that adds an integration test appends a line to `crates/quarto-core/tests/integration/main.rs` (or the other crate's `main.rs`): trivial conflicts, no order.
- `crates/quarto-error-catalog/error_catalog.json`, `docs/_quarto.yml` (error sidebar) and the error pages are touched only by 1.1; `docs/_quarto.yml` (Authoring sidebar) only by 9.1.

Plans that can start at once (no dependency): 1.1, 1.2, 1.3, 1.4, 2.1, 2.2, 4.1, 5.2, 7.1, 7.2, 7.3, 8.1 and 8.2. Plans 1.2 and 1.3, and plans 2.1 and 2.2, are independent in what they need but share a file, so on one worker the order above applies.

## Block 1: Read the extension

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-error-catalog-entries.md) | Error catalog entries and pages | nothing. |
| [1.2](01.2-read-core.md) | Read the extension file: singular format, default, globs, quarto-required | nothing. |
| [1.3](01.3-embedded-extensions.md) | Embedded extensions | nothing. |
| [1.4](01.4-path-key-tables.md) | Path key tables for extension formats | nothing. |

## Block 2: Lookup and merge

| Plan | Title | Depends on |
|---|---|---|
| [2.1](02.1-format-key-lookup.md) | One format-key lookup rule, Quarto 1 exact keys | nothing. |
| [2.2](02.2-eight-scalar-keys.md) | One string reads as a list for eight keys | nothing. |
| [2.3](02.3-theme-layering.md) | Theme layering through a named-key merge rule | [2.2](02.2-eight-scalar-keys.md). |
| [2.4](02.4-missing-extension.md) | Missing extension and extension without the format | [1.1](01.1-error-catalog-entries.md), [1.2](01.2-read-core.md), [2.1](02.1-format-key-lookup.md). |

## Block 3: Early resolution and seams

| Plan | Title | Depends on |
|---|---|---|
| [3.1a](03.1a-share-extension-list-render-path.md) | Discover extensions once per document on the render path | [2.4](02.4-missing-extension.md). |
| [3.1b](03.1b-share-extension-list-other-callers.md) | Share the extension list with the other pipeline entry points | [3.1a](03.1a-share-extension-list-render-path.md). |
| [3.2](03.2-early-fields-read-extension.md) | Early resolution reads the extension bundle | [2.1](02.1-format-key-lookup.md), [3.1a](03.1a-share-extension-list-render-path.md). |
| [3.3](03.3-replace-name-helpers.md) | Replace the name-parsing helpers with a query on the resolved format | [3.2](03.2-early-fields-read-extension.md). |
| [3.4](03.4-seams-writer-and-plugins.md) | Seam diagnostics for custom writers and reveal.js plugins | [1.1](01.1-error-catalog-entries.md), [2.4](02.4-missing-extension.md), [3.1a](03.1a-share-extension-list-render-path.md). |

## Block 4: Authoring

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-add-embed.md) | q2 add --embed | nothing. |

## Block 5: TeX and Lua filters

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-tex-format-resources.md) | format-resources on the TeX route, warnings and the missing-file error | [1.1](01.1-error-catalog-entries.md), [1.2](01.2-read-core.md), [2.4](02.4-missing-extension.md). |
| [5.2](05.2-cite-method-function.md) | One cite-method function and the Lua members that expose it | nothing. |
| [5.3](05.3-cite-method-consumers.md) | Switch the cite-method consumers to the shared function | [5.2](05.2-cite-method-function.md). |
| [5.4](05.4-quarto-doc-members.md) | The quarto.doc members that real extensions call | [5.1](05.1-tex-format-resources.md), [5.2](05.2-cite-method-function.md). |
| [5.5](05.5-format-resources-wasm.md) | Make the format-resources helpers build for wasm32 | [5.1](05.1-tex-format-resources.md), [5.4](05.4-quarto-doc-members.md). |

## Block 6: Typst

| Plan | Title | Depends on |
|---|---|---|
| [6.1](06.1-typst-package-staging.md) | Stage an extension's own Typst packages | [1.1](01.1-error-catalog-entries.md). |
| [6.2](06.2-typst-format-resources-copy.md) | Copy an extension's format-resources beside the Typst file | [1.1](01.1-error-catalog-entries.md), [1.2](01.2-read-core.md). |
| [6.3](06.3-browser-extension-typst-format.md) | The browser builds an extension Typst format | [3.2](03.2-early-fields-read-extension.md), [3.3](03.3-replace-name-helpers.md), [5.5](05.5-format-resources-wasm.md). |
| [6.4](06.4-browser-typst-packages.md) | The browser receives the owning extension's Typst packages | [6.1](06.1-typst-package-staging.md), [6.2](06.2-typst-format-resources-copy.md), [6.3](06.3-browser-extension-typst-format.md). |

## Block 7: Preview and downloads

| Plan | Title | Depends on |
|---|---|---|
| [7.1](07.1-preview-watches-extensions.md) | The preview watcher sees extension files | nothing. |
| [7.2](07.2-latex-formats-show-no-pdf.md) | `<ext>-latex` and bare `latex` show no PDF in the preview | nothing. |
| [7.3](07.3-book-download-extension-format.md) | Whole-book downloads render the book's own format key | nothing. |

## Block 8: Fixtures and end-to-end tests

| Plan | Title | Depends on |
|---|---|---|
| [8.1](08.1-typst-ci-gate.md) | A Typst gate that fails in CI when typst is missing | nothing. |
| [8.2](08.2-extension-facts-plumbing.md) | Extracted-facts plumbing for the journal fixtures | nothing. |
| [8.3](08.3-ieee-fixture.md) | The ieee journal template, Typst, offline | [6.1](06.1-typst-package-staging.md), [8.1](08.1-typst-ci-gate.md), [8.2](08.2-extension-facts-plumbing.md). |
| [8.4](08.4-elsevier-fixture.md) | The elsevier journal template, HTML and PDF | [5.1](05.1-tex-format-resources.md), [5.2](05.2-cite-method-function.md), [5.3](05.3-cite-method-consumers.md), [5.4](05.4-quarto-doc-members.md), [8.2](08.2-extension-facts-plumbing.md). |
| [8.5](08.5-acm-fixture.md) | The acm journal template, singular format | [1.2](01.2-read-core.md), [1.4](01.4-path-key-tables.md), [2.1](02.1-format-key-lookup.md), [2.2](02.2-eight-scalar-keys.md), [8.2](08.2-extension-facts-plumbing.md). |
| [8.6](08.6-route-and-install-tests.md) | Extension LaTeX route test and embedded-install render test | [1.3](01.3-embedded-extensions.md), [4.1](04.1-add-embed.md), [5.1](05.1-tex-format-resources.md). |

## Block 9: Documentation and closeout

| Plan | Title | Depends on |
|---|---|---|
| [9.1](09.1-user-docs.md) | User guide for format extensions | [1.3](01.3-embedded-extensions.md), [2.3](02.3-theme-layering.md), [3.4](03.4-seams-writer-and-plugins.md), [4.1](04.1-add-embed.md), [5.1](05.1-tex-format-resources.md), [5.3](05.3-cite-method-consumers.md), [6.4](06.4-browser-typst-packages.md), [7.1](07.1-preview-watches-extensions.md), [7.2](07.2-latex-formats-show-no-pdf.md), [7.3](07.3-book-download-extension-format.md).
| [9.2](09.2-closeout.md) | Closeout | every other plan. |
