---
title: 'Epic: Shared pandoc resources repo for Quarto 1 and Quarto 2'
date: 2026-11-19
date-modified: 2026-12-21
description: 'Moves the Quarto 1 Lua filters, the pandoc data directory, and the Typst, LaTeX and Beamer template partials into quarto-dev/quarto-pandoc-resources, consumed by q2 as one subtree and by Quarto 1 as per-tree subtrees (proved locally), through a host profile that q2 owns.'
status: done  # Plans 06a and 06b are future experiments (decision 171).
---

**Date:** 2026-11-19, revised 2026-11-20
**Repo:** [quarto-dev/quarto-pandoc-resources](https://github.com/quarto-dev/quarto-pandoc-resources) (public, MIT, empty as of this writing)
**Related:** [`../designs/pandoc-hybrid-architecture.md`](../designs/pandoc-hybrid-architecture.md), [`2026-08-20-pandoc-hybrid-epic.md`](2026-08-20-pandoc-hybrid-epic.md), [`../research/2026-07-09-q1-filter-catalog.md`](../research/2026-07-09-q1-filter-catalog.md), [`../research/2026-10-05-q1-lua-filter-survey.md`](../research/2026-10-05-q1-lua-filter-survey.md)

This epic spans three repositories (q2, the new `quarto-pandoc-resources`, and
`quarto-dev/quarto-cli`). It is planned here, in one place. Each child plan in
[`2026-11-19-quarto-pandoc-resources/`](2026-11-19-quarto-pandoc-resources/) says which repo it
changes. The epic is a **proof of concept**: it produces the shared repo, q2 consuming it, and a
local, unpushed quarto-cli branch that shows Quarto 1 consuming it. Real Quarto 1 adoption, and any
conversation with Quarto 1\'s maintainers, happen outside this epic and are the user\'s to run. The
whole epic lands at once, so no intermediate state has to keep an API stable; work can be reordered
freely, and a temporary switch is acceptable as scaffolding if it is removed before landing.

## Goal

Quarto 1 (q1, TypeScript) and Quarto 2 (q2, this repo) both run Quarto 1\'s Lua filter stack inside
pandoc for non-HTML output. Today q2 holds a vendored, patched copy and runs the whole Q1 filter
chain, neutralizing pieces with gate parameters and patches (twenty-one rows in plans 08a to 08c; nineteen once the head refresh drops rows 13 and 21, which Q1\'s head already carries). The goal:

1. One source of truth for the filters, the pandoc data directory, and the Typst, LaTeX and Beamer
   template partials, in its own repo, that both q1 and q2 consume.
2. Each implementation supplies its own **host profile** that says which filters run, which
   alternative behaviors apply, and which host services exist. Q1 has no profile and runs its full
   current list unchanged. q2 has a profile that shrinks the list to what q2 needs and replaces the
   patches.
3. Every q2 patch becomes something that works unchanged in both q1 and q2 (or is a declared,
   allow-listed Q1 change), so the shared repo carries no q2-specific hooks beyond the generic
   profile seam.
4. q2 adopts the repo first. A local quarto-cli branch then proves that Quarto 1 can take the same
   repo as subtrees with its layout, behavior and tests unchanged except for the allow-list.

## How this started

A session named `principled-lua-pipeline` (Oct 4-5, 2026) asked whether q2 runs all of Q1\'s Lua
filters and disables pieces, or runs only the back-end filters. It is archived in agentsview
(`~/.agentsview/sessions.db`; session id `b2e89931-61c0-41a9-83ac-4b152e0d7a97`, 127 messages); the
original `.jsonl` is gone. It produced a static audit, a registry spike, a trace commit and a
92-entry survey, and ended before any plan was written. This epic is that plan.

What that session found: q2 runs Q1\'s entire `main.lua` chain (`init, shim, normalize,
quarto-pre, crossref, layout, quarto-post, finalize`) and neutralizes pieces through
`QUARTO_FILTER_PARAMS` and patches. The real cut between front-end and back-end work lives on the
Rust side, not in the Lua assembly. The tail of the filter list is clean back-end work, but the
pre and init groups mix front-end and back-end entries.

## Current state

- **New repo:** exists, public, no commits, README or license. It was created as
  `quarto-lua-filters` and renamed because it holds more than Lua. Local clone:
  `~/src/quarto-pandoc-resources`, linked as `external-sources/quarto-pandoc-resources` in the main
  q2 checkout.
- **Q1 pin:** the pre-release tag `v1.12.4`, commit `4550edb47` (decision 169). It pins pandoc 3.13. At `origin/main`
  `eac53d6fb` (2026-12-22), three commits later, the six paths are byte-identical to it. The repo is seeded from the pin.
  Where the plans say "Q1\'s head", read the pin. The changes since the first pin, `cda410214`, are reviewed in the
  [pin review](2026-11-19-quarto-pandoc-resources/research-q1-pin-review.md).
- **q2\'s vendored copy** is v1.11.6 plus q2\'s patches, so plan 00 refreshes it to Q1\'s head
  before anything else.
- **License:** MIT, matching Quarto 1 since 2023-11-15 (commit `28cdb28f9`) and q2. The vendored
  tree also carries third-party headers that need a notices file
  ([license note](2026-11-19-quarto-pandoc-resources/research-license-and-notices.md)).
- **Planning baseline:** the plans were written against `feature/tex-output` (tip `1369cebe7`, on `main` at `d8995f7ee`). The TeX-output
  epic has since landed on `main` under different commit ids (for example `5837e62d7`, `4688a717b`, `336e2db23`), and `main` has moved
  on by more than two hundred commits. This branch still holds the sixteen pre-landing TeX commits (`1ef1c507a` to `1369cebe7`) under
  the QPR plan commits, which touch no file outside `claude-notes/` except two lines of `resources/pandoc-filters/README.md` and
  `resources/vendored.toml`. Plan 00 therefore starts with `git rebase --onto main 1369cebe7`, which drops the sixteen copies and
  carries the plan commits; expect conflicts in those two resource files. The TeX epic\'s own done and open list lives in
  `claude-notes/plans/2026-11-30-tinytex-plans-run-order.md`. The landed TeX epic touches `resources/pandoc-filters` (the
  `latex-template` and `beamer-template` trees and their `.sha256` manifests), `crates/quarto-core/src/pandoc_filters` (`tex_params.rs`),
  the lints (`tinytex-pin-agreement`, `unledgered-skip`) and `vendored.toml`. Main has also changed q2 in ways the plans must account
  for: the embeds moved into a new `quarto-resources` crate (decision 166); q2 added local patches to vendored Q1 files (catalog
  rows 15 to 21, decision 164); the TeX family runs through the q2 shim; language terms are top-level filter params; and all 24
  recordings were recaptured onto a new share tree. Plan 00 records the new baseline values after the rebase.
- **Trace foundation (merged to `main`; `0ac753bd8` is an ancestor of this branch):** PR
  [#1271](https://github.com/quarto-dev/q2/pull/1271) records the exact pandoc invocation (AST, decoded filter params, argv, job
  id) in the pipeline trace.
- **Spike (throwaway):** branch `spike/filter-registry` (local only, worktree
  `.worktrees/spike-filter-registry`), commit `58f53899e`, proves that a registry plus an assembly
  list reproduces Q1\'s list: list identity only (92 names, same table identities), not output
  identity. It has no tests.
- **Survey research:** under `claude-notes/research/2026-10-05-q1-lua-filter-survey*`; model output,
  about 41 percent spot-checked ([status](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md)).

## Branch and worktree state

| Thing | Where |
|---|---|
| Integration branch for this epic | `feature/quarto-pandoc-resources` (a worktree under `.worktrees/`), carrying the pre-landing TeX commits until plan 00 runs `git rebase --onto main 1369cebe7`; it is the **development branch**; it is rebased onto `main` once before plan 00 (#1271 is already in `main`) and never after plan 02 adds the subtree; the assembled final branch is the one that follows `main` (Landing 3) |
| Trace PR branch | merged (#1271) |
| Spike branch | `spike/filter-registry`, worktree `.worktrees/spike-filter-registry`, never pushed |
| New repo clone | `~/src/quarto-pandoc-resources` (empty) |
| Final q2 branch | assembled at the end (see "Landing"), from the development branch; the development branch is snapshotted to `history/...` and kept as the record of how each step was proved |

Nothing from this epic has been pushed. The first pushes need the user\'s permission.

## Decisions made

Settled with the user on 2026-11-19 and 2026-11-20; the reasons are recorded so a later session does
not re-litigate them.

1. **Repo name `quarto-pandoc-resources`.** It names what the repo holds and stays accurate for q1,
   where the filters run the whole pipeline, and for q2, where they are only the back end.
2. **Scope: five trees, mirroring Q1\'s `src/resources/` exactly**, reference copies included: `filters/`, `pandoc/datadir/`,
    `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/` and `formats/beamer/pandoc/`; plus `tests/unit-lua/` as a sixth path,
    mirroring Q1\'s `tests/unit-lua`. Q1 uses the reference copies (`latex.template`, `latex.common`, `beamer.template`) for a
    manual review at each pandoc bump, so they stay. q2\'s directories `typst-template/`, `latex-template/` and `beamer-template/`
    take the Q1 paths. None of the template trees is in `share_tree_version`, so the rename changes no request golden. The repo
    also carries repo-level files (`CONTRACT.md`, `PINS.toml`, `NOTICE`, `README.md`, scripts, CI) and a short list of **repo-only
    files inside the trees**: `editorial-marks.typ` (decision 20), the seam modules under `filters/modules/` (registry, loader,
    bundle definitions, `profile_contract.lua`) and the new luaunit files under `tests/unit-lua/`. None is q2-specific.
3. **License MIT**, with a notices file for the third-party headers.
4. **q2 consumes the whole repo as one git subtree** at `resources/pandoc-resources/`, synced by an
   xtask following the `extension-subtrees` precedent. q2 embeds only the five tree prefixes, through
   an explicit list in the staging code (the reference copies, tests, scripts and repo-level files are
   skipped); the vendored registry claims the rest, and a q2-owned manifest records the repo commit
   and a hash of the whole subtree. **q2 never edits the subtree.**
5. **Quarto 1 consumes the repo as subtrees, one per tree**, proved by a local quarto-cli branch (plan 07). The repo\'s CI
    publishes one split branch per tree (`git filter-repo --subdirectory-filter <tree>`, decision 38) and split tags
    `split/<release>/<tree>` per release; Q1 adds rows to its existing `pull-git-subtree` tool, one per tree, pulling from a tag.
    This replaces the earlier path-preserving sync. The repo\'s layout therefore keeps mirroring Q1\'s.
6. **History:** build the repo with `git filter-repo` on a fresh, full clone of quarto-cli, keeping Q1\'s blame, with
    `--path-rename` so the repo is root-relative. The repo is public, so history is hard to rewrite after the first push, so
    commit messages are rewritten to be inert (owner-less `quarto-cli#N`, a `Quarto-CLI-Commit:` trailer) and Q1\'s tags are not
    carried (plan 01). Until Q1 adopts the repo, a documented script applies path-renamed patches of Q1\'s changes to the five
    trees (it applies patches, never mirrors, so repo-only files survive); Q1\'s pin is frozen from plan 00 until the first push.
7. **Base: Q1\'s head.** q2\'s vendored copy is refreshed to the same commit first (plan 00), as a
   separately reviewed step, so the identity proofs compare against a head baseline and plan 02\'s
   switch to the subtree stays byte-identical.
8. **Compatibility:** `main.lua`, `quarto-init.lua`, `crossref.lua` and `qmd-reader.lua` keep their
   paths and the `QUARTO_FILTER_PARAMS` protocol is unchanged. The profile is discovered without a
   parameter (decision 9).
9. **A host profile, discovered by presence at a fixed path.** `main.lua` looks for `modules/quarto-host-profile.lua` next to
    itself (the directory of `PANDOC_SCRIPT_FILE`) by listing `modules/` (because `io.open` returns errno 2 natively and 44 under
    pandoc.wasm, and treating every `io.open` failure as "absent" would swallow a permission error), then `io.open`, `loadfile`
    and `pcall`. An absent file means no profile; an unreadable or erroring file fails loudly. This replaces `pcall(require,
    ...)`, which a stray file in the working directory can shadow and which leaks `package.path` on failure (both verified, native
    and pandoc.wasm). No new parameter, so `QUARTO_FILTER_PARAMS` and the four recorded-request tests are untouched. The profile
    returns `assembly` (ordered segments; the loader owns the user-filter entry-point markers), `modes` (validated enums),
    `services` (functions), `api_version`, an optional `register` and the generated `excluded` table (decision 29; six keys, plan
    03). Q1 has no profile and runs its default list unchanged. The name differs from Q1\'s existing `param("quarto_profile")` on
    purpose.
10. **q2 owns its host side in `crates/quarto-core/filter-host/filters/...`:** the profile, the shim,
    its probe and the services. It is an in-package `include_dir!` of `quarto-core` (decision 166), the fourth source under logical `filters/` paths in
    `share_tree_entries()`, hashed with the share tree by construction. A test fails if any two of the
    three sources (the repo trees, `formats/docx`, the host directory) produce one logical path,
    compared case-insensitively. The `crossref_numbering` module and its mode stay in the shared repo
    (plan 03); only q2\'s profile chooses `external`.
11. **Seams land in the shared repo; every change there is shown Q1-safe or allow-listed (decision 164: nothing is assumed safe).** A change is Q1-safe when Q1\'s output is
    byte-identical; a deliberate, declared output change (a bug fix such as row 18, or row 11) goes on the differential allow-list of plan 07 (see "Rules for the
    work"), and a declared Q1 source change (row 14\'s Typst partial, decision 52) goes on the declared-Q1-changes list. One declared prerequisite (decision 20): a Q1 that takes the repo must carry the one-line `format-typst.ts`
    partial-list addition, so "Q1-safe" for row 14 means safe for a Q1 that has taken the 07b change; Q1 does not pull the repo
    before then, so no released Q1 breaks. **Review date: 2027-06-30, or six months after the first public push if that is
    later.** If Q1 has then neither merged the adoption change (07b) nor given a dated plan to, "Q1-safe" stops being a gate and
    becomes a declared-deviations rule: a seam may change Q1\'s default output if it is listed in a checked-in `Q1-DEVIATIONS`
    file with a reason, Q1\'s default list names and order still match the fixture and the luaunit tests pass, and the 07a
    differential, kept as `scripts/q1-differential`, runs against Q1\'s latest release in a scheduled non-gating job whose diff is
    attached to each import PR. The README then says plainly that the repo is q2-first and Q1-compatible on best effort.
12. **Bundles become declarative lists of members, before the profile seam**, so a profile can drop
    a member of a `combineFilters` bundle. Every member gets a name; consecutive members are
    re-bundled into one traversal (plan 05).
13. **The contract:** `CONTRACT.md` plus a machine-readable schema (`filters/modules/profile_contract.lua`)
    and a lock file in the repo, in two directions (what the repo gives a host, and which Q1 internals
    an overlay may rely on). The guards that check the second direction run in the repo\'s CI as well
    as in q2 (plan 03).
14. **Unclassified entries do not run.** The profile names what runs; a Q1 filter nobody has
    classified fails the classification test hard and stays out of q2 until classified.
15. **Order of work:** 00 absorb, 01 repo, 02 q2 consumes, 04 replay oracle, 05 declarative bundles, 03 registry and profile seam,
    08 patches, 07a Quarto 1 proof of concept, then the repo\'s first push (the user\'s permission), then the q2 final assembly.
    06 pruning starts after plan 10 and does not gate the push. A **null-seam rehearsal of 07a runs right after plan 01a** (plan
    01c closes after it, decision 67; plan 07, "07.1"). 07b (real adoption) is outside the epic. Plan 02 switches q2 to the
    subtree while it still holds q2\'s current patches, through an unpushed `q2-carry` working branch (a per-row commit stack) in
    the new repo (plan 01); the carry disappears before the first push.
16. **Baseline freeze rule:** every reference artifact (recordings and TeX baselines) is captured at the absorbed baseline, before
    any refactor (the Q1 params blobs are captured in 07.1 at the frozen pin, decision 67); the new gfm and odt fixtures and the
    other fixtures plan 04 adds are captured against the tree whose share-tree id equals the baseline\'s (the carry-identical
    tree), and each such capture changes no baseline file.
17. **Landing** (see below): development uses the subtree as scaffolding; the final history is a
    squash with the subtree commits dropped and the subtree re-added at the tip.
18. **Trace additions are separate commits**, cherry-pickable. The request manifest of plan 04 also
    records the repo commit, the profile\'s `api_version` and its modes.
19. **Corpus:** gfm, odt, latex and beamer join the oracle (decision 165 adds the TeX family); no HTML slide format; the TeX
    goldens and the Q1 smoke tier stay as further coverage.
20. **Patch rows (plan 08):** row 11 (per-occurrence citeproc) lands unguarded and is allow-listed; row 12 (book numbering)
    reverts, with a Rust epub appendix stamp as a stopgap until the fix for quarto-cli#15408 lands in the repo; row 14 (Typst
    editorial marks) becomes a shared partial with a conditional include on the variable `editorial-marks`, which q2 sets on every
    Typst render. Q1 stages Typst partials from a fixed list (`format-typst.ts:134-142`) and pandoc resolves a named partial at
    template-parse time even in a false branch, so an unpatched Q1 fails every Typst render (exit 97; verified). The Q1 adoption
    change (07b) therefore adds `editorial-marks.typ` to that list, one line of TypeScript; 07a applies the same line in its
    scratch Q1; and the repo\'s `definitions.typ` is Q1-safe only for a Q1 that carries it (see decision 11).
21. **CI:** the repo runs luaunit, `luac -p`, the bundle-chunk check, the identity tests, the pin check, the direction-2 guards
    and the notices and line-ending checks (plan 01). The classification test runs in q2\'s CI, not the repo\'s: it checks every
    registry name against a profile\'s lists and its `excluded` table, and the only profile and the ledger that generates that
    table are q2\'s (decisions 10 and 42), so the repo, which has no profile, has nothing to check them against. The repo keeps
    the checks that need no profile: the `required` set\'s luaunit test and the identity test (plans 01, 03). q2 adds a scheduled
    pull check (decision 39, plan 02b); the pull PR itself is the proof for q2.
22. **WASM is in scope:** the explicit-path loader is gated by a small probe test under pandoc.wasm
    next to the existing `pandocHost.wasm.test.ts` (plan 03; implemented as an extension of an existing wasm test, not a new probe).
23. **Pampa-hosted Lua is out of scope.** Format-agnostic filters that q2 lacks are missing q2
    features, to be carried by option 1 (keep the Lua in pandoc) until they are ported (option 2) or
    dropped (option 4); writer-side filters stay in pandoc.
24. **Planning baseline was `feature/tex-output`; the TeX epic is now on `main`** (above). Spike work is throwaway, and only durable
    infrastructure lands, as its own commits.

25. **Required entries.** The registry holds a `required` set (initially `init-quarto-meta-init`, `init-quarto-custom-meta-init`,
    `normalize-capture-reader-state`, `flags`, in default order, which is the order the loader asserts; the earlier order failed
    the loader). A profile must still name them; the loader asserts each is present once and in default order; `required` is a
    third classification status (plan 03).
26. **Plural `filters=` entries are atomic registry entries named by the parent** (seven of them); the
    loader hands the original entry tables through and does not re-expand them (plans 05, 06).
27. **Two fixture classes.** "q2-reachable" fixtures are rendered through q2; "synthetic" fixtures are
    recordings with a hand-edited input, captured at the baseline. A synthetic fixture satisfies a mutation
    check, but only q2-reachable fixtures count as evidence for `kept`; an entry only a synthetic fixture
    exercises is q2-dead (plans 04, 06, 07a). In particular, `post-render-docx-fixups`
    is q2-reachable (q2 respells `alt` as `fig-alt` and relies on it) and takes a q2-reachable fixture;
    `pre-shortcodes-filter` has `reach: none` because its gate flag is never set; and no synthetic fixture
    was found for `crossref-preprocessTheorems`. Only `pre-contents-shortcode-filter` and
    `pre-combined-hidden` are satisfied synthetically.
28. **The interference screen has four signals;** the fourth is the member-level leave-one-out output
    diff (plans 04, 06).
29. **The profile\'s `excluded` table is generated one way from plan 06\'s ledger.** Its schema has an optional `formats` list and
    an optional `when`, for example `when = { param = "single-file-book" }`, which applies only when that parameter is truthy.
    q2\'s profile omits `resource_refs_image` only when `single-file-book` is set (plan 08, row 9), and a static, per-format table
    cannot say that. The ledger gains the same column. `when` differs from `gate`, which records the parameter an entry self-gates on.
    The classification test resolves per format,
    and once per declared `when` condition as well as with none, and requires every omitted name to match an entry for that
    condition. A `required` name never appears in `excluded`, with or without `formats` or `when`: otherwise a row excluding, say,
    `init-quarto-custom-meta-init` for epub would pass classification and fail only in the loader, at a user\'s render. q2\'s
    classification test enforces it; dropping a required entry means changing the repo\'s `required` set. `when` is additive, so
    `api_version` does not bump. Rejected: enumerating every parameter combination with no record of the omission, and classifying
    only the default context. Plans 03, 06, 08.
30. **Tier 2 and interference rulings so far.** `engine_escape`: side `rust`, q2\'s profile drops the
    member. Citation and license metadata: dropped on the pandoc leg once `normalize` is split into named
    steps (plan 05); authors normalized twice is kept, as in Quarto 1 (decision 100). Para image handler: kept, side `lua`, with
    the `image_alt_encode.rs` workaround. `finalize-bookCleanup`: kept, side `rust-relies-on-lua`. The
    `.hidden` footnote is parked with the `strip-notes-from-hidden` ruling. All other Tier 2 candidates
    are open.

31. **Commit messages are rewritten owner-less.** A bare `#N` becomes `quarto-cli#N`, a qualified
    `owner/repo#N` becomes `repo#N`, and each seeded commit gets a `Quarto-CLI-Commit:` trailer added in
    `--commit-callback`. A throwaway-repo test showed that `owner/repo#N`, a bare issue URL and a markdown link
    all add a backlink, that keywords with the first two also close the issue, and that only the owner-less
    form does neither. Q1 tags are not carried (plan 01).
32. **The first push is rehearsed in a private staging repo** with the same name on the user\'s personal
    GitHub account (Gate 2; plan 01). The public push sends the rehearsed local branch\'s commits (decision 71); the README\'s filter-repo command reproduces only the seeded part.
33. **Refs, cadence, import and sunset.** Split tags are `split/<release>/<tree>`; releases are
    `vMAJOR.MINOR.PATCH`, cut when content changes; the import is a hybrid (weekly dry-run with one rolling
    issue, a PR monthly or on demand); the review date for "Q1-safe" is 2027-06-30, or six months after the first public
    push if that is later (decision 11; plans 01, 02, 07).
34. **A null-seam rehearsal of 07a runs right after plan 01a** (plan 07, "07.1"), and 07a\'s smoke subset adds
    html, revealjs, dashboard, JATS and asciidoc.
35. **The assembly schema is named segments mirroring Q1\'s group tables** (`init`, `shim`, `normalize`,
    `pre`, `crossref`, `layout`, `post`, `finalize`), concatenated in Q1\'s order with the markers at fixed
    boundaries (plan 03).
