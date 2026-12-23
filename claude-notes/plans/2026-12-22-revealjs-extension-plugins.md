---
title: 'reveal.js plugins from extensions and plugin directories'
date: 2026-12-22
description: 'Applies reveal.js plugins in `q2 render`: an extension''s `contributes.revealjs-plugins`, a `revealjs-plugins` list in a document or format, and a plugin directory with a `plugin.yml`, as Quarto 1 does.'
status: draft  # Ready to run; rewritten 2026-12-22 against the code as it is. Phase 6 of the extensions grand plan.
---

Phase 6 of the [extensions grand plan](2026-03-16-extensions-grand-plan.md). The format-extensions epic
([outline](2026-06-22-format-extensions.md)) left it open on purpose: plan 1.3 expands embedded
extension names in `revealjs-plugins`, and plan 3.4 warns (Q-16-18) that listed plugins are not
applied. This plan applies them.

## Overview

A reveal.js plugin is a directory with a `plugin.yml` (`name`, `script`, optional `stylesheet`,
`config`, `metadata`, `register`) beside its script and stylesheet files. In Quarto 1 a deck lists
plugins under `revealjs-plugins:`; an entry is a path to a plugin directory or the name of an
extension that contributes plugins (`contributes: revealjs-plugins:`). Quarto 1 copies each plugin
beside the deck, links its scripts and stylesheets, registers it with reveal, and merges its
`config` into the reveal configuration (`src/format/reveal/format-reveal-plugin.ts`, checkout
`fff52fa75`).

### What q2 has today

The earlier text of this phase assumed plugin plumbing that does not exist. What exists
(checked 2026-12-22):

- **One plugin, hard-coded.** `crates/quarto-core/src/revealjs/assemble.rs` embeds the vendored
  `line-highlight` plugin (`resources/revealjs/plugins/line-highlight/`) as two fixed assets
  (`5-line-highlight` css, `line-highlight` js) and emits one fixed line before the init call:
  `if (window.QuartoLineHighlight) Reveal.registerPlugin(window.QuartoLineHighlight);`. There is no
  `plugin.yml` reader, no plugin list, and no `plugins:` handling in `reveal_config_json`.
- **None of Quarto 1's other built-in plugins** (`menu`, `chalkboard`, `pdfexport`, `multiplex`,
  `tone`, `support`) is vendored. They are the reveal.js epic's work, not this plan's.
- **The extension reader** keeps a format's `revealjs-plugins` list in the bundle and expands
  embedded names (plan 1.3). `Contributes` has no field for the extension-level
  `contributes: revealjs-plugins:` list that Quarto 1 resolves a plugin name against.
- **The warning.** `warn_unapplied_revealjs_plugins` in `stage/stages/metadata_merge.rs` emits
  Q-16-18 once per extension and render when the selected format lists plugins.
- **Asset delivery.** `register_reveal_assets` (called from `stage/stages/compile_theme_css.rs`)
  stores the deck's assets as `Project`-scoped artifacts, deduplicated across a website's pages.
  Script artifact keys load in sorted key order. `render_revealjs_document` keeps the literal shape
  `Reveal.initialize({config})` because Quarto Hub's printable-deck export rewrites it by string
  (`revealPrintMode.ts`), so plugins register with `Reveal.registerPlugin` calls before it.

## Decisions (made here; the work follows them)

- **D1 Scope: three sources, one mechanism.** A plugin comes from (a) a path to a plugin directory
  in a `revealjs-plugins` list, (b) a name resolved against an extension's top-level
  `contributes: revealjs-plugins:`, or (c) an entry of an extension format bundle's own
  `revealjs-plugins` (already merged into the format metadata, so it flows through the same list).
  Quarto 1 resolves all three through one function; so does this plan.
- **D2 Built-in plugins stay out.** The line-highlight plugin moves onto the new mechanism
  (behavior-preserving); no other built-in is added. The reveal.js epic owns them.
- **D3 Name resolution as in Quarto 1.** A string that exists on disk is a plugin directory; any
  other string is an extension name. An extension that contributes no plugin under that name falls
  back to the string as a path, which then fails as a missing directory (D6). A `{plugin, config}`
  entry merges its `config` over the plugin's own. `filterExtensions`' rule for two owned
  extensions with the same name applies: warn once and ask the user to disambiguate with the full
  name (reuse the existing extension-lookup helper; do not write a second one).
