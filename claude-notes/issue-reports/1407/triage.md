# Issue #1407 — Lua API to list a document's references (`pandoc.utils.references`)

- **GitHub**: https://github.com/quarto-dev/q2/issues/1407
- **Reporter**: mcanouil (Mickaël Canouil), 2026-11-26
- **Triage date**: 2026-11-30
- **Branch**: topic branch `issue-1407` in the main checkout (no worktree, per user), based on `main` at `e7ffaccad`
- **Braid strand**: bd-5k0yprom (feature). Incidental: bd-3ln6nhld, bd-lr7ehdp9, bd-9alqexgi
- **Scope**: the missing `pandoc.utils.references` entry point, measured against what quarto-gitlink (the reporter's extension, cloned to the gitignored `external-sources/quarto-gitlink`) needs. Out of scope: `pandoc.utils.citeproc` (k-476) and the editor-side bibliography queries in discussion #1112.

## Summary

Quarto 1 filters call `pandoc.utils.references(doc)` to learn which citation keys are real references. quarto-gitlink uses the answer to tell `@key` citations apart from `@user` mentions. In q2 the function is `nil`, so gitlink fails every HTML render with `attempt to call a nil value (field 'references')`. Reproduced on `main`. Maintainer direction (2026-11-30): match Quarto 1 and add `pandoc.utils.references`, aiming for Pandoc parity where feasible, and at minimum support gitlink and similar extensions. With a stub `references` that knows the bibliography ids, gitlink already produces Quarto 1's HTML output under q2, so the API is the only blocker for HTML. On Typst a separate ordering bug still eats the mentions (bd-3ln6nhld).

## Reproduction

Fixtures are under `claude-notes/issue-reports/1407/repro/`, a nested project excluded from the notes render.

```bash
cd claude-notes/issue-reports/1407/repro
q2 render repro.qmd --to html       # list-refs.lua prints "pandoc.utils.references is nil"
quarto render repro.qmd --to html   # Quarto 1: ref: knuth84 / ref: lamport94
```

With the real extension (`gitlink-site/`; `prepare.sh` copies it from `external-sources/` at pre-render time):

```bash
cd claude-notes/issue-reports/1407/repro/gitlink-site
q2 render index.qmd --to html                       # Lua filter error: ... gitlink.lua:608: attempt to call a nil value (field 'references')
GITLINK_POLYFILL=1 q2 render index.qmd --to html    # works: Knuth (1984) stays a citation, the cscheid mention becomes a GitHub link
quarto render index.qmd --to html                   # Quarto 1: same output as the stubbed q2 render
```

`q2-gitlink-stub.log` is the full log of the stubbed q2 render (see bd-9alqexgi for its `Q-1-20` warnings).

## What Pandoc's `pandoc.utils.references` actually returns

These probes use `quarto pandoc` (Pandoc 3.13) with `pandoc-direct.lua` and `dump-ref.lua` on `scope-probe.md` and `scope-probe-nocite.md`. They pin down the contract:

1. **Scoped to what the document cites.** Only ids cited in the body or listed in `nocite` are returned. On `scope-probe.md`, which cites `knuth84` and `inline1`, the result is exactly `knuth84, inline1`. `lamport94`, `uncited` and `inline2` are left out even though they are defined. So `repro.qmd` under Quarto 1 omits `inline1`, which it never cites.
2. **`nocite: "@*"` returns everything**, bibliography files first, then inline `references:` (`knuth84, lamport94, uncited, inline1, inline2`).
3. **Shape** (from the BibTeX entry `knuth84`): `id` and `type` are strings (`article-journal`). Text variables (`title`, `container-title`, `volume`, `page`) are `Inlines`, with title sentence-cased the way citeproc reads it. `author` is a `List` of plain tables whose `family`/`given` are strings. `issued` is a table (date-parts).

For gitlink the scoping is exactly right. Every `@user` mention is also a `Cite`, so it counts as "cited", but it is in no bibliography and is never returned.

## Localization

- Lua registration: `crates/pampa/src/lua/utils.rs:28` (`register_pandoc_utils`). No `references` entry; the last one registered is `to_roman_numeral`, at `:56`.
- The loaders to reuse are all in `crates/pampa/src/citeproc_filter.rs`:
  - `extract_config` (`:1780`) reads `bibliography`, `nocite`, `lang` and inline `references` from metadata (`extract_references`, `:1874`).
  - `load_bibliography` (`:444`) reads BibTeX and CSL-JSON through the `SystemRuntime`, resolving paths against `base_dir`.
  - `BibliographyScope::of` / `includes` (`:894`, `:930`) is the cited-plus-nocite filter from issue #1109, which is the same rule Pandoc uses for `references`.
- Base directory: after the metadata merge, `bibliography` values are project-root-relative, and citeproc gets `ctx.project.dir` (`crates/quarto-core/src/stage/stages/user_filters.rs`, comment above `citeproc_base_dir`). Inside Lua the same root is `HostContext.project.directory` (`crates/pampa/src/lua_options.rs:59`). The Lua environment already holds the `SystemRuntime` (`crates/pampa/src/lua/filter.rs`, `create_filter_environment_with`), so loading works on the WASM VFS too.
- Lua doc to Rust meta: `config_value::peek_meta`, the conversion `apply_pandoc_function` uses in `filter.rs`.

## Open questions resolved during triage

- **Name and namespace?** `pandoc.utils.references`, per maintainer direction. It is what existing Quarto 1 extensions call, so no `quarto.*` alias is needed for parity.
- **Every defined reference, or only cited ones?** Cited plus `nocite`, as Pandoc does (probe 1). `BibliographyScope` already implements this rule.
- **How much of each entry?** Pandoc returns the full CSL entry (probe 3). gitlink reads only `id`. The plan is to convert `quarto_citeproc::Reference` (serde `Serialize`) to Lua with Pandoc's typing: strings for `id`/`type`, `Inlines` for text variables, plain tables for names and dates. That's cheap given the serde form, and it keeps filters that stringify `title` working.
- **Does a post-quarto filter in q2 still see the `Cite`s that citeproc will resolve?** On HTML, yes. `exp-order.qmd` with `cite-order.lua` at both `pre-quarto` and `post-quarto` logs `knuth84` and `cscheid` twice, the same as Quarto 1. **On Typst, no**: see the next item.
- **Typst.** Post-quarto filters are forwarded to Pandoc's `main.lua` (q2 is pandoc-hybrid for Typst), where Pandoc's real `pandoc.utils.references` exists. In `exp-typst-post.qmd`, `cite-replace.lua` rewrites the `knuth84` `Cite`, which shows the filter runs. But `check_citation_keys` (issue #1111) has already replaced `@cscheid` with `#strong[cscheid?]` before that filter runs, so gitlink can't turn it into a link. Quarto 1 hands the filter the `Cite`. Filed as bd-3ln6nhld.
- **CSL YAML (the issue mentions it).** q2's `load_bibliography` treats every non-`.bib` file as JSON. `exp-csl-yaml.qmd` with `refs.yaml` fails the render in q2 and resolves in Quarto 1. Filed as bd-lr7ehdp9. `references()` gets CSL YAML for free once the shared loader does.
- **Anything else blocking gitlink under q2 HTML?** Nothing functional. Its `platforms.lua` runs `pandoc.read` over a YAML block, and q2 warns `Q-1-20` for each Lua-pattern string, where Pandoc stays silent. Filed as bd-9alqexgi.

## Outcome / recommended next step

Filed **bd-5k0yprom** (feature, P2): add `pandoc.utils.references(doc)` to pampa's Lua `pandoc.utils`. The suggested shape:

1. Convert `doc.meta` to `ConfigValue`, build a `CiteprocConfig` with `extract_config`, and collect the cited ids (body `Cite`s) and `nocite` the way `BibliographyScope::of` does.
2. Load each `bibliography` file with `load_bibliography` against the project root, through the Lua `SystemRuntime`. Expose the pieces `pub(crate)` rather than duplicating them. Then add inline `references:` and filter by scope. Order: files first, then inline, as Pandoc does.
3. Convert each `Reference` to a Lua table with Pandoc's typing (see above).
4. Decide on errors: Pandoc raises when a bibliography file is missing. Raising is the parity choice. A warning plus partial result is friendlier, but gitlink would then silently misclassify ids.
5. Tests: a pampa Lua unit test (inline references plus a VFS `.bib`, scope filtering, `nocite @*`), and an integration render of a gitlink-shaped filter. If any `cfg(target_arch = "wasm32")` code changes, update `crates/pampa/tests/wasm_lua.rs`.

Related incidental work: bd-3ln6nhld (Typst ordering; needed for gitlink on Typst), bd-lr7ehdp9 (CSL YAML), bd-9alqexgi (`pandoc.read` `Q-1-20` noise), and the existing bd-ae2i9ei1 (`nocite: '@*'` fails to parse in q2 metadata, which affects step 1).

Suggested GH reply: confirm we'll add `pandoc.utils.references` with Pandoc's semantics (cited plus `nocite` ids; full CSL entries). Note that the Typst mention path needs bd-3ln6nhld as well.

## Verification commands used

```bash
gh issue view 1407 --repo quarto-dev/q2 --json title,body,author,createdAt,labels,comments
cargo xtask verify --skip-hub-build          # main @ e7ffaccad: all steps green; the notes render failed only on
                                             # this triage's own nested _quarto.yml, fixed by the exclusion below
target/debug/q2 render <fixture> --to html|typst   # q2 built from main @ e7ffaccad
quarto render <fixture> --to html|typst            # Quarto 1 (dev build 99.9.9, Pandoc 3.13)
quarto pandoc scope-probe.md --lua-filter pandoc-direct.lua -t html -o /dev/null
quarto pandoc scope-probe-nocite.md --lua-filter pandoc-direct.lua -t html -o /dev/null
quarto pandoc scope-probe.md --lua-filter dump-ref.lua -t html -o /dev/null
```

`claude-notes/_quarto.yml` gains `!issue-reports/1407/repro/**`, the same treatment as the other nested repro projects.

## Cross-references

- bd-5k0yprom (this feature); bd-3ln6nhld, bd-lr7ehdp9, bd-9alqexgi (filed here); bd-ae2i9ei1 (nocite wildcard)
- k-476: `pandoc.utils.citeproc` (sibling Lua citeproc API; `claude-notes/plans/2025-12-02-lua-api-port-plan.md`)
- bd-o5zfde39 / issue #1109: cited-plus-nocite bibliography scope, which is the rule to reuse
- bd-s1kn2w1r / issue #1111: unknown-key check, the source of the Typst ordering problem
- Discussion #1112: editor-side bibliography queries (a different consumer of the same loaders)
- `.claude/rules/wasm.md` (WASM Lua test rule)

## Follow-up: mini-epic bd-5uyzvec5 (2026-11-30)

The maintainer widened scope to a mini-epic on the integration branch
`feature/issue-1407-references`, one `--no-ff` merge per sub-task:

| Strand | Change |
|---|---|
| bd-lr7ehdp9 | CSL YAML bibliographies load (bare list or `references:` key). The Typst key check now reads `.yml` as Hayagriva, which Typst itself does. |
| bd-ae2i9ei1 | The grammar accepts a leading `*` in citation keys, as Pandoc does, so `nocite: '@*'` works and `@*` in body text is no longer a parse error. |
| bd-5k0yprom | `pandoc.utils.references(doc)` with the Pandoc 3.13 semantics recorded above. |
| bd-3ln6nhld | On Typst with forwarded user post filters, the unknown-key rewrite runs last in `main.lua`, so post-quarto filters see every `Cite`. |
| bd-9alqexgi | `pandoc.read` stops forwarding `Q-1-20` for front-matter strings that are not valid markdown. |

After these changes, quarto-gitlink's `test/citation-site/check.sh`, run with `q2` standing in for `quarto`, passes every HTML mention check and every Typst check. 12 checks still fail:

- 8 LaTeX: q2 does not support `format: pdf` yet.
- 3 HTML suffix checks: pre-existing citation-suffix parse divergences. bd-ugih96gk covers the locator non-breaking space. The `@key [*see also*]` suffix is lost by the same mechanism as bd-bare-locator-citation-nx3gzh07, noted there.
- 1 cross-repository issue link: q2 reads `[^/]` in gitlink's Lua pattern as an unresolved note reference, so the pattern comes back as `(+/+)#(%d+)`. Noted on bd-jttkymsw.

`repro/gitlink-site` no longer needs `GITLINK_POLYFILL=1`.