36. **The subtree merge commit is the one accepted exception to the linear-history preference** (Landing; the
    julia-engine subtrees are the precedent).

37. **Row 9 mechanism: split `resourceRefs()` into two members** of `init-metadata-resource-refs`,
    `resource_refs_image` (the `Image` handler) and `resource_refs_raw` (`RawInline` and `RawBlock`);
    `resourceRefs()` stays as `combineFilters{image, raw}`. q2\'s profile lists `file_metadata` and
    `resource_refs_raw` and omits `resource_refs_image` when `single-file-book` is set (the patch skips image
    re-anchoring only then; an ordinary document runs both members). Dropping the whole member or entry also drops the raw-HTML
    re-anchoring that q2\'s patch keeps (verified on a single-file-book fixture; nothing else needs
    `file_metadata()` there). The split is Q1-neutral (the two members handle disjoint node types; 51 of 52 real Q1
    renders identical, the one difference being row 11). Plans 05, 06, 08.
38. **Per-tree splits are published with `git filter-repo --subdirectory-filter`, not `git subtree split`.** About
    6 s for six trees against 6.3 min, one root against two, 17 commits against 2,769 on the beamer branch;
    deterministic, and append-only when `main` grows (verified). The tool version is pinned in CI, and each release
    re-splits the previous release in a fresh clone and fails if any published `split/<release>/<tree>` tag
    differs; published tags never move. The split commit ids are pinned by q2 and Q1, so the choice is fixed before
    the first push. Plan 01.