- **D4 Load order.** Plugin scripts load after `reveal`, in list order (Quarto 1 loads them after
  reveal core and before init), so a plugin that touches the global `Reveal` at load time works.
  Their artifact keys therefore sort after `reveal`: `reveal-plugin-<NN>-<kebab-name>`, `NN` a
  two-digit index in plugin order. The plugin stylesheet keys sort after `5-line-highlight`:
  `6-plugin-<NN>-<kebab-name>`.
- **D5 Registration.** A plugin with `register` not `false` gets
  `if (window.<name>) Reveal.registerPlugin(window.<name>);` in the pre-init script, in list order,
  after line-highlight. The `Reveal.initialize({config})` text is unchanged.
- **D6 Errors.** A missing plugin directory, a missing or invalid `plugin.yml`, a missing `name` or
  `script`, and a script or stylesheet that does not exist fail the render with one new code,
  Q-16-20, naming the plugin and the problem. Add its docs page and sidebar entry in the same
  commit (the `error-docs-*` lints).
- **D7 Plugin config follows Quarto 1, including its quirk.** A scalar plugin config value is
  overridden by the document's top-level value for the same key; an object value merges with the
  document's `<kebab-key>` object after both are filtered to the plugin option names Quarto 1
  lists (`kRevealPluginOptions`). A plugin `metadata:` list forwards those top-level document
  keys into the reveal config. Copy the option list into one named constant with a comment citing
  the Quarto 1 source.
- **D8 Reads go through the runtime, not `std::fs`.** Plugin files are read with the
  `SystemRuntime` the extension reader uses, so the same code works for the native render and
  where the project lives in the browser's VFS. The files become artifacts (bytes in the store),
  not copies written by the stage.
- **D9 Q-16-18 shrinks.** Once a plugin list is applied, `warn_unapplied_revealjs_plugins` has
  nothing to warn about on the paths that run `assemble.rs`. Phase 4 finds which paths do not (the
  hub-client's React slide preview renders the shared slide AST with its own init) and keeps the
  warning for exactly those, or retires emission and rewrites the docs page. A code is never
  reused, so Q-16-18 stays in the catalog either way.
- **D10 Self-contained output.** A plugin with `self-contained: false` fails under
  `embed-resources`, as in Quarto 1. Phase 1 checks whether q2's reveal path supports
  `embed-resources` at all; if it does not, record that and skip this check.

## Checklist

### Phase 1: tests first

Put the integration tests in `crates/quarto-core/tests/integration/revealjs_plugins.rs` and register
the module in `main.rs`, alphabetized. The fixture plugin is a temp directory the test writes:
`plugin.yml` (`name: TestPlugin`, `script: test-plugin.js`, `stylesheet: test-plugin.css`,
`config: {testPlugin: {answer: 42}}`), plus the two files.

- [ ] Characterize the current line-highlight output: a golden test of the reveal document's script
  and stylesheet tags and the pre-init script for a deck with no plugins. It must pass before and
  after Phase 2.
- [ ] `plugin.yml` reader: a valid file; a string `script`; a list of `{path, async}` scripts; a
  missing `name`; a missing `script`; a script file that does not exist; a missing stylesheet.
  The failures give Q-16-20. Fails today: no reader.
- [ ] Resolution (D3): a path to a plugin directory; an extension name with a top-level
  `contributes: revealjs-plugins:`; a `{plugin, config}` entry; an embedded extension name; a name
  that matches no extension and no directory (Q-16-20); two owned extensions with one name (one
  warning). Fails today: nothing resolves.
- [ ] Emission: the document links the plugin script after `reveal`, the stylesheet after
  `5-line-highlight`, and registers it after line-highlight (D4, D5); two plugins keep list order.
- [ ] Config (D7): a scalar overridden by the document; an object merged with the filtered document
  object; a `metadata:` key forwarded.
- [ ] A website of two decks that list the same plugin writes one shared copy (the artifact
  dedup), and a deck without the plugin does not link it.
- [ ] `register: false` links the files and omits the `registerPlugin` call.

### Phase 2: the mechanism

- [ ] A `RevealPlugin` model in `revealjs/` (name, register, scripts, stylesheets, config,
  metadata) and a `plugin.yml` reader through the runtime, with Q-16-20 for the D6 failures.
- [ ] Add `revealjs_plugins` to `Contributes` (`extension/types.rs`) and read
  `contributes: revealjs-plugins:` in `read_extension` (`extension/read.rs`): each entry is a path
  relative to the extension directory, or `{plugin, config}` with `plugin` rebased the same way.
  Keep the existing contribution check satisfied (Quarto 1 counts plugins as a contribution).
- [ ] A resolver for D1 and D3, used by the render path, returning the ordered plugin list.
- [ ] Move line-highlight onto the model without changing the Phase 1 golden output.
- [ ] Register plugin scripts and stylesheets as artifacts (D4) from the stage that registers the
  reveal assets, and emit the registration lines (D5) and merged config (D7) from
  `render_revealjs_document` and `reveal_config_json`.
- [ ] Q-16-20 catalog entry, `docs/errors/extension/Q-16-20.qmd`, and its `docs/_quarto.yml` sidebar
  entry (ascending by code number).

### Phase 3: end to end

- [ ] `q2 render` a deck with the fixture plugin from each source (a path, an extension name, an
  extension format bundle) and from an embedded extension. Record the exact invocations and
  snippets of the output (the linked tags, the `registerPlugin` line, the config), state that the
  output was inspected, and say what was not exercised (a browser running the deck).
- [ ] A real plugin from the wild where one is available offline in a fixture (`reveal.js-menu` or
  `chalkboard`): copy its Quarto 1 plugin directory into the test fixtures unmodified, with its
  license, and compare the linked tags with Quarto 1's output facts (the extracted-facts pattern of
  plans 8.2 to 8.5). Skip with a note if Quarto 1 is not on the machine.

### Phase 4: other paths and documentation

- [ ] Read `2026-06-10-preview-reveal-convergence.md` and the preview code; list which paths run
  `assemble.rs` (`q2 render`, `q2 preview`, the WASM render) and which do not (the React slide
  preview). Record the list in Details. Apply D9: keep Q-16-18 only where plugins are not applied,
  or retire its emission.
- [ ] Update `docs/errors/extension/Q-16-18.qmd` to match D9.
- [ ] Update `docs/guides/authoring/format-extensions.qmd` (the `revealjs-plugins` line under "Not
  supported" becomes a section on plugin directories and `contributes: revealjs-plugins:`, with a
  `plugin.yml` example), and any reveal.js user page that lists `revealjs-plugins`
  (`grep -rln revealjs-plugins docs`).
- [ ] Update the extensions grand plan: Phase 6 status and boxes, and the Q-16-18 and Q-16-20 lines.

### Phase 5: gate

- [ ] `cargo clippy -p quarto-core -p quarto --all-targets -- -D warnings` and
  `cargo nextest run -p quarto-core -p quarto`, `cargo fmt --all -- --check`.
- [ ] The wasm32 check: `npm run build:wasm` from `hub-client/`, because `quarto-core` reaches the
  WASM build (plan 5.5 of the format-extensions epic broke it once).
- [ ] Windows cross-check for `quarto-core`: `cargo clippy -p quarto-core --all-targets --target
  x86_64-pc-windows-msvc -- -D warnings`. Plugin paths cross the runtime, so test them with
  `Path::join`, never a literal `/`; the artifact URLs use `/` (`quarto_util::to_forward_slashes`).
- [ ] `q2 render --strict` on this plan and the grand plan, in one call.

## Scope

- **In:** the three plugin sources, the `plugin.yml` reader, registration and config, Q-16-20, the
  Q-16-18 narrowing, the docs.
- **Out:** Quarto 1's other built-in plugins (`menu`, `chalkboard`, `pdfexport`, `multiplex`, `tone`,
  `support`) and the reveal.js epic's plugin chrome; plugin support in the hub-client's React
  slide preview; schema validation of `plugin.yml` beyond D6 (`bd-gzqm8l49` covers `_extension.yml`).

## Details

- **Files:** `crates/quarto-core/src/revealjs/assemble.rs`, a new `revealjs/plugin.rs`,
  `stage/stages/compile_theme_css.rs` (asset registration),
  `stage/stages/metadata_merge.rs` (the Q-16-18 function), `extension/types.rs`, `extension/read.rs`,
  `crates/quarto-error-catalog/error_catalog.json`, the two docs pages and the sidebar.
- **Quarto 1 sources:** `src/format/reveal/format-reveal-plugin.ts` (resolution at `resolvePlugin`,
  `pluginFromBundle`, `validatePlugin`, the config merge), `src/extension/extension.ts` (the
  contribution read at line 965, the embedded expansion at line 893, `filterExtensions` at
  line 241), `src/format/reveal/format-reveal.ts` lines 515 to 565 (the init injection).
- **Hot spots to watch:** the pre-init script text and the `Reveal.initialize` literal must not
  change shape (`revealPrintMode.ts`); the artifact key order decides script order.

## Done when

A deck lists plugins from a directory, an extension name and an extension format bundle, and
`q2 render` links, registers and configures them in Quarto 1's order; the failures give Q-16-20;
Q-16-18 appears only where plugins are not applied; the docs describe all of it; the gate is green.