39. **q2\'s staleness alarm is a gate before the first public push, and it lands early on q2\'s `main`** (Gate 6). Without it the
    tracking machinery goes quiet, and the first real pull lands as one large hand-resolved batch. The alarm part of plan 02b\'s
    scheduled pull check lands before the push, as its own small PR on q2\'s `main`; the rest of that workflow follows once the
    repo is public. Before the subtree lands, the alarm compares Q1\'s `main` with the frozen base commit (`4550edb47`, plan 00\'s
    commit) and measures the lag the first real import must absorb, because `QUARTO_CLI_PIN` (`crates/quarto-core/src/pandoc_filters/mod.rs:32`) is still `v1.11.6` on `main` (plan
    00\'s refresh stays on the unpushed branch) and comparing it would fire every night; after the subtree lands it reads
    `PINS.toml`. It warns on six-path lag only: the frozen base\'s commit date is not a trigger, so the alarm stays silent while
    no six-path commit has landed. The `import-dry-run` check is skipped until the repo is public. Gate 6\'s evidence is one
    successful run in `gh run list --workflow=pandoc-resources-pull-check.yml --branch main`, because a scheduled workflow runs
    only from the default branch and `PINS.toml` reaches `main` only with the first push. Rejected: relaxing Gate 6 to "wired",
    keeping `QUARTO_CLI_PIN` with a rolling issue open from day one, and a wiring-only gate. Plans 02b, 01.
40. **The Q1 differential runs at the end of each of plans 05, 03b and 08c**, not only at 07a, widened to revealjs, JATS and one
    extension; the harness is the one 07.1 builds. The "08" differential is plan 08c\'s (08a and 08b carry none), and 08c starts
    after 08b so that it cannot end before the Lua seams land. Rejected: a differential in 08b as well. Plans 05, 03b, 08c, 07.1.
41. **The rule 4 (`@handle`) rewrite stays as applied** (backslash added to the lookbehind; the `@reactive.Calc` and
    `@exm-boids` over-matches accepted). Plan 01.
42. **The ledger bootstrap is written in plan 03**: one `kept` row per registry name, and the ledger schema gains `gate`, `owner`,
    `revisit` and `formats`, so the `excluded` generator and its drift test exist before the first push. q2\'s profile runs every
    default entry today (93 at v1.11.6, 94 at Q1\'s head), so the generated table starts empty; plan 06 only appends rows as
    rulings land and stays non-gating. The generator is an xtask in q2 beside `gen_math_spec.rs`. Plans 03, 06.
43. **The census and signal 4 move from plan 04 to plan 06**: the census needs plan 03\'s registry and signal 4 needs plan 05\'s
    member names, and neither gates the push. Plan 04 keeps identity mode, the corpus, the request manifest and the mutation
    check. Plans 04, 06.
44. **The lost `--follow` history of the moved files is accepted**. The README says so and names the trailer. Plan 01.
45. **Where the Tier 2 Lua is unreachable is q2\'s responsibility, and the plans keep the Lua for now.** All of Tier 2 will
    eventually be implemented in q2, and the QPR work does not wait for it, so the Lua stays. Plan 04 adds labeled and
    document-level-option twins to the corpus; the gap list is
    [research-reachability-gaps.md](2026-11-19-quarto-pandoc-resources/research-reachability-gaps.md). The Rust fixes for the gaps
    are outside the epic but come before the q2 PR. The epic\'s identity proofs stay bug for bug and its gates do not wait for the
    fixes. After the epic closes, the fixes continue on the same development branch, each as its own change with the user\'s
    per-feature ruling first (port to Rust, or forward the option to the Lua; forwarding `tbl-colwidths` meets quarto-cli#14778),
    and each declaring its expected output diff instead of claiming identity. They are tracked in a follow-on plan written when
    the epic closes, from the gap list in the reachability note, not as braid strands. Landing step 4.

46. **The Q1 default-list identity check compares against a list generated from Q1 itself**, not a hand-recorded fixture. The
    expected list comes from running Q1\'s own `main.lua` at the commit `PINS.toml` pins, with a dumper and a
    `QUARTO_FILTER_PARAMS` blob captured from a real Q1 render; the check compares name, order, `traverser`, `flags` and plural
    shape with the seamed loader\'s list. It runs on every repo PR, on every `import/*` PR and in the weekly dry run (with the
    patches applied in a scratch worktree). The loader\'s default groups stay hand-written. Why: an earlier hand-written copy lost
    `pre-citation-title` and `finalize-section-ids` at Q1\'s head with no error, and replaying v1.11.6 to the base on a seamed
    tree loses entries whenever a `main.lua` conflict is resolved by keeping the seam side (spike item 7, verified). The check
    does not see an entry merged in Q1\'s old `filter = <call>` shape, because the dumped entry equals Q1\'s; decision 54 makes
    the loader reject it. The repo\'s CI therefore needs a Q1 clone at the pin. Plans 01, 03, 05.
47. **Folded into 21.** The classification test runs in q2\'s CI, not the repo\'s.
48. **Folded into 29.** A `required` name never appears in `excluded`.
49. **Folded into 45.** The Rust fixes for the reachability gaps are outside the epic but come before the q2 PR.
50. **Q1\'s `COPYRIGHT` gap is raised in the 07b conversation, and the README says nothing about the relicense.** The
    repo\'s own `NOTICE` is complete; per-tree subtrees do not carry it to Q1, so the user proposes that Q1 fill its
    empty `COPYRIGHT` exceptions from it (plan 07, question 15), outside the epic. No README line about the
    2023-11-15 GPL-to-MIT relicense (plan 01).
51. **Gitleaks runs over the full staged history in the private staging rehearsal** (plan 01). A first run over an earlier staging
    checkout (the seeded history plus the seam and CI commits) found no leaks (gitleaks 8.30.1, 2,369 commits, merge diffs not
    scanned). The token-pattern scan in `check-history` stays.
52. **A Typst partial the repo adds is a declared Q1 change, enforced in CI.** `CONTRACT.md` says a new partial referenced from a
    Typst template goes on the declared-Q1-changes list (`scripts/ci/q1-declared-partials.txt`) with the one-line `format-typst.ts` addition (this is not the differential
    allow-list of decision 130) and does not land before Q1 carries it (generalizing decision 20 beyond `editorial-marks.typ`); a repo CI check compares the referenced partials with Q1\'s staged
    list at the pin. That list is the only place where Q1 enumerates files the repo adds. Plans 03, 01.
53. **The pruning ledger lives at `crates/quarto-core/filter-host/ledger.jsonl`**, next to the profile whose `excluded` table it
    generates, outside the embedded `filter-host/filters/` directory (so not in the share tree or its hash). It is
    a build input of the `gen-excluded` xtask and the drift test, so it does not live under `claude-notes/`; the
    `ledger.md` summary and review diffs stay beside plan 06. Plans 06, 03.
54. **The registry rejects `filter` and `filters` on a default-group spec**. Every spec in the segments that `default_groups()`
    adds, including `quarto_ast_pipeline_specs()`, must build its filter through `make` (or `members`); `add_entry` fails through
    `fail_()` (an `assert`, because Quarto overrides `error`) with a message that names the entry and says to use `make`. The shim
    segment and entries a profile adds through `register(registry)` keep the fallback, because they hand over filters already
    built. Why: spike item 7 showed the real `import-from-q1` merging Q1\'s definition-list entry in the old `filter = <call>`
    shape inside the seam\'s specs with no conflict; `luac -p`, the loader and decision 46\'s identity check all accepted it,
    since `materialize()` falls back to `spec.filter`. A wrong-shape entry is built even when a profile excludes it, which defeats
    the laziness that pruning relies on. With the rejection the loader aborts, the identity dump comes out empty, and the identity
    check that already runs on every `import/*` PR and in the weekly dry run fails. Rejected: a static lint over the spec files
    (pattern matching over Lua source; it misfires on a `local filter` variable) and accepting the gap. Plans 05 (where it lands,
    decision 55), 03, 01. Decision 56 says how the loader tells default specs from profile entries.
55. **Plan 05 lands the registry skeleton; plan 03 adds the profile.** Plan 05 runs first but its bundles live "behind the
    registry", which plan 03 used to deliver. Plan 05 lands the registry module, the default groups, `materialize`, the no-profile
    loader with its explicit-path helper and the `QUARTO_HOST_DUMP` hook, identity test first; plan 03 adds profile discovery,
    `register`, `assembly`, modes, services, the `required` set and the contract. Plan 05 proves member dropping without a
    profile: its loader has no profile discovery, so it tests the bundle builder with luaunit (a member list minus one; the
    remaining consecutive members re-bundle into one traversal), and plan 03 runs the single-file-book drop-member test through
    `--share-dir` with a throwaway profile. Rejected: running plan 03 first, a test-only profile hook in plan 05, and moving all
    of the drop-member testing to plan 03. Plans 05, 03.
56. **A profile registers through a facade, into the shim only.** The loader adds the default groups through an internal call that
    validates every spec and member (no `filter` or `filters`). `register` receives a facade exposing only `add_entry` and
    `add_segment`; it marks its entries as profile-made, accepts only the `shim` segment, and rejects a `members` bundle (a
    profile may drop members, never define bundles). The registry is sealed after `register`, and the standalone pipeline
    materializer (`quarto_ast_pipeline()`) uses the same validation. `materialize()` keeps the `filter` fallback only for
    profile-made entries. The loader concatenates segments in Q1\'s fixed order with markers at fixed boundaries (decision 35), so
    a segment the repo does not define has no position; q2\'s profile needs only `shim`, and any other segment name fails. A new
    placement, should one be needed, is a contract change in the repo. Why: in the prototype, `add_entry` sees only a segment name
    and `register` gets the live registry, so a profile could append to `pre` or edit `registry.specs`. Rejected: letting profiles
    add entries to default segments, and `add_segment(name, {after = <segment>})`. Plans 03, 05.
57. **A release publishes its split tags only from a green commit on `main`**. On a tag event the publish job first checks `git
    merge-base --is-ancestor $GITHUB_SHA origin/main`, and it `needs` the CI workflow (called through `workflow_call`) to pass on
    that commit, because the tags it pushes never move. Each release is recorded as a GitHub Release carrying a schema-versioned
    `manifest.json` asset (decision 72; the release commit, and per tree the split commit id and tree id; plan 01b); the notes are
    a rendering of it. Bumping the `git-filter-repo` pin is a deliberate MAJOR event under a written rule in `RELEASING.md`, since
    it can change the ids the re-split guard compares (decision 38). The publish job creates the Release when it is absent and
    otherwise uploads with `gh release upload --clobber`, and the organization\'s immutable-releases setting is checked before the
    first public run. Rejected: the ancestry check alone. Plans 01, 01b.
58. **The user opens each import PR locally**. A PR created with `GITHUB_TOKEN` triggers no `pull_request` workflows, so the
    identity check and check-history\'s import mode would never run on it, and a conflict needs a person anyway. The weekly
    workflow only dry-runs; the user runs `import-from-q1` and pushes `import/<sha>` with their own credentials, and a new import
    PR closes any older open one. Rejected: a workflow with an app token. Plan 01.
59. **The repo ships a Q1-side subtree check**. `scripts/verify-q1-subtrees` reads a release\'s `manifest.json` asset (decision 72) and, in a Q1 checkout, checks that each prefix\'s tree id (`git rev-parse HEAD:<prefix>`) equals the manifest\'s tree id,
    that all six rows come from one release, and that each recorded split descends from the previous one (refusing a rollback the
    pull tool would skip silently). `CONTRACT.md` gets a short Q1 pull runbook: merge commits only, never rebase, all six rows
    from one tag, a rollback by hand. Why: every trap in plan 07 was prose, and 07b is outside the epic. Rejected: leaving it to
    07b. Plans 01, 07.
60. **Folded into 39.** The alarm lands early on q2\'s `main` as its own PR; Gate 6\'s evidence is one successful run on `main`.

61. **Gate evidence is bound to commits.** Gates 2 and 4 record the repo SHA they ran on, and every q2 gate records the q2 commit.
    The repo tip pushed publicly must equal the SHA of Gates 2 and 4, or both re-run at the new tip. After the final squash, the
    re-add and the last rebase, plan 10\'s `comm -13` check, run with `--no-renames`, prints exactly
    `dev-docs/pandoc-resources-pins.toml`, plus `resources/vendored.toml` when `main` did not change it (the two files the xtask
    writes outside the prefix `resources/pandoc-resources`). For each file that both `main` and the development branch changed, a
    comparison of the two patches (`-U0`, hunk headers filtered out) must print nothing, or only lines that a conflict resolution
    legitimately alters; a second mutation check covers a dropped edit in such a file (verified in a scratch repository). OLD-BASE
    is recorded in plan 00. The replay oracle and `cargo xtask verify` (with the WASM leg) re-run on the assembled branch before
    the q2 PR. Why: 07a and Gate 5 can still add repo commits after Gate 2, and Landing step 2 re-checked only the subtree tree.
    Rejected: a single re-run at the end without SHAs, and leaving it as it was. Plans 01, 02, 07, 10.
62. **Folded into 39.** Before the subtree lands, the alarm compares Q1\'s `main` with the frozen base commit.
63. **Folded into 55.** Plan 05 proves member dropping without a profile; the replay-based drop-member test is plan 03\'s.
64. **Folded into 56.** `register` accepts only the `shim` segment.
65. **Folded into 29.** A conditional omission is classified through an optional `when` on `excluded`.

66. **The pin is recorded as a 40-character commit sha** in the README line, `resources/vendored.toml`,
    `QUARTO_CLI_PIN` and `ROUTE_N_ARITY_RECORDED_AGAINST_PIN` (amends plan 00\'s "commit and nearest tag"). Q1\'s head
    has no tag, and plan 02 compares the constant with `PINS.toml`\'s commit, so a sha in plan 00 means plan 02
    changes no format. Rejected: a tag now and a sha in plan 02 (two edits to the same tests). Plans 00, 02.
67. **The Q1 params blobs are captured in 07.1, not in plan 00.** Plan 00 is q2 only and has no Q1 dev tree, Deno 2.9.8 or dumper
    to check a blob with; 07.1 has all three. One blob per format (typst, html, docx, latex), path-valued keys scrubbed because
    the files land in a public repo, checked in as `scripts/ci/q1-params-<format>.b64`. Plan 07.1 commits the four blobs and
    `scripts/q1-differential` to the repo\'s `main`. Plan 01c writes the whole identity job (plan 05 owns the registry, the
    `QUARTO_HOST_DUMP` hook and a luaunit test of the hook, and does not edit `identity.sh` or the CI job). The job is red with
    "no loader" until plans 05 and 03a land the loader, and it stays red until 07.1 commits the blobs; it closes after 07.1 and
    before Gate 2, and Gate 2 needs plan 01c. Rejected: keeping the capture in plan 00 with the recipe spelled out, stub blobs in
    plan 01 (Gate 2 would prove less), and moving the identity job into 07.1 (Gate 2 would lose the check). Plans 00, 01c, 05,
    07.1.
68. **Windows and second-machine checks** (amends "Not verified"). Windows is now in CI on `main` as a manual
    `workflow_dispatch` of `test-suite.yml` with `runners` set to `["windows-latest"]`, so the subtree-checkout check
    runs on the q2 PR: after it opens, dispatch it on the assembled branch and record the result (Landing step 4; it
    follows the first push, so it cannot gate that push). The recordings recapture is repeated on a Linux runner after
    plan 00 through the new `--out-dir` option, and it requires zero diff for the 18 strict files plus normalized
    epub (plan 04). Rejected: accepting either as a residual risk. Plans 02, 04.

69. **Folded into 67.** 07.1 commits the four Q1 params blobs and `scripts/q1-differential` to the repo\'s `main`; the identity
    job closes after it.
70. **The repo carries a recapture script and a guard against a stale blob.** `scripts/capture-q1-params <format>
    --q1-root` builds the fake root from a full `git archive` of the pin, captures, scrubs path-valued keys and
    verifies; it vendors the 91-line capture wrapper that q2 keeps as `scripts/pandoc-capture.sh`. The weekly dry run
    fails when the Lua\'s `param()` key set minus the blob\'s key set is non-empty and the key is not in an explicit
    allowlist. Why: the import report\'s key diff names the `param()` reads but cannot tell whether the blob carries
    the value, and both sides of the identity check read the same blob, so a gated entry passed silently (Q1 PR 14170
    adds a TS-supplied param, which is this case). Rejected: the guard alone with the recipe left in prose, and
    neither. Plans 07.1 (script), 01c (guard).
71. **Staging stays until the q2 PR merges, and its evidence is exported.** The private staging repo is kept until the
    q2 PR merges. Gate 2\'s evidence is `gh run list --json databaseId,headSha,conclusion,workflowName` plus the
    exported logs (`gh run view --log`), as a file next to the plan, with the SHA (decision 61). A throwaway tag is
    rehearsed in staging with the same ruleset and required-check names. The ruleset forbids deleting `v*` and
    `split/**` tags, so `RELEASING.md` states that the ruleset has an admin bypass for the releaser (a failed first
    publish cannot otherwise be retried). The public push sends the rehearsed local branch\'s commit objects; a repeat
    of the filter-repo command reproduces only the seeded part. Rejected: exporting logs only, with no ruleset
    rehearsal and no bypass note. Plans 01b, 09.
72. **The release manifest is a `manifest.json` asset.** The publish job uploads a schema-versioned `manifest.json`
    (release commit; per tree the split id and tree id); the release notes are a rendering of it;
    `scripts/verify-q1-subtrees` reads the asset. `commit-map` is already an asset. Why: release notes are human text,
    and an edit or template change would break a parser silently. Rejected: parsing the notes with a pinned template.
    Plans 01b, 07.2, 10.
73. **Row 12\'s epub appendix stamp is a post-merge epub-only pass** (amends plan 08\'s row 12 design).
    `fn stamp_epub_appendix(&mut Pandoc)` is called from `single_file_render.rs:454` when the target is epub;
    `merge_book_chapters` (`merge.rs:345`) and its callers keep their signature. Rejected: an `epub` parameter on
    `merge_book_chapters`, which changes three callers and sets a precedent for passing a format flag into the merge.
    Plan 08c.
74. **The ledger derives the `excluded` status; "latest corpus" is file order.** A row derives `dropped` iff `side == rust`, else
    `inert`. A row with `verdict == excluded-pending` stays in the list and emits no table row, so the table\'s statuses are
    `inert` and `dropped`; the ledger row names a fixture on which the entry runs, so the Tier 2 ruling can read it (this keeps
    decision 45 and avoids a clash between the table and plan 06b). `fixture` is required on `excluded-pending` rows and is
    checked against `06-evidence/census.jsonl` when that file exists. A row that becomes excluded must carry `owner` and
    `revisit`, and `gate` too when it derives `inert` (a `dropped` row\'s condition is its Rust twin); `gen-excluded` fails with
    the entry name when one is missing. An entry with no known gate stays in the list until someone finds the gate, or writes the
    Rust replacement and marks `side = rust`. The latest corpus is the `corpus_id` of the last real row in file order (the ledger
    is append-only and the generator takes the last row per name). Staleness applies only to rows that would exclude a name: a
    name whose last excluding row is from an older corpus fails classification until it is re-judged, a stale `kept` row leaves
    the name in the list and passes, and with no real row yet every name reads as `kept` and the table is empty. Plan 03b carries
    the ledger schema table. Rejected: an explicit `status` column that can disagree with `side` and `verdict`. Plans 03b, 06a, 06b.
75. **A whole-bundle removal is one parent row with `members_removed`.** Plan 05 forbids naming a bundle by its parent in an
    assembly, so a whole-bundle removal excludes each member, but leave-one-out proves only single-member removals. The parent row
    is verified by the combined run (06 stage 6), and `gen-excluded` expands it to member rows. The expansion runs after the
    per-name pass and replaces any older row for a listed member, bootstrap `kept` rows included; a member row from the same or a
    later real corpus than the parent row is an error, and so is a listed member that is `required` (decision 29). Rejected:
    per-member rows with a "joint-verified" note, which nothing mechanical enforces. Plans 03b, 06b.
76. **`removed` needs a run on a reachable fixture**. `removed` requires census `ran = true` and the gate true on at least one
    q2-reachable fixture of every format the profile still serves, or the gate key proved absent by the `inert` test; TeX-family
    names run the TeX tier in the per-entry run or are pinned by the pin class. The `inert` test builds the blob from a fixture
    that uses the feature; `excluded-pending` (it emits no table row) needs a ledger row that names a fixture on which the entry
    runs; `dropped` needs a named Rust test or transform path plus a fixture showing that the Lua output equals Rust\'s, recorded
    in `evidence`; `reach` means "the entry ran in a trace on a q2-reachable fixture". Rejected: relying on the combined gate
    alone, which cannot say which entry broke. Plans 06a, 06b, 03b.
77. **The nine child plans become twenty, so that every dependency is on a complete plan.** Plans 01, 02, 03, 04, 06,
    07 and 08 split; 05 and 00 stay; plans 09 (gates and first push) and 10 (final assembly) hold what was the epic\'s
    "Gates" and "Landing". Old plan numbers stay as prefixes; the mapping table below gives old to new. Plans all.

78. **Folded into 40.** Plan 08c starts after 08b, and the "end of 08" differential is 08c\'s.
79. **The permission list gains rows 0, 2b and 3a** (amends decisions 60 and 71). Row 0: the staleness-alarm PR on q2
    `main`, its merge and one workflow dispatch (Gate 6 needs them before the first push). Row 2b: the staging
    repo\'s administration (a throwaway tag pushed and deleted, the ruleset and settings, workflow dispatches).
    Row 3a: the push of the `q1/base` tag to the public repo, before `main`, because the public CI runs `scripts/check-history`
    against it. Permissions 1 and 2 are given when the staging work begins (plan 01a), and their evidence is recorded in
    `09-evidence/`. The public repository already exists and is empty; the epic does not create it. Plans 09, 02b, 01a, 01b.
80. **`RELEASING.md` carries the ruleset and settings payload** (resolves the circular reference between plans 01b and 09). The
    tag ruleset (target tag; `refs/tags/v*`, `refs/tags/split/**` and `refs/tags/q1/**`; rules `update` and `deletion`; the
    repo-admin bypass), the settings call, the aggregate required-check name and a read-back by ruleset id (the listing call `gh
    api .../rulesets` shows no rules, so the `jq` of plan 09\'s ruleset check is the read-back) live there, and the same payload
    is applied to the staging repo first (permission 2b). Plans 01b, 09.
81. **Folded into 67.** The repo identity job is written wholly in plan 01c.
82. **How a repo commit reaches q2.** Plans 05 and 03a replay with `--share-dir <the repo\'s staged tree>` and make no q2
    commit. Plans 03b, 08a, 08b and 08c pull the subtree (`cargo xtask pull-pandoc-resources pull --from <clone> --ref <carry tip>`; decisions 128 and 141)
    and regenerate `pandoc-request.golden.json` in that q2 commit. Plans 02a, 04a, 05, 08a.
83. **The golden file moves in a fixed order.** 03b, then 08a, then 08b, then 08c, each regenerating the golden last, after
    its final Lua change, in its own commit. 08a therefore starts after 03b. Plan 09 records Gate 5\'s SHAs after 08c.
    Plans 03b, 08a, 08b, 08c, 09.
84. **No repo commit is pulled into q2 before plan 04b is done** (protects decision 61\'s baseline id). Plan 05 uses
    `--share-dir` (decision 82) and plan 03b starts after 04b. Plans 04b, 05.
85. **Prototype inputs are committed first.** Plan 00\'s first items copy the spike and the CI-script prototypes
    into `claude-notes/plans/2026-11-19-quarto-pandoc-resources/prototypes/` (any `.qmd` stored there is named `<name>.qmd.txt`
    so the strict notes render does not treat it as a note) and create `09-evidence/`; plan 04b writes the eleven reachability-twin fixtures. Plans 00, 01b, 01c, 03a, 04b, 05.
86. **Folded into 74.** A row that becomes excluded must carry `gate`, `owner` and `revisit`.
87. **Folded into 75.** A `members_removed` expansion overrides older rows.
88. **The generated `excluded` table is a sibling file.** `gen-excluded` writes it to
    `crates/quarto-core/filter-host/filters/modules/quarto-host-excluded.lua`, next to the profile (the ledger stays one level up,
    outside the embed root); the profile loads it through the loader\'s explicit-path helper, and `--check` compares bytes after
    CRLF normalization. The file name is fixed in plan 03b\'s first commit, and plan 03a and `CONTRACT.md` name it. Plans 03a, 03b.
89. **Folded into 74.** Staleness applies only to rows that would exclude a name.
90. **Row 14\'s fallback is pre-approved, and the byte check runs first** (amends plan 08c\'s conditional). If q2\'s Typst
    bytes differ with the glued guard, put a newline inside the `$if$` body. Q1 stays identical because the body is emitted
    only when the variable is set. The comparison with pandoc 3.13 is the first item of row 14. Plan 08c.
91. **Q2-side gates and reports are explicit.** Plans 02a, 02b and 03b run `cargo xtask lint`, `cargo nextest run -p xtask` and
    the Windows cross-check; 02a also requires the WASM leg of `cargo xtask verify`; 02a and 03b record an end-to-end `q2 render`
    (docx and typst) with the invocation and an inspected snippet; every plan that regenerates a golden or adds recordings reports
    the count and one line per change; every plan that changes embedded bytes names the rebuild chain.
    A build script watches every embedded root, so `include_dir!` re-embeds a file added inside one; decision 166 says which
    build script watches which root. Plans 02a, 02b, 03b, 04b, 08b, 08c.
92. **The staleness alarm\'s logic is an xtask subcommand.** `cargo xtask pandoc-resources-lag` holds the lag arithmetic, the
    warning-not-failure rule and the dry-run skip, with unit tests over a fixture clone under `nextest -p xtask`; the
    workflow only calls it. Plan 02b.
93. **Each worker has its own checkout.** Shared-repo plans run in `git worktree add ~/src/quarto-pandoc-resources/.worktrees/<plan>` off the repo\'s
    `main`, and `main` advances only by fast-forward or `merge --no-ff` of a finished plan branch. q2 plans run on topic
    branches off `feature/quarto-pandoc-resources` (`.claude/rules/worktrees.md`), merged `--no-ff`; the integration branch is never
    rebased after 02a adds the subtree. `q2-carry` is one unpushed branch: one worker at a time rebases it, the plan whose checklist says so. All plans.
94. **Plans 06a and 06b start after plan 10.** Plan 06 writes files that Gate 5 hashes and edits the profile, so it waits for the
    assembly. The ledger rows that plan 08b appends by hand are pre-loop exceptions to plan 06b\'s evidence-gated loop, with
    plan 04b\'s `corpus_id`. Plans 06a, 06b, 08b, 10.

The implementation details of these decisions (embed root and generated file name, dump hook and
environment, failure message texts, `.gitattributes` lines, CI token split) are in the plans and amend decision 88\'s file location.

95. **q2 has a downgrade path, never a revert.** `cargo xtask pull-pandoc-resources pull --ref <older v* tag>` is allowed to go
    backwards, prints `downgrade`, and rewrites the manifest, the pins file and the `vendored.toml` version; a `git revert` of a
    subtree merge is forbidden (it leaves the `git-subtree-split` trailers behind). q2\'s equivalent of the repo\'s no-delete tag policy:
    pull only `v*` tags, and withdraw a bad release by publishing a higher tag whose notes say not to pull it. Plans 02a, 01b.
96. **A pull is checked against the release, and a human reads it first.** A release `pull` compares the tag\'s tree id with
    `manifest.json` and accepts only `v*` tags at or after v0.1.0, so a downgrade may name v0.1.0 itself. `manifest.json` carries
    `root_tree`, the tree id of the release commit, and `pull` compares it with `<tag>^{tree}`; decision 122 says which policy
    applies to which source, including the nightly pull-check. The runbook says to read the diff before running any test and
    states the trust level (repo Lua is as trusted as the q2 binary). No Lua-pattern scanner and no CODEOWNERS file are added;
    both stay open for the user. Plans 02a, 02b, 01b.
97. **Contract skew is loud.** The loader rejects unknown profile keys and unknown `excluded` fields, naming the key; the schema
    carries the `param()` table, checked against the lock file; q2 keeps an `unsupplied_params` list and a test that every
    non-excluded filter\'s param is supplied or listed. `api_version` still bumps only for breaking changes. Plans 03a, 03b.
98. **Amended by 166.** Decision 166 replaces the earlier claim that `crates/quarto-core/build.rs` calls `watch_dir` on every `include_dir!` root.
99. **Plan 10 records a docs decision.** Each user-visible change gets a usage-level docs line or `no docs change, because ...`. Plan 10.

100. **Authors are normalized twice, as in Quarto 1: the Rust pass stays and the Lua author step stays.** `main` now
    rewrites object-form `author` entries to plain names before pandoc runs and keeps the raw entries in `authors`
    (`pandoc_filters/author_names.rs`, GH #1316; the same split as Quarto 1\'s `pandoc.ts`). `authors.lua`
    (`modules/authors.lua`, `processAuthorMeta`) reads `authors` and writes its normalized structure back to
    `authors`, so the plain `author` survives for pandoc\'s writers. The Lua step also builds affiliations (ids,
    merge with the `affiliations` and `institute` keys, undefined-reference failure), numbering, `by-author`,
    `by-affiliation`, `funding`, title-block labels and the `biblio-config` default, none of which the Rust pass
    does. So the pandoc leg keeps the Lua author step; plan 05 does not split it out and plan 06b does not
    test dropping it. The decision settles the "authors-twice" question in decision 30 and in plans 05 and 06a.

101. **Identity mode compares stderr on every recording and fails on unrecorded output.** After normalization the driver fails
    when the replay wrote stderr and the recording has no `stderr.txt`, or when the two differ. A mutation test (a warning added
    to a scratch `main.lua`) must fail all 24 recordings; today it passes all 18 strict replays. Every plan that cites a
    replay-oracle result records the replayed count, because the oracle skips without pandoc 3.13. Plan 04a.
102. **The `post-render-docx-fixups` mutation is a done-condition of plan 04b.** Disabling the `Image` handler\'s
    `image.caption` line must fail the identity driver, which needs the `alt=` docx fixture. A green identity run before
    that fixture exists does not count. Plan 04b.
103. **Permission rows 0 to 2b are given in the plans that produce them; plan 09 records them.** Row 0 in plan 02b,
    row 1 in 01a, row 2 in 01b, 07.1 and 01c, row 2b in 01b. Rows 3a to 5 are asked for in plan 09. Plan 09.
104. **Plan 02b merges to `main` before plan 02a starts.** The two plans edit `pandoc_pin.rs`, `AGENTS.md` and the xtask
    registration; 02b owns the first edit and 02a rebases onto it. The graph changes: 02a starts after 00, 01a and 02b;
    02b blocks 02a and 09. The epic table, the lanes paragraph and both plan headers say so.
105. **Plan 01a creates a `CONTRACT.md` stub.** Plan 01b adds the release runbook section and plan 03a fills in the contract, so
    the README link resolves from the first commit; plan 01a\'s README item says so.
106. **The contract carries the construction order.** `CONTRACT.md` and `profile_contract.lua` (`construction_order`) state
    it beside the assembly order, and a luaunit test generates it from Q1\'s own `main.lua` and fails on a difference. Plans 03a and 05.
107. **The marker-pair count is a repo test.** Every file Q1 inlines carries exactly one `-- [import]` / `-- [/import]` pair, and
    no seam text contains either marker; the test derives the inlined set, reading the files `buildFilter` inlines instead of
    listing them (today `main.lua`, `quarto-init.lua`, `crossref.lua` and `normalize/normalize.lua`, each with one pair, while
    `qmd-reader.lua` has none); plan 07.2 repeats the count in Q1. Plan 03a.
108. **Plan 07.2 checks that new luaunit files run in Q1.** The check matches `*.test.lua` only: `tests/unit-lua/luaunit.lua` is
    the library, not a test, and is not flagged. Every `*.test.lua` is in `LUA_TESTS` or has its own `.test.ts`. Plan 07.2
    neither edits nor checks `tests/timing-for-ci.txt`, which Q1\'s `update-test-timing.yml` bot regenerates, so a new `.test.ts`
    wrapper needs nothing there. Plan 07.2.
109. **The corpus manifest test has a per-format floor.** Each format has at least as many recordings as plan 04b built for it, so an
    accidentally smaller corpus fails instead of changing `corpus_id` silently. Plan 04b.

110. **Folded into 108.** The luaunit check matches `*.test.lua` only.
111. **Folded into 107.** The marker-pair test derives the inlined set.
112. **Plan 01c pushes to staging under permission row 2.** Its staging run says so, as plan 07.1 already does (decision 103). Plan 01c.
113. **`CONTRACT.md` gets a Contributing section** with recipes for a new filter entry, a new `param()` key and a new format, each
    ending in a named command and the test that fails if the step is skipped. Plan 03a.
114. **Rows 7 and 9 are outside decision 99.** Current q2 already carries both patches, so they change nothing against it. Plan 10.
115. **Folded into 96.** The pull rule accepts `v*` tags at or after v0.1.0.
116. **A recapture is reviewed.** The runbook requires reading every changed `reference/` file and `pandoc-input.json` diff, with the
    capture `date` churn filtered out, and tracing each remaining change to a line of `git log <old>..<new>`; otherwise the replay
    oracle compares a tree with its own output. Plan 02a.
117. **Plan 07.3 rehearses the Q1 revert** (amended 2026-12-22: this was an item of plan 07.1 that waited on plan 01b, with 01b\'s runbook waiting back on it; it is now plan [07.3](2026-11-19-quarto-pandoc-resources/07.3-q1-revert-rehearsal.md), after both, and the item-order caveat below no longer applies) in the scratch Q1 and records the procedure, and plan 01b\'s Q1 pull runbook states it
    instead of "a rollback by hand". The rehearsal uses local manifests: plan 07.1 builds two with `scripts/make-manifest` and
    passes them to `scripts/verify-q1-subtrees` by path. The rehearsal item waits for plan 01b\'s two script items, and plan
    01b\'s `RELEASING.md` rollback commands wait on the rehearsal result; the order is between items, so the plan graph does not
    change. The rehearsal and the empty allow-list are part of plan 07.1\'s Done-when. If the rehearsal leaves neither procedure
    working, the worker stops and asks the user; a Q1 branch reset is the user\'s decision after the rehearsal. Plans 07.1 and 01b.
118. **The `required` set stays in the shared repo\'s registry module**, not in a profile, the ledger or the entry tables; q2\'s profile
    cannot add or remove a name (as plan 03a states; decisions 25 and 48). Plan 03a.
119. **Folded into 88.** The excluded table is the sibling file `modules/quarto-host-excluded.lua`.
120. **Plan 02b\'s workflow file is byte-identical to the development branch\'s copy only when the alarm PR lands.** Afterward the file
    changes on one side until the final PR carries the other side\'s edits; a `main`-side edit conflicts with it. Plans 02a and 02b.
121. **Folded into 105.** Plan 01a\'s `CONTRACT.md` stub settles the README link.

122. **`pull`, `re-add` and `pull-check` have three source policies, selected by the form of `--ref`.** `pull` and `pull-check`
    have no default `--from`. `re-add` takes optional `--from` and `--ref`: with neither, it re-adds the recorded split from the
    stripped squash commit\'s own tree (the development rebases of plan 02a), and `--ref` without `--from` is an error. A `v*` tag always means the release policy: the xtask reads the release\'s
    `manifest.json` with `gh release download` from the repo `--from` names (or from the registry\'s upstream repo when `--from`
    is a local clone), compares `root_tree` with the tag\'s tree (decision 96) and requires v0.1.0 or later. A SHA always means
    the local policy: it needs a local `--from`, accepts any commit of that clone and skips the manifest check (the development
    pulls of decision 82), and a SHA with a remote `--from` is refused. `pull-check` has a third policy: it takes any ref of the
    repo (the nightly passes `main`\'s HEAD, which is no `v*` tag and has no manifest), skips the manifest check, and writes
    nothing outside its throwaway branch. The error and downgrade texts that print a `pull` command include `--from <the repo\'s
    URL>`. Plan 10 step 2 names `re-add --from <repo URL> --ref v0.1.0`, and plan 02a has a source-policy test for each case.
    Plans 02a, 02b, 03a and 10.
123. **Folded into 117.** The Q1 revert rehearsal uses local manifests.
124. **Folded into 74.** An `excluded-pending` row stays in the list and has no table row.
125. **Folded into 74.** `gate` is required only on rows that derive `inert`.
126. **The census writes `census.jsonl`; the loop driver writes `reach`.** The file is `06-evidence/census.jsonl`; each line is
    `{entry, member, fixture, format, ran, changed_ast, changed_output}`, where `member` is null on an entry\'s line and
    `changed_ast` and `changed_output` are null on a member\'s line; a member gets a per-member `ran` from a probe in the
    bundle\'s combine. The driver joins it with plan 04b\'s fixture `class` (`q2-reachable` or `synthetic`) to derive `reach`
    (`q2`, `synthetic`, `none`) per entry. A fixture has a `class` and an entry has a `reach`. Plan 04b names the recording-set
    manifest `recordings/corpus-manifest.json`. Plans 04b, 06a, 06b.
127. **Folded into 96.** `manifest.json` gains `root_tree`.
128. **Each plan that changes the shared repo lands on `main`, then rebases the carry.** Each plan that changes the repo\'s Lua
    (plans 02a, 03a, 05, 08a, 08b and 08c; decision 93) lands its rows on `main`, rebases `q2-carry` onto `main` with the rows it
    replaces dropped, runs the replay oracle on the carry tip, records the carry tip, and has q2 pull with `--ref <carry tip>`
    (plan 03b pulls the carry tip, not `main`). Plans 08a, 08b and 08c carry the step in their per-row gate item. The plan that
    rebases owns the conflicts of its rebase and resolves each one by re-expressing the carried patch against the new code, not by
    keeping the old hunk, recording each conflict with its resolution. Plan 05 replaces no carry row; it re-expresses rows 3, 5, 6
    and 9, and it owns the conflicts in the `main.lua` list it replaces and the `resourcerefs.lua` Image handler it splits. Plan
    02a is the first plan to put q2\'s copies in `filter-host`, and its collision test rejects a file present in both places, so
    it rebases `q2-carry` with the rows for `quarto2-shim.lua` and the probe dropped before it runs `add`, runs the identity
    oracle on that tip and records it; plan 03b only turns the shim into the profile. Plan 08b lands the crossref module and its
    callers on `main` first, because they exist only in the carry, and its row 9 drops the carry\'s guard commit instead of
    reverting a repo commit. Plans 02a, 03a, 03b, 05, 08a, 08b and 08c.
129. **`scripts/q1-differential` takes `--q1-patch <name>`.** The first patch is `format-typst-partials`, row 14\'s one-line
    `format-typst.ts` addition; plan 08c\'s run uses it, and plan 07.2 step 7 reuses it. Plans 07.1, 07.2 and 08c.
130. **The differential allow-list takes rows 11, 16, 18 and 19.** Row 16, the `margintable` wrap of a margin table that takes the longtable path (quarto-cli#15561), is ruled as a guarded fix: it lands in the shared file with a guard so that the `tbl-colwidths` case, where Q1 already wraps the table, stays byte-identical, and plan 08a adds the allow-list entry for the plain case, where Q1 currently emits no `margintable`. Row 19, the Typst CSS translation of foot rows and intermediate body head rows (quarto-cli#15560), is ruled the same way as row 18: Q1 ignores the CSS of those cells and the shared file styles them, so plan 08a adds the allow-list entry with row 19\'s fixture. Row 18, the simple callout box\'s localized title in LaTeX (quarto-cli#15557), is a declared Q1 bug fix that the user ruled to land unguarded in the shared file: Q1\'s non-English simple-box title changes from the English category prefix to the localized `callout-<type>-title` term, and plan 08a adds the allow-list entry with row 18\'s fixture. Any other Q1 output change still needs a new ruling. The `editorial-marks` entry is not needed (the glued guard gives identical
    Typst output) and quarto-cli#15408 (stage 2 of row 12) is outside this epic. The allow-list has one grammar: one entry per
    line, `<fixture-path>`, a tab, `<output-file-or-glob>`, a tab and `<reason>`, and plan 07.1 writes the parser in
    `scripts/q1-differential`. Plans 07.1 and 07.2.
131. **A nonzero Linux recapture diff makes the Linux capture the baseline** and reopens plan 00; the user decides. Plan 04a.
132. **The pre-push check runs gitleaks at the Gate 2 SHA**, and a push-protection rejection stops the push until the user chooses
    bypass or rewrite. The first public push is row 3a (`q1/base`), not row 3. The stop states the cost of each choice first: a
    rewrite changes every seeded commit id, so it invalidates Gates 2 and 4, the staging SHAs, the six split ids, plan 07.2\'s
    evidence, the q2 pulls and plan 10, while a bypass invalidates nothing; neither is chosen without the user\'s own yes. Plan 09.
133. **Checkpoints and gates in the seam rows.** Plans 08a, 08b and 08c write each row\'s repo `main` SHA and q2 SHA beside its
    tick, so a stopped session names its last green commit. Plan 08b splits into two sessions (rows 5 and 1 to 3, then rows 7 and
    9). Plans 08a, 08b and 08c run the WASM gate on every row that changes embedded Lua. Plans 08a, 08b and 08c.
134. **The lock file holds `{api_version, schema_sha256}`**, with the param table and the required set inside the hashed schema; the
    param table is generated by a scan that resolves `k*` constant reads, so it reaches 75 keys, not the 68 a literal grep finds.
    Plan 03a.
135. **Plan 04b\'s cached smoke set is a breadth check only**: outside `corpus_id`, never cited as ledger evidence. Plan 06b\'s corpus
    is the six-format committed set (docx, epub, pptx, typst, gfm, odt). Plan 04b also lists plan 06a in `Blocks`. Plans 04b and 06b.
136. **Process gaps in plans 01b, 02a, 02b and 03a.** The 02b alarm PR is a cherry-pick on a topic branch off `main`, and its "After
    the first push" items wait for the final q2 PR. Before v0.1.0 the registry version is the pulled commit SHA. The pull-day
    runbook says to update the two pin constants and re-check the arity rows when the Q1 commit moves. The aggregate required check
    ignores expected-red jobs. Plan 03a pushes to staging and records the run that turns the identity and Windows jobs green.
137. **Plan 07.1 and 07.2 housekeeping.** The dumper item precedes the blobs; `scripts/pandoc-capture.sh` and the dumper join the
    commit and Done-when lists; the scratch Q1 root is named and kept outside the scratchpad directory; the path-leak grep runs on the
    staged diff before the blob commit. `Q1-DIFF.md` is saved as `09-evidence/Q1-DIFF.md`, and 07.2 verifies against a locally
    built manifest. Plans 07.1 and 07.2.

138. **The repo is pushed and tagged before the final assembly.** Plan 09 ends with the public repo and `v0.1.0` published; plan 10
    starts after that, and its step 2 re-adds the subtree once, from the `v0.1.0` tag under the release policy. Step 4 keeps only
    the q2 push, the PR and the Windows dispatch. This matches the order in "Landing" (repo, tag, re-add, q2 PR) and removes the
    second re-add. Plans 09 and 10.
139. **Folded into 122.** `pull-check` takes any ref of the repo, skips the manifest check, and writes nothing outside its
    throwaway branch.
140. **Folded into 122.** The form of `--ref` selects the pull policy.
141. **Folded into 128.** The carry tip is the base for plans 03a, 03b and 05, as for 08a to 08c.
142. **A red differential has a fixed triage.** Fix the seam first; a normalizer is a harness change that needs the user\'s
    approval; a wanted output change is never added to the allow-list by a worker, because widening it is a new ruling (decision
    130). Plan 04a defines the expected-diff list the oracle reads, `expected-diffs.toml`, for fix-class commits. Plans 04a, 07.1,
    08a and 08c.
143. **Folded into 132.** A push-protection rejection states the cost of a rewrite before the user chooses.
144. **Plan 10 has a "Resuming after a pause" procedure.** On resuming, compare `origin/main` with the recorded `NEW`; when `main`
    moved, redo step 3, re-run the `comm -13` check, the oracle and `cargo xtask verify`, treat the later rows\' evidence as
    stale, and ask again for the permission 6 push (a force-push) and the permission 7 run. The staleness alarm\'s single trigger
    is in decision 39. Plans 02b and 10.
145. **The documents the epic leaves behind stand without the epic.** The release procedure lives only in `RELEASING.md` (the
    `CONTRACT.md` stub links it). Plan 03b writes `dev-docs/filter-host.md` (ledger schema, `gen-excluded`, the classification and
    drift tests, how to add a row); plan 03a writes `scripts/gen-host-lock` and rewrites the three Contributing recipes as a repo
    half and a q2 half, each ending in a command and a failing test; plan 04b\'s recording floor also fails for a format with no
    row. Text that lands in the repo or q2 (documents, doc comments, error messages, test names) cites no decision number and no
    plan file: it states the rule and the next command. Gate 5 greps for the citations. Plans 01a, 01b, 02a, 03a, 03b, 04b and 09.
146. **Folded.** The smaller gaps went to the decisions they refine: (a) into 74, (b) into 133, (c) into 117, (d) into 57, (e)
    into 108 and (f) into 101.
147. **Plan 07.2 builds on the pin, not on a later Q1 `main`.** The six subtrees are byte-identical between the pin and
    `eac53d6fb` (checked 2026-12-22). Before the 07b PR the worker re-runs `prepare-dist`, step 7 and `verify-q1-subtrees`
    against Q1\'s `main` at that time, because Q1\'s TypeScript is moving. Plans 07.2 and 07b.

148. **Plan 05 starts after plan 02a.** Plan 05 rewrites `q2-carry`, and plan 02a's `add` and identity check need the carry as plan 01a
    recorded it. Plan 05's "Starts when done" gains 02a, 02a's "Blocks" gains 05, and the epic table and the lanes paragraph agree.
    Plans 02a and 05.
149. **Folded into 128.** Each plan that rebases the carry owns the conflicts of its rebase.
150. **Gate 5 checks that the carry is gone and that the trees agree.** `git diff main q2-carry` in the clone prints nothing, and q2's
    `HEAD:resources/pandoc-resources` equals the repo tip's tree. If either fails, the worker stops and asks before permission row 3.
    Plan 09.
151. **Folded into 122.** `pull` and `pull-check` have no default `--from` (`re-add` is in 122), and a release manifest has a stated source.
152. **Folded into 61.** Plan 10\'s `comm -13` check prints an exact set and is backed by a per-file patch comparison.
153. **Plan 10 step 3 re-adds with `--from <the repo's URL> --ref <the v* tag of the dropped subtree merge>`** (`v0.1.0` until a later
    pull lands), the same call as step 2 (applies decision 140). Plan 10.
154. **Plan 09's rows have their missing names, commands and stops.** `<owner>`, `<user>`, `<branch>` and `staging` are defined once;
    the row 0 branch is `feature/pandoc-resources-staleness-alarm`; row 1 also pushes `refs/tags/q1/base`; row 5 creates the
    lightweight tag `v0.1.0` and checks its commit against `gate2-runs.json`; row 4 reads back the squash-merge and Issues
    settings; a refused ruleset on the private repo is recorded as a known difference; row 0's evidence compares `headSha` with `main`
    at the moment of the run and has a stop condition. Plan 09 gains a resume note for rows 0 to 5, and plan 10's resume section
    handles a stop before step 2. Plans 09 and 10.
155. **Folded into 80.** Tag-ruleset patterns carry the `refs/tags/` prefix, and the read-back is by ruleset id.
156. **Folded into 126.** `census.jsonl` has a `member` field and a fixed path.
157. **Folded into 130.** The differential allow-list has one grammar.
158. **Plan 05 starts after plan 01b.** Plan 05's luaunit tests need plan 01b's runner. Plan 05's "Starts when done" gains 01b, 01b's
    "Blocks" gains 05, and the epic table and the lanes paragraph agree. Plans 01b and 05.
159. **Folded into 117.** Plan 07.1\'s Done-when includes the revert rehearsal and the empty allow-list.
160. **The lock file is `filters/modules/profile_contract.lock`** (JSON, `{api_version, schema_sha256}`). Plans 01b, 03a and 03b.
161. **Plans cite Q1 by symbol where a line number drifts.** A cite names the symbol and gives lines "at the pin" and, where they
    differ, at `07cd4e352`; a line number of the carried tree from before plan 00 is re-derived after plan 00, with the entry's
    `name =` key as the stable reference. Corrected: `update-pandoc.ts` (`[latexOutdir]` at 294 and `[beamerOutdir]` at 305), the
    `format-typst.ts`, `format-pdf.ts` and `filters.ts` cites, and plan 07.1's claim that `cmd.ts` is byte-identical at the head. Those cites were taken at `cda410214`;
    the ones that moved are updated to the pin (decision 169).
    Plans 01b, 03a, 05, 07.1, 07.2, 08b and 08c.
162. **Smaller wording fixes.** Plan 02b passes the branch name `main` and records the SHA it resolved to. Plans 02b and the epic.
163. **Folded into 128.** Plan 02a drops the carry\'s shim and probe rows.

164. **Everything that has landed on q2\'s `main` goes into the shared repo, and none of it is assumed Q1-safe.** Q1 will pick up
    the repo\'s content, so each q2-originated change to a vendored Q1 file gets its own patch-catalog row and a Q1-safety
    analysis: a luaunit test or a differential fixture that shows byte-identical Q1 output, or an explicitly declared change. If the
    analysis shows that Q1\'s output changes, the worker stops and asks the user; widening the differential allow-list is a new
    ruling (decisions 130 and 142), never a worker\'s edit. Rows 15 to 21 are the changes that landed after the first catalog
    (plan 08a): 15 `crossref/format.lua` chapter component (`order.chapter`); 16 `customnodes/floatreftarget.lua` margintable wrap of
    the longtable fix-up; 17 `layout/pandoc3_figure.lua` keeps an alt that differs from the caption; 18 `quarto-post/latex.lua`
    callout titles (the default box honors `crossref-<type>-title`; the simple box falls back to the localized
    `callout-<type>-title`, which Q1 also supplies through `languageFilterParams`, so Q1\'s non-English output changes; the user ruled that it lands unguarded as a declared bug fix and an allow-list entry, decision 130, quarto-cli#15557); 19 `quarto-post/typst-css-property-processing.lua` annotates body head rows and foot rows; 20
    `hypersetup.latex` in the latex and beamer templates joins the `author-meta` list for `pdfauthor` (with the two `.sha256`
    manifests); 21 the KOMA-Script `\komascript_documentmetadata_test:` guard in `latex-template/template.tex`, which Q1\'s head
    already carries byte for byte, so it drops at plan 00\'s refresh as row 13 does. The shim\'s own growth (LaTeX reference
    branches, proof index registration, chapter and equation `alt` passing, figure-caption clearing) stays q2\'s, in `filter-host`
    (decision 10); its new reads of Q1 internals (`crossref.index` and `indexAddEntry`, `crossref.categories.by_ref_type`,
    `crossref.using_theorems`, `crossref.maxHeading`, `crossref_numbering.assign_crossref_numbers()`, the `renderEquation` `alt`
    argument) are an analysis item for plans 03a and 03b (the direction-2 internals and the mode-accessor rule), not a decision.
    Plans 00, 01a, 02a, 03a, 03b, 07.1, 07.2, 08a, 08b and the research notes.
165. **The TeX family joins the oracle.** Latex and beamer (pdf shares latex\'s pandoc leg) join the replay corpus, the census, the
    leave-one-out corpus and the Q1 differentials, in addition to `tex_goldens` and the Q1 LaTeX smoke tier, which stay (amends
    decision 19). `q2 render --to latex` and `--to pdf` work on `main`, so the corpus fixtures run through the CLI. Whether a docx
    single-file-book fixture joins is an open question for the user (`main` now accepts docx books). Plans 04a, 04b, 06a, 06b, 07.1,
    08c.
166. **Embeds live in the `quarto-resources` crate.** Files under `resources/` are embedded by `resources/src/lib.rs` (package root
    `resources/`, so builds reuse across checkouts), not by `include_dir!` in `quarto-core`. A new `resources/build.rs`
    calls `quarto_build_support::watch_dir` on the pandoc-resources trees, `formats` and `typst-packages` so that an added file
    re-embeds, and `vendored.toml` claims it as it claims `resources/Cargo.toml` and `resources/src`. `crates/quarto-core/build.rs`
    exists today and only copies two `ts-packages` bundles; it is extended, not created, for the one root that is not under
    `resources/`: the in-package `filter-host/filters` (decision 10), which `quarto-core` embeds with its own `include_dir!` and
    which `share_tree_entries()` and `extract_share_tree` both collect. Amends decisions 91 and 98. Plans 02a, 03b, 10.
167. **The shim reads the crossref numbering mode through the host accessor.** The q2-owned shim replaces its
    `_quarto.modules.crossref_numbering.assign_crossref_numbers()` call in `route_proof` with
    `_quarto.host.mode("crossref_numbering") == "internal"`. The accessor scan covers `filter-host` with no exemption, and a test
    fails if a mode is read before the profile loads. Plans 03a, 03b.
168. **Row 17 is fixed on the q2 side, not in the shared repo.** The `pandoc3_figure.lua` patch is Q1-unsafe (a differential showed two
    changed LaTeX outputs). q2's `encode_standalone_image_alt` instead moves the alt inlines of a figure image that differ from the
    figure's caption into `fig-alt`, which Q1's original filter reads, for the TeX family only. The filter returns to Q1's bytes, row 17 leaves the
    catalog and the allow-list stays rows 11, 16, 18 and 19. The encoder moves figure-image alt text only on the LaTeX-written TeX
    family (LaTeX, PDF and Beamer, not ConTeXt), through a `figure_images` flag that `pandoc_write.rs` sets: a first version that
    applied the move to every format turned a gfm figure's alt into `<img data-fig-alt=...>`, because Pandoc's gfm writer reads
    the alt inlines and no filter reads `fig-alt` there. The q2 change is quarto-dev/q2#1680 and lands on `main` before plan 00's
    rebase. Plans 08a.
169. **The pin is Q1\'s `v1.12.4`, set once, before plan 01a seeds history.** The 40-character sha is
    `4550edb47a9e666dfdb4cfa4e19ce96706a04899` (decision 66). Four commits touch the six paths after the first pin,
    `cda410214`: #15415 and #15481 (Typst callouts), #15516 (Word callouts) and #15471 (lightbox). `main.lua`,
    `pandoc/datadir`, the PDF and Beamer partials and `tests/unit-lua` are unchanged, so facts measured on them at
    `cda410214` hold. A later Q1 commit does not move the pin; it is lag for the first import. Amends decision 7.
    Plans 00, 01a, 02b, 07.1, 07.2, 08a and 08c.
170. **The docx bookmark names of quarto-dev/q2#1649 go into the shared repo, for Quarto 1 too.** The change landed on q2 `main`
    after `v0.1.0`, so decision 164 applies. It runs unguarded in the `post-finalize` marker, after every user filter, because
    it fixes a bug filed against Quarto 1 (quarto-cli#15331). The Quarto 1 change is declared and allow-listed: in
    `word/document.xml`, only bookmark names and link anchors differ. It is released as `v0.1.1`, which q2 pulls after the
    assembled branch is rebased onto `main`.

171. **The q2 PR lands by fast-forward, and the epic ends there.** After the Windows comparison, the owner has the tip of
    `feature/quarto-pandoc-resources` pushed to `main` as a fast-forward, which closes quarto-dev/q2#1726. No squash, no
    rebase and no merge commit. If `main` has moved, the branch is first refreshed with
    `cargo xtask pull-pandoc-resources re-add` (plan 10, step 3). Plans 06a and 06b are future experiments, outside the
    epic's completion; if run, they land in their own PRs. The reachability-gap fixes (decision 45) are outside the epic
    and tracked under bd-w8byv1pj. Ruled on 2026-12-24.

## Decisions deliberately not made

The user takes these in separate sessions. The plans record facts and questions, not answers.

- **The remaining per-filter (Tier 2) and interference rulings** (those made so far are decision 30):
  which individual filters q2 keeps, drops, or ports to Rust, and which side is right for each Lua and
  Rust interference entry. The list is in
  [research-tier2-front-end-features.md](2026-11-19-quarto-pandoc-resources/research-tier2-front-end-features.md);
  the screen that finds interference is in plan 04.
- **Open items** (each is written up in the plan that owns it):
  the per-feature rulings for each reachability-gap fix (decision 49);
  and the Tier 2 and interference rulings, including the three new signal-4 candidates in plan 06.
- **Subfloat support itself** is out of scope; it is tracked by `bd-plcqhfcn` and the draft plan
  `2026-11-09-subfloat-parity-draft.md` (on `origin/main`). This epic only keeps the shared Lua
  compatible with a future Rust parent model: no decision may drop an entry that reads
  `float.parent_id`, `has_subfloats` or `ref-parent`
  ([note](2026-11-19-quarto-pandoc-resources/research-subfloat-numbering-gap.md)).
- **Quarto 1\'s adoption and every conversation with its maintainers** (plan 07b), which the user
  carries.
- **The deferred Q1 bug candidates** in the ledger below.

## Landing

The landing procedure (development with the subtree as scaffolding, final assembly, rebases of the assembled branch, and
the order of pushes) is plan [10](2026-11-19-quarto-pandoc-resources/10-final-assembly.md); the gates that precede the
first push are plan [09](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md). The step numbers (Landing 1 to 4)
that earlier decisions cite are the step numbers in plan 10, unchanged. In short: the subtree is scaffolding during
development and is never edited in q2; the final history is the squashed development branch with the subtree re-added
at the tip; the assembled branch follows `main` until the PR merges; and the pushes go in the order repo, tag, subtree
re-add, q2 PR, Windows dispatch.

## Shape of the target

- **Repo layout:** the five trees (and `tests/unit-lua`) at Q1\'s paths. Filters keep their Q1 names.
  The repo-only files inside the trees are listed in decision 2.
- **Registry, bundles and profile (plans 05 and 03):** `main.lua` publishes every named entry and
  every bundle member in a registry. A bundle is a declarative list of members. Without a profile,
  `main.lua` runs Q1\'s current list. With one, the profile\'s assembly names the entries and
  members that run, its `register` step may add entries, `modes` selects alternative behaviors in
  filters that still run, and `services` supplies host operations.
- **Consumption:** q2 through one subtree (plan 02); Q1 through per-tree subtrees, proved locally
  (plan 07).
- **q2\'s profile** starts equal to Q1\'s list plus the shim, and shrinks only through the
  evidence-gated loop in plan 06, never by hand-deleting names.

## Constraints discovered

"Verified" means checked against code or run; "inferred" means deduced and not tested.

- **Q1 packages a fixed subset, inlined into one file.** `package/src/common/prepare-dist.ts`
  deletes the copied `share/filters` and rebuilds it from `filtersToInline` (`main`, `pagebreak`,
  `quarto-init`, `crossref`, `customwriter`, `qmd-reader`, `llms`, `leveloneanalysis`) plus
  `modules/`. `buildFilter` strips the `-- [import]` block and concatenates the imported files with
  no scoping. Verified at v1.11.6.
- **The 200-local limit is per chunk.** Q1 inlines eight filters, each its own chunk; the tight ones are `main`
  (175 used), `crossref` (107) and `quarto-init` (at most 50), and the other five have 188 to 200 spare. q2\'s patched `main.lua` inlines to more than 200 locals because the
  shim has 27 top-level locals; Q1 v1.11.6, v1.11.7 and v1.12.3 each have 25 spare. The figure 199 in
  Q1\'s `llm-docs/lua-filter-bundle-local-limit.md` is branch-specific. Measured with a replica of
  `buildFilter`. The shim therefore loads through the explicit-path helper from `modules/`, never
  from the import list.
- **`dofile` of an assembly file does not survive packaging**, and a `require` of a module is
  shadowable: `init.lua:256-257` **appends** `<data-dir>/../../filters/?.lua` to `package.path`, after
  `./?.lua` and `./?/init.lua`, so a stray file in pandoc\'s working directory wins (verified with
  pandoc 3.13). The `init.lua:286-307` wrapper restores `package.path` only on success, so a failed
  `pcall(require, ...)` leaves it extended (verified, native and pandoc.wasm: 438 to 568 and 260 to
  301 characters). The explicit-path loader (decision 9) avoids both; `io.open`, `loadfile` and
  `PANDOC_SCRIPT_FILE` behave the same under pandoc.wasm 3.13 and natively (verified with a probe).
- **Standalone consumers read installed paths.** `quarto-dev/quarto` (`xref.ts:194-239`) and
  `rstudio/rstudio` (`SessionQuartoXRefs.cpp:165-236`) load `filters/qmd-reader.lua`,
  `filters/quarto-init/quarto-init.lua`, `filters/crossref/crossref.lua` and
  `pandoc/datadir` from the share tree. `qmd-reader.lua` is optional for both (fallback
  `markdown`). q2\'s Rust never references any of the three. Verified.
- **Two filters reach outside their directory** (`layout/lightbox.lua`, `ast/runemulation.lua`);
  whether either matters for non-HTML is not analyzed.
- **User-filter entry points live in the list.** Q1 splices user filters at named markers; q2\'s
  default is empty (`quarto-filters: { entryPoints: [] }`), but q2 forwards entry points for
  post-bucket Lua and JSON user filters (`pandoc_write.rs:1030-1049`, `params.rs:100-130`). The
  loader owns the markers, falls back to `pre-quarto`, and injects user filters after the list is
  resolved. Verified.
- **Q1 overrides the global `error`** (`common/log.lua`), so new code uses `assert(false, ...)`.
- **A duplicate name:** two entries are named `"manuscript filtering"`; a registry needs unique
  names (the spike renamed the second).
- **`share_tree_version`** is a SHA-256 over sorted logical path and bytes of `filters/`,
  `pandoc/datadir/` and `formats/docx` only (`pandoc_request/share.rs:37-67`). Moving a prefix or
  renaming a template directory does not change it; any byte change in the three trees does, which
  fails `golden_file_is_structurally_current`. Verified.
- **The recordings** (`crates/quarto-core/tests/fixtures/pandoc-recordings/`) are frozen records of
  real native pandoc runs: argv, env, input JSON, the share tree, byte-equal `reference/` outputs.
  Four tests compare the live request with them. A profile discovered by presence adds no
  parameter, so those tests need no scrub. Verified at the planning baseline: all 18 docx, pptx and typst recordings replay
  byte-equal on this machine (plan 04). On `main` now, the recorded share tree differs from the live filters in three files
  (`quarto-post/latex.lua`, `quarto-post/typst-css-property-processing.lua`, `quarto2-shim.lua`), so the oracle starts red
  until plan 00 recaptures at the absorbed baseline.
- **q2\'s embedding.** `pandoc_filters/mod.rs` re-exports the trees from the `quarto-resources` crate (decision 166); the runtime
  layout needs `filters/` and `pandoc/datadir/` as siblings (`init.lua:257`). Templates are not
  share-tree entries: they are staged per request as `pandoc-tex-template/`,
  `pandoc-beamer-template/` and `pandoc-typst-template/` (`pandoc_target/tex_template.rs:71-117`,
  `pandoc_write.rs:639`). Verified.
- **Pins and lints.** `PANDOC_PIN` is 3.13. Q1 pins 3.10 from v1.11.6 through v1.12.1 and 3.13 from
  v1.12.2, so at Q1\'s head the two agree (verified, `configuration`); the unmodified pandoc-derived
  partials are byte-identical across both (verified against pandoc 3.13 at v1.11.6 and v1.12.3). The
  `vendored-pandoc-filters`, `pandoc-pin-agreement` and `vendored-registry` lints and the README
  sections they read all change (plan 02). `callout.lua` and `theorem.lua` emit `@preview/...`
  imports that must match `resources/typst-packages`.
- **q2\'s drift from Q1:** against v1.11.6, 18 differing files (about 440 lines, after the patches of decision 164) and 3 q2-only
  files under `filters/` (verified), seven q2-only changes to the latex and beamer templates and filters (rows 15 to 21), and a patched `typst-template/definitions.typ` plus a
  q2-only `typst-template/editorial-marks.typ` (plan 08, row 14). Eight patches carry the label of
  quarto-cli PR #14913, which is **closed, not merged**; only #15077 is a real backport (in v1.11.7
  and later, so it disappears at Q1\'s head). See [plan 08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) (the catalog).
- **Q1 already uses git subtrees:** `src/resources/extension-subtrees`, driven by `quarto dev-call
  pull-git-subtree` (rows of prefix, remote and branch, doing `git subtree add` or `pull --squash` and
  skipping a row with no new commits), with a rule not to rebase a branch that contains subtree pulls.
  Verified. Its `resourcePath()` is a single-root join, which is why one subtree at a new prefix would
  need Q1 code changes and per-tree subtrees do not.

## The TeX epic\'s interactions

Verified against `feature/tex-output`; items marked "now" are re-checked against `main` after the TeX epic landed:

- It adds `latex-template/` (23 files) and `beamer-template/` (22 files), with sibling manifests and two tests. They were
  unmodified when added; on `main` now, both `hypersetup.latex` files and `latex-template/template.tex` carry q2 changes (rows 20
  and 21, decision 164), and the landed epic also patched five vendored filters (rows 15 to 19).
- Six Lua markers pair with the Rust `tex_fixup` text pass (which has 20 slots in all); the pass
  depends on which entries emit them, not on filter order (table in plan 03).
- The TeX family never receives `crossref-numbering: external`, so the whole crossref group runs
  for latex, pdf and beamer. The external set is docx, pptx, odt, gfm, s5, dzslides, slidy and
  slideous (`insert_crossref_numbering_mode` in `params.rs`); typst and epub also run the group. Now: the TeX family also
  passes through the q2 shim\'s wire-node routing, which has LaTeX-only branches.
- Seven (pdf) and six (beamer) `.latex` partials are copied unchanged from pandoc and must be
  checked against each consumer\'s pandoc version.
- `tex_goldens` and the Q1 LaTeX smoke tier (98 fixtures now, not 62) stay as further coverage for TeX output, and
  latex and beamer join the replay oracle (decision 165); plan 00 refreshes the goldens and the smoke tier at Q1\'s head.

## Where the old plan numbers went (decision 77)

Decisions, notes and research files written before 2026-12-01 say "plan 03", "plan 08" and so on. Read them through this table.

| Old plan | New plans |
|---|---|
| 00 absorb Q1\'s head | [00](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) |
| 01 repo bootstrap | [01a](2026-11-19-quarto-pandoc-resources/01a-repo-seed.md) (history, trees, notices, line endings, `split-trees`, staging repo), [01b](2026-11-19-quarto-pandoc-resources/01b-repo-machinery.md) (CI, publish, import, rulesets), [01c](2026-11-19-quarto-pandoc-resources/01c-identity-job.md) (identity job, params guard) |
| 02 q2 consumes the repo | [02a](2026-11-19-quarto-pandoc-resources/02a-q2-consumes-repo.md), [02b](2026-11-19-quarto-pandoc-resources/02b-staleness-alarm.md) (Gate 6) |
| 03 registry and assembly | [03a](2026-11-19-quarto-pandoc-resources/03a-seam-shared-repo.md) (shared repo), [03b](2026-11-19-quarto-pandoc-resources/03b-seam-q2-side.md) (q2 side, ledger, `excluded`) |
| 04 replay oracle | [04a](2026-11-19-quarto-pandoc-resources/04a-replay-mode.md) (replay mode, trace, first captures), [04b](2026-11-19-quarto-pandoc-resources/04b-corpus.md) (corpus, mutation check, manifest); the interference method went to 06a |
| 05 bundle splitting | [05](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) |
| 06 pruning loop | [06a](2026-11-19-quarto-pandoc-resources/06a-census.md), [06b](2026-11-19-quarto-pandoc-resources/06b-leave-one-out.md); the ledger schema is in 03b |
| 07 Q1 adoption | [07.1](2026-11-19-quarto-pandoc-resources/07.1-null-seam-rehearsal.md), [07.2](2026-11-19-quarto-pandoc-resources/07.2-q1-proof-of-concept.md) |
| 08 patches | [08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) (rows 4, 8, 10, 11 and 15 to 21), [08b](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) (rows 1-3, 5, 6, 7, 9), [08c](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) (rows 12, 14) |
| the epic\'s "Gates" and "Landing" | [09](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md), [10](2026-11-19-quarto-pandoc-resources/10-final-assembly.md) |

## Cross-plan artifacts

Each artifact below has one writer and named readers. A plan that uses one refers to its row here and does not redescribe it. "Q" is the
q2 checkout and "repo" is `quarto-pandoc-resources`; paths without a prefix are in the repo.

| Artifact | Path | Schema or format | Written by | Read by |
|---|---|---|---|---|
| Carry branch and carry tip | branch `q2-carry` in `~/src/quarto-pandoc-resources` (unpushed; gone before the first push) | a per-row stack of q2's patches over the repo's `main`; the carry tip is its head commit | 01a builds it; 02a, 03a, 05, 08a, 08b and 08c rebase it (decision 128) | q2 pulls with `--ref <carry tip>` (02a, 03b, 08a to 08c), the replay oracle (04a), Gate 5 in 09 (`git diff main q2-carry` prints nothing) |
| OLD-BASE | `## Recorded values` heading of plan 00 | a 40-character sha: `git merge-base HEAD origin/main`, taken after the rebase onto the TeX epic | 00 | 09 (the citation grep scope), 10 (the squash `BASE` and the `comm -13` check) |
| Baseline values | `## Recorded values` heading of plan 00 | BASELINE-SHARE-VERSION (`share_tree_version` of the golden) and BASELINE-RECORDING-ID (`recordings/share/<id>`) | 00 | 03b, 04b, 06b, 08b |
| Pin values | `## Recorded values` heading of plan 00 | PIN-SHA (the frozen Q1 commit), FETCH-DATE, BASELINE-COMMIT and REGENERATED-COMMIT | 00 | 01a (the seed base), 01c and 09 (Gate 1) |
| Seed tips | `## Recorded values` heading of plan 01a | SEED-TIP (equal to `q1/base`) and MAIN-TIP (the tip of `main`, later than SEED-TIP) | 01a | 09 (rows 1 and 3a, the pre-push check) |
| Declared Q1 partials | `scripts/ci/q1-declared-partials.txt` | one Typst partial name per line: partials the repo adds that Q1\'s `format-typst.ts` list at the pin lacks (decision 52); not the differential allow-list | 01b creates it empty; 08c row 14 adds `editorial-marks.typ` | the Typst-partial check (01b) |
| Pins file | `PINS.toml` | `schema = 1`, the Q1 commit the six trees match (`commit`) and its `describe`, and the pandoc versions each consumer targets (`[pandoc] targets`) | 01a seeds it; `scripts/import-from-q1` (01b) moves `commit` and `describe`, not `pandoc.targets` | 01b (the pandoc-pin check and the CI pandoc version read `pandoc.targets`), 01c (identity check at the pinned commit), 02a (pull), 02b (the alarm, once the subtree lands) |
| Release manifest | the `manifest.json` asset of each GitHub Release | schema-versioned JSON: release commit, `root_tree`, and per tree the split id and tree id | the publish job (01b) | `scripts/verify-q1-subtrees` (01b), q2 `pull` (02a), 07.2 |
| Q1 params blobs | `scripts/ci/q1-params-<format>.b64` (typst, html, docx, latex) | base64 `QUARTO_FILTER_PARAMS` captured from a real Q1 render, path-valued keys scrubbed | 07.1 (with `scripts/capture-q1-params`) | 01c (identity job, stale-blob guard) |
| Differential fixture list | `scripts/q1-differential-fixtures.txt` | one fixture path per line, relative to the repo root | 07.1 creates it; 08a adds the row 11 document | `scripts/q1-differential` (07.1), 07.2 |
| Differential allow-list | `scripts/q1-differential-allowlist.txt` | one entry per line: `<fixture-path>`, a tab, `<output-file-or-glob>`, a tab and `<reason>`; rows 11, 16, 18 and 19 (decision 130) | 07.1 creates it empty; 08a adds rows 11, 16, 18 and 19 | `scripts/q1-differential` (07.1), 07.2 |
| Corpus manifest | Q: `crates/quarto-core/tests/fixtures/pandoc-recordings/recordings/corpus-manifest.json` | an array of `{recording, fixture, format, class, share_tree}` sorted by `recording`; `class` is `q2-reachable` or `synthetic`; its sha256 is `corpus_id` | 04b | 03b (ledger schema), 06a, 06b (derives `reach`) |
| Expected diffs | Q: `expected-diffs.toml` beside the recordings | one entry per `{recording, format, commit, reason}`, deleted when the baseline is re-recorded | 08a and 08c add entries (format defined in 04a) | the identity driver (04a) |
| Census | `06-evidence/census.jsonl` beside plan 06a | JSONL `{entry, member, fixture, format, ran, changed_ast, changed_output}` (decision 126) | 06a | 06b (loop driver derives `reach`), 03b (checks ledger `fixture` when the file exists) |
| Ledger | Q: `crates/quarto-core/filter-host/ledger.jsonl` | append-only JSONL, last row per name wins; the schema table is in 03b | 03b (schema and bootstrap rows); 08b (rows 5 and 9) and 06b (loop rows) append | `gen-excluded` and the drift and classification tests (03b), 06a, 06b |
| Excluded table | Q: `crates/quarto-core/filter-host/filters/modules/quarto-host-excluded.lua` | generated Lua table from the ledger, byte-checked after CRLF normalization (decision 88) | `cargo xtask gen-excluded` (03b) | q2's profile through the loader's explicit-path helper (03b); named in `CONTRACT.md` (03a) |
| Lock file | `filters/modules/profile_contract.lock` | JSON `{api_version, schema_sha256}`; the schema, with the `param()` table and the `required` set, is the hashed text | 03a, through `scripts/gen-host-lock` | repo CI direction-2 guards (01b, 03a), q2's contract test (03b) |
| Param scan | `scripts/scan-param-keys` | prints the `param("...")` keys the six trees read, resolving `k*` constant reads (75 keys) | 01c | 01c (stale-blob guard), 03a (`gen-host-lock`) |
| Lock generator | `scripts/gen-host-lock` | rescans the param table with `scripts/scan-param-keys` and rewrites the lock file | 03a | contributors changing the schema (`CONTRACT.md` recipes) |
| Golden request | Q: `crates/quarto-core/schemas/pandoc-request.golden.json` | the recorded pandoc request; `share_tree_version` moves with any byte change in the three hashed trees | 03b, then 08a, 08b and 08c, each last in its own commit (decision 83) | q2's golden tests, 00 (baseline value) |
| Filter-host guide | Q: `dev-docs/filter-host.md` | the maintainer's document: ledger schema, `gen-excluded`, the classification and drift tests, how to add a row; it cites no decision or plan | 03b | maintainers; Gate 5 in 09 (citation grep) |
| Gate 5 evidence | `09-evidence/gate5.md` beside plan 09 | a note: the command, its output and the SHA it ran on | 08c appends its end state; 09 completes it | 09, 10 |
| Permission evidence | `09-evidence/permissions.md` beside plan 09 | one `## Row <#>` section per permission row 1 to 5: command, output, required SHA, observed SHA | 01a (row 1), 01b and 01c (row 2), 09 (rows 3a to 5) | 09, 10 |

**Recorded values.** A plan records a SHA, run id, digest or count it produced in its own `## Recorded values` section: a table
with the columns Name, Value, Command that produced it, and SHA it ran on. Later plans read the value by its name in capitals.
The names in use are OLD-BASE, BASELINE-SHARE-VERSION and BASELINE-RECORDING-ID (plan 00, whose section is pre-built), SEED-TIP
and MAIN-TIP (plan 01a), and plan 02b\'s alarm run id with the `main` SHA it ran on. Plan 00\'s section also records PIN-SHA,
FETCH-DATE and the two commits it creates.

## Phases and child plans

Every plan below starts only when the plans it lists are **done**, so a plan can be scheduled against whole plans and
never against the middle of another. The list is transitive: a plan may rely on anything the plans it lists needed. "Done when" is in each plan\'s header and names the evidence to record (decision
61). Plan numbers are stable (decision 77); the order is the dependency graph, not the numbering.

| Plan | Repo | Starts when done | Blocks |
|---|---|---|---|
| [00 Absorb Q1\'s head](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) | q2 | the TeX epic on main (external) | 01a, 02a, 02b, 04a, 09 |
| [01a Repo seed](2026-11-19-quarto-pandoc-resources/01a-repo-seed.md) | repo (staging) | 00 | 01b, 02a, 07.1, 09 |
| [01b Repo CI, publish, import](2026-11-19-quarto-pandoc-resources/01b-repo-machinery.md) | repo | 01a | 01c, 05, 09 |
| [07.1 Null-seam rehearsal, params blobs](2026-11-19-quarto-pandoc-resources/07.1-null-seam-rehearsal.md) | scratch quarto-cli, repo | 01a | 01c, 05, 09 |
| [01c Identity job, params guard](2026-11-19-quarto-pandoc-resources/01c-identity-job.md) | repo | 01b, 07.1 | 03a, 07.2, 08a, 09 |
| [02a q2 consumes the repo](2026-11-19-quarto-pandoc-resources/02a-q2-consumes-repo.md) | q2 | 00, 01a, 02b | 03b, 04b, 05, 09 |
| [02b Staleness alarm](2026-11-19-quarto-pandoc-resources/02b-staleness-alarm.md) | q2 | 00 | 02a, 09 |
| [04a Replay mode](2026-11-19-quarto-pandoc-resources/04a-replay-mode.md) | q2 | 00 | 04b, 05, 06a, 08a, 09 |
| [04b Corpus](2026-11-19-quarto-pandoc-resources/04b-corpus.md) | q2 | 02a, 04a | 03b, 06a, 06b, 08a, 09 |
| [05 Declarative bundles](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) | repo | 01b, 02a, 04a, 07.1 | 03a, 06a, 09 |
| [03a Seam, shared repo](2026-11-19-quarto-pandoc-resources/03a-seam-shared-repo.md) | repo | 01c, 05 | 03b, 09 |
| [03b Seam, q2 side](2026-11-19-quarto-pandoc-resources/03b-seam-q2-side.md) | q2 | 02a, 03a, 04b | 06a, 08a, 08b, 08c, 09 |
| [08a Catalog and upstream-fix rows](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) | repo, q2 (pull and golden) | 01c, 03b, 04a, 04b | 08b, 09 |
| [08b Seam-consumer rows](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) | repo, q2 profile | 03b, 08a | 07.2, 08c, 09 |
| [08c q2 Rust rows](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) | q2 | 03b, 08b | 07.2, 09 |
| [07.2 Q1 proof of concept](2026-11-19-quarto-pandoc-resources/07.2-q1-proof-of-concept.md) | local quarto-cli branch, never pushed | 01c, 08b, 08c | 09 |
| [09 Gates and first push](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md) | all (the user\'s permissions) | every plan above except 06a, 06b and 10 | 10 |
| [10 Final assembly](2026-11-19-quarto-pandoc-resources/10-final-assembly.md) | q2 | 09 | the q2 PR, 06a |
| [06a Census](2026-11-19-quarto-pandoc-resources/06a-census.md) | q2, repo (throwaway) | 03b, 04a, 04b, 05, 10 | 06b |
| [06b Leave-one-out](2026-11-19-quarto-pandoc-resources/06b-leave-one-out.md) | q2, repo (throwaway) | 04b, 06a | none; it does not gate the push |

Lanes that can run at once, as the graph allows: after 00, plans 01a, 04a and 02b; after 01a, plans 01b and 07.1, and plan 02a
once 02b has merged to `main` (decision 104); after 01b, 02a, 04a and 07.1, plan 05. The shared-repo Lua chain 05, 03a, 08a, 08b
edits the same files and stays serial, and so does the golden file: 03b, 08a, 08b and 08c each regenerate
`pandoc-request.golden.json`, in that order (decisions 82 and 83). Each worker has its own checkout (decision 93). Outside the
epic: 07b, the user\'s conversation with Quarto 1\'s maintainers (the last section of plan 07.2).

- [x] [00](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) done
- [x] [01a](2026-11-19-quarto-pandoc-resources/01a-repo-seed.md), [01b](2026-11-19-quarto-pandoc-resources/01b-repo-machinery.md), [01c](2026-11-19-quarto-pandoc-resources/01c-identity-job.md) done
- [x] [02a](2026-11-19-quarto-pandoc-resources/02a-q2-consumes-repo.md) and [02b](2026-11-19-quarto-pandoc-resources/02b-staleness-alarm.md) done
- [x] [04a](2026-11-19-quarto-pandoc-resources/04a-replay-mode.md) and [04b](2026-11-19-quarto-pandoc-resources/04b-corpus.md) done
- [x] [07.1](2026-11-19-quarto-pandoc-resources/07.1-null-seam-rehearsal.md) and [05](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) done
- [x] [03a](2026-11-19-quarto-pandoc-resources/03a-seam-shared-repo.md) and [03b](2026-11-19-quarto-pandoc-resources/03b-seam-q2-side.md) done
- [x] [08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md), [08b](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) and [08c](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) done
- [x] [07.2](2026-11-19-quarto-pandoc-resources/07.2-q1-proof-of-concept.md) done
- [x] [09 Gates and first push](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md) (the user\'s permissions)
- [x] [10 Final assembly](2026-11-19-quarto-pandoc-resources/10-final-assembly.md)

Future experiments, not part of the epic's completion (decision 171): [06a](2026-11-19-quarto-pandoc-resources/06a-census.md) and [06b](2026-11-19-quarto-pandoc-resources/06b-leave-one-out.md) (a stub; needs the user's Tier 2 rulings).

Research notes (evidence behind the plans):

- [Tier-2 front-end features](2026-11-19-quarto-pandoc-resources/research-tier2-front-end-features.md)
- [Reachability gaps](2026-11-19-quarto-pandoc-resources/research-reachability-gaps.md)
- [Subfloat compatibility](2026-11-19-quarto-pandoc-resources/research-subfloat-numbering-gap.md)
- [pampa Lua runtime gap](2026-11-19-quarto-pandoc-resources/research-pampa-lua-runtime-gap.md)
- [Q1 parity testing](2026-11-19-quarto-pandoc-resources/research-q1-parity-testing.md)
- [q2 patch inventory](2026-11-19-quarto-pandoc-resources/research-q2-patch-inventory.md)
- [License and notices](2026-11-19-quarto-pandoc-resources/research-license-and-notices.md)
- [Initial static audit (2026-10-05)](2026-11-19-quarto-pandoc-resources/research-initial-audit.md)
- [Survey spot-check status](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md)
- [Verification history](2026-11-19-quarto-pandoc-resources/research-verification-history.md)

## Gates before the repo\'s first push

The six gates, their evidence, the order of the user\'s permissions and the Windows dispatch (decision 68) are plan
[09](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md). In short: Gate 1 (plan 00\'s baseline and the
frozen pin), Gate 2 (every plan in plan 09\'s header done, except 07.2 (Gate 4) and 02b (Gate 6), and the repo\'s CI green in the private staging repo, with
the exported evidence of decision 71), Gate 3 (`CONTRACT.md`, its schema and lock file, and the contract tests in both
CIs), Gate 4 (plan 07.2\'s local quarto-cli branch green), Gate 5 (the notices and line-ending checks, and `cargo
xtask verify` with the WASM leg on the development branch) and Gate 6 (q2\'s staleness alarm has run once on `main`).
All of them hold and the user gives permission. Permissions 0 to 5 (the staleness-alarm PR, the staging push, the Gate 2 re-push and staging administration, the public push of `q1/base` and of `main`, the repo settings and the tag; decision 79) gate the push; permissions 6 and 7 (the q2 push and the Windows dispatch) follow in plan [10](2026-11-19-quarto-pandoc-resources/10-final-assembly.md).

## Spike results

These checks decide details of plans 03, 05 and 08 (scratch prototypes only; nothing landed). Plans cite them as "spike item N".

1. **Shim through the explicit-path helper: done for output identity.** A prototype loader plus a stub
   profile that loads the shim by `dofile` replays all 18 docx, pptx and typst recordings byte-identical,
   natively and under pandoc.wasm 3.13. Open: the shim\'s Rust tests (`pandoc_shim.rs`) against the loaded
   shim.
2. **Seam main-chunk locals:** a replica of `buildFilter` gives Q1 v1.12.3\'s main chunk 175 locals (25
   spare) and q2\'s patched `main.lua` 201 names (over the limit). The seam\'s own cost, measured with Q1\'s
   real `buildFilter` in a real `prepare-dist` chunk, leaves 33 spare in `main` (verified).
3. Lazy shortcode-filter refactor neutral for Q1: not run.
4. **Profile loads early enough for mode readers: done** (the first `assign_crossref_numbers()` call comes
   after "profile loaded"; no import-time reader exists). A guard that asserts when a mode is read before
   the loader finishes would make a future import-time reader fail loudly.
5. **Real `main.lua` loading a profile under pandoc.wasm: done with an adjacent file** (the spike\'s
   `dofile` of an assembly file passed 59 of 59 wasm tests, with a negative control; the prototype loader
   ran under wasm too). The listing-based loader (decision 9) was prototyped and replayed a recording under pandoc.wasm byte-identical to the native baseline (verified); the real loader does not exist yet.
6. **Replay the recordings against the new share tree: done for the spike\'s assembly** (24 of 24 once
   `post-render-docx-fixups` is in the list, 93 entries); plan 04\'s `--share-dir` option makes this
   repeatable.
7. **Git spike: done for (a), (b) and (c); (d) deferred** (all verified in scratch repos). One script,
   `qpr-git-harness.sh a|b|c`, approved once, built every repo in the session scratchpad.
   (a) Re-splitting `v0.2.1` with `git-filter-repo` 2.45.0 does more than change ids. A 2.47.0 control re-split
   reproduced the published ids, but 2.45.0\'s beamer split has 4 files instead of 24: it prunes the merge that
   restores the tree after Q1\'s julia-engine squash commit `8e79b8072`. Q1\'s `pull-git-subtree` took both bumped rows
   with exit 0 and no conflict, because it never checks that the last split is an ancestor and a squash pull applies
   only the tree difference. The beamer pull deleted 20 files from the Q1 root, so decision 38\'s guard protects
   content, not only ids; plan 01b adds a tree assertion to the publish job, and plan 07.2 records the trap.
   (b) No Q1 commit after the base touches the six paths, so the spike replayed v1.11.6 to the base with the real
   `import-from-q1` on the rewritten v1.11.6 commit. `check-history` scoped to `q1/base` passes with the import branch
   on top. The import commits pass the message rules after the rewrite (all 16 raw messages fail them), and their
   trailer ids equal Q1\'s default-simplified `rev-list`, not the `--full-history` set of the seeded rule. Plan 01 now
   specifies a second `check-history` mode for import commits.
   (c) The real `import-from-q1` on D\'s v1.11.6 seam reproduces the silent mis-merge: 3 conflicts in `main.lua`, and
   the definition-list entry lands in the old `filter = <call>` shape inside `quarto_ast_pipeline_specs()`. Decision
   46\'s identity check catches the three entries lost in the conflict resolution, but **not** the wrong shape,
   because the registry falls back to `spec.filter` and the dumped entry equals Q1\'s. Decision 54 makes the
   registry reject that shape on default-group specs.
   Deferred: (d) the true conflict rate over the 48- and 117-commit ranges, which needs the seam rebuilt at v1.10.0
   and only refines an estimate.

## Rules for the work

**Rechecking a Q1 fact.** A Q1 line number, behavior or count in any plan holds at the frozen base `4550edb47`
(`v1.12.4`), unless the plan says it was measured at another commit. Recheck it with
`git -C /Users/gordon/src/q2/external-sources/quarto-cli show 4550edb47:<path>` (or `grep -n` on that output). A count taken from a
scratch corpus rather than from Q1 (a file count in a scratch tree, for example) cannot be rechecked from a clone, so it is a
spot-check and gates nothing.

**Shell conventions.** Every command in the plans assumes a POSIX shell (bash or zsh) on macOS or Linux, with `git`, `gh`, `jq`
and `xargs` on the path. Several use bash features, such as process substitution (`comm -13 <(…) <(…)`) in plan 10. On Windows,
run them in WSL or Git Bash; the Windows suite of permission 7 tests q2 itself and runs the plans\' commands nowhere. CI jobs of
the shared repo run on Linux.

- **Tests first.** Each child plan opens with its test specification; for spike work the first item
  is the oracle that will judge it.
- **Trace additions in separate commits**, cherry-pickable.
- **q2 changes follow the usual gates:** `cargo clippy -p <crate> --all-targets -- -D warnings` and
  `cargo nextest run -p <crate>` per task; the workspace run is a recommendation at phase boundaries.
- **Notes render strictly.** Run `q2 render --strict` on each note before pushing.
- **Q1 behavior must not change,** except for the allow-list in plan 07. Any change to the shared
  tree leaves Q1\'s default list, its luaunit tests and a representative smoke subset green.
- **No pushes without permission,** including the new repo.
- **Baseline freeze:** capture reference artifacts only at the absorbed baseline (decision 16).
- **Never edit the subtree in q2**, and never rebase with the subtree merge in place (see "Landing").
- **Q1 bugs found along the way.** When the work shows a bug in Quarto 1\'s filters, search
  `quarto-dev/quarto-cli` for an existing issue and check Q1\'s head for a fix, then record it in the ledger below
  as a deferred candidate, with the repro and evidence, whether it affects q2, and whether adopting the repo changes
  it. **Candidates accumulate; none is filed unless the user says so** . Adoption alone fixes none
  of them: it changes where a fix lands (once, for both consumers), not whether one exists. When the user does
  file one, say that the fix will be carried in `quarto-pandoc-resources` and that adopting it fixes the bug; do
  not promise adoption.
  - **A fix is its own commit class,** landed after the identity gate of the step that touches the
    same file and never inside a refactor commit, with a test that flips when it lands. The identity
    oracles (plans 04 and 05) are bug-for-bug by design, so an expected diff is declared for each fix.
  - **Plan 07\'s allow-list** carries each Q1-visible change, citing its issue or decision. A fix goes
    into the repo\'s default behavior only if it is on the allow-list. While q2 is ahead of Q1, record
    the divergence in `pandoc-goldens/DIVERGENCES.md` with the issue link.

## Q1 bug ledger

| Bug | Evidence | Q1 issue | Status | Effect on Q1 at adoption | Effect on q2 |
|---|---|---|---|---|---|
| EPUB appendix chapters never get `epub:type="appendix"`: `book-numbering.lua:111` reads `file.appendix` (nil) instead of `currentFileMetadataState().appendix` | Reproduced with a dev build of Q1 (0 marks; 1 with the one-line fix); same code at `origin/main` `cda410214` | [quarto-cli#15408](https://github.com/quarto-dev/quarto-cli/issues/15408) (filed 2026-11-20) | Open; fix not yet in the repo | Appendix chapters gain `epub:type="appendix"` (intended behavior) | q2 already emits the mark through its row 12 patch; row 12 reverts with a Rust stamp as a stopgap, and after the fix lands in the repo q2 gets the mark from the shared Lua and the stamp goes (plan 08) |
| Numbered callouts with `appearance="simple"` print the English category prefix in LaTeX titles, while the default box prints the localized `callout-<type>-title` (`latexCalloutBoxSimple` uses `crossref_info.prefix`) | Reproduced with a dev build of Q1 (`lang: de`, `format: latex`: `Note` in the simple box, `Hinweis` in the default box); q2 carries the fix (quarto-dev/q2#1625) | [quarto-cli#15557](https://github.com/quarto-dev/quarto-cli/issues/15557) (filed 2026-12-21); related #8281 (open; the same split for the HTML cross-reference label) and #14466 (closed; documents `crossref-<type>-prefix`) | Open; fix not yet in the repo | A non-English simple callout title becomes the localized term (a declared change, decision 130, on the allow-list) | q2 already has the fix through row 18; it moves to the shared Lua and q2 keeps the same output (plan 08a) |
| Typst tables ignore the CSS of cells in footer rows and in intermediate body head rows (`Table` in `typst-css-property-processing.lua` visits `tab.head` and `body.body` only) | Reproduced with a dev build of Q1 (footer cells with `background-color` and `font-weight` render as `table.footer([Total], [7],)`); q2 styles them (quarto-dev/q2#1645) | [quarto-cli#15560](https://github.com/quarto-dev/quarto-cli/issues/15560) (filed 2026-12-21) | Open; fix not yet in the repo | Styled footer and body-head cells in Typst gain their fill, weight and the other translated properties (a declared change, decision 130, on the allow-list) | q2 already has the fix through row 19; it moves to the shared Lua and q2 keeps the same output (plan 08a) |
| A margin table that takes the longtable path is not wrapped in `margintable` unless `tbl-colwidths` is set (the fix-up in `floatreftarget.lua` returns before the generic wrapper) | Reproduced with a dev build of Q1 (`kable` cell with `#| column: margin`: longtable with no `margintable`; with `tbl-colwidths` the table is wrapped by `columns.lua`); applying q2\'s unguarded wrap to a copy of the filters double-wraps the `tbl-colwidths` case and fails with `Not in outer par mode` | [quarto-cli#15561](https://github.com/quarto-dev/quarto-cli/issues/15561) (filed 2026-12-21) | Open; fix not yet in the repo, and it needs a guard | Margin tables in the plain case gain `margintable` (a declared change, decision 130, on the allow-list); the `tbl-colwidths` case stays byte-identical | q2 already wraps the plain case (quarto-dev/q2@fd8b4c91c); the shared version adds the guard, and q2 keeps its output (plan 08a) |

Existing Q1 issues found by searching (not filed by us): quarto-cli#14778 (`tbl-colwidths` round-trips
through `SimpleTable` and drops table attributes; q2 would activate that path if it forwarded the option) and
#15215 (the first of two annotated cells is dropped; open PR #14170 adds Typst code annotations and a new
TypeScript-supplied param, `syntax-highlighting-mode`, the main risk for the first real import; on 2026-12-22 it was open
with merge conflicts, and it also edits `definitions.typ`, row 14\'s file). The author-particle fix is already in
the base commit (#12649, `5f06c8dae`).

Deferred candidates (not filed; they accumulate until the user says otherwise; none is worth filing yet):

| Candidate | Evidence | Affects q2? | Does adoption change it? |
|---|---|---|---|
| A `.proof` Div crashes Q1\'s JATS render: `crossref/theorems.lua:71` indexes `el.attr.identifier` on a node with no `attr` | `::: {.proof}` with one line of text, `--to jats`, exit 1; found at `cda410214` (the line read and confirmed); no existing issue in three searches | Probably not; q2 does not render JATS through pandoc (inferred) | No; the fix (a nil check) would be carried in the repo |
| A user-authored `.hidden` Div probably prints its content in typst and docx | Inferred; needs a Q1 repro first | Possibly, since q2 runs the same Lua for typst and docx; the one to repro first | No |
| `coalesce_filters` drops `traverser` for plural `filters=` entries | Read | Only if a plural entry relies on it (not checked) | No; plan 05 hands plural entries through unchanged (decision 26) |
| The `package.path` leak after a failed `require` (`init.lua:286-307`) | Verified, native and pandoc.wasm | No, for the profile lookup | Sidestepped: the explicit-path loader never triggers it; the wrapper still leaks for other requires |
| The LaTeX contents title is forced to English | Inferred; needs a `lang: es` fixture | q2 now supplies `toc-title-document` and the other language terms as top-level filter params (`insert_language_filter_params`), so it localizes them; the Q1 side is unchecked | No |

## Verification status

The reviews that checked the claims above, and the agent claims they did not re-run, are in the
[verification history](2026-11-19-quarto-pandoc-resources/research-verification-history.md).

**Not verified:** the remaining survey rows (a spot-check of all 28 decision rows and 14 sampled
rows found 5 of 28 wrong or stale); the shim\'s Rust tests against a loaded shim; the lazy shortcode filter; that the Julia-engine tests fail on the reference machine;
the Windows checkouts of subtree content (only a simulated autocrlf on macOS was run; decision 68 runs the Windows suite on the q2 PR); the wasm gate of plan 03 (plan 03\'s gates item runs it); and a recapture on a second machine (decision 68: a Linux recapture in plan 04).
