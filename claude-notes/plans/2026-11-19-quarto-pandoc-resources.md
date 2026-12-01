---
title: 'Epic: Shared pandoc resources repo for Quarto 1 and Quarto 2'
date: 2026-11-19
date-modified: 2026-12-01
description: 'Moves the Quarto 1 Lua filters, the pandoc data directory, and the Typst, LaTeX and Beamer template partials into quarto-dev/quarto-pandoc-resources, consumed by q2 as one subtree and by Quarto 1 as per-tree subtrees (proved locally), through a host profile that q2 owns.'
status: draft  # Structural design questions settled 2026-11-20; the push-related and assembly questions settled 2026-11-24 (decisions 31-36), later rulings through 2026-12-01 (decisions 37 and up). Open: the per-filter (Tier 2) and interference rulings and the items listed under "Decisions deliberately not made".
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
chain, neutralizing pieces with gate parameters and patches (fourteen rows in plan 08; thirteen once the head refresh drops row 13). The goal:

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

## Current state (2026-11-20)

- **New repo:** exists, public, no commits, README or license. It was created as
  `quarto-lua-filters` and renamed because it holds more than Lua. Local clone:
  `~/src/quarto-pandoc-resources`, linked as `external-sources/quarto-pandoc-resources` in the main
  q2 checkout.
- **Q1\'s head:** `origin/main` in the local quarto-cli checkout is `cda410214` (2026-11-17) and pins
  pandoc 3.13. Its five resource trees show no diff against v1.12.3 (verified with `git diff --stat`;
  the local `origin` ref was not refreshed by a fetch). By 2026-11-24 `origin/main` had moved to `a63cc8951`,
  eight commits on, none touching the six paths (verified on a fresh blobless clone), so `cda410214` stays the
  base. The repo is seeded from Q1\'s head.
- **q2\'s vendored copy** is v1.11.6 plus q2\'s patches, so plan 00 refreshes it to Q1\'s head
  before anything else.
- **License:** MIT, matching Quarto 1 since 2023-11-15 (commit `28cdb28f9`) and q2. The vendored
  tree also carries third-party headers that need a notices file
  ([license note](2026-11-19-quarto-pandoc-resources/research-license-and-notices.md)).
- **Planning baseline:** this epic lands after the TeX-output epic (`feature/tex-output`, worktree
  `.worktrees/workspace-2`), and this branch is rebased onto it (2026-11-20). `feature/tex-output`
  (HEAD `72dbc18bd`) is 24 commits ahead of this branch\'s merge-base (`a356ece1a`). Of the TeX
  epic\'s plans, 05.6, 07.4, 07.5 and 08.4 to 08.7 are done; 08.8, 08.9, 10.1 and 10.4 are open (they
  touch only lint and docs). None of the 24 commits touches `resources/pandoc-filters`,
  `crates/quarto-core/src/pandoc_filters`, the lints, `vendored.toml` or `.gitattributes`
  (`git diff --stat`); the overlap is `pandoc_request/formats.rs` (+152) and
  `pandoc_request_exports.rs`. Plan 00 starts only after the TeX epic is on `main` and this branch is
  rebased onto it once.
- **Trace foundation (merged to `main`, not in this branch):** PR
  [#1271](https://github.com/quarto-dev/q2/pull/1271) records the exact pandoc invocation (AST,
  decoded filter params, argv, job id) in the pipeline trace. It merged as `0ac753bd8` on 2026-11-19;
  this branch has neither it nor its ancestor (verified), and gets it with the rebase onto `main`.
- **Spike (throwaway):** branch `spike/filter-registry` (local only, worktree
  `.worktrees/spike-filter-registry`), commit `58f53899e`, proves that a registry plus an assembly
  list reproduces Q1\'s list: list identity only (92 names, same table identities), not output
  identity. It has no tests.
- **Survey research:** under `claude-notes/research/2026-10-05-q1-lua-filter-survey*`; model output,
  about 41 percent spot-checked ([status](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md)).

## Branch and worktree state

| Thing | Where |
|---|---|
| Integration branch for this epic | `feature/quarto-pandoc-resources`, worktree `.worktrees/workspace-1`, rebased onto `feature/tex-output`; it is the **development branch**; it is rebased onto `main` once before plan 00 (which brings in #1271) and never after plan 02 adds the subtree; the assembled final branch is the one that follows `main` (Landing 3) |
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
2. **Scope: five trees, mirroring Q1\'s `src/resources/` exactly**, reference copies included:
   `filters/`, `pandoc/datadir/`, `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/` and
   `formats/beamer/pandoc/`; plus `tests/unit-lua/` as a sixth path, mirroring Q1\'s
   `tests/unit-lua`. Q1 uses the reference copies (`latex.template`, `latex.common`,
   `beamer.template`) for a manual review at each pandoc bump, so they stay. q2\'s directories
   `typst-template/`, `latex-template/` and `beamer-template/` take the Q1 paths. None of the
   template trees is in `share_tree_version`, so the rename changes no request golden. The repo
   also carries repo-level files (`CONTRACT.md`, `PINS.toml`, `NOTICE`, `README.md`, scripts, CI) and a
   short list of **repo-only files inside the trees** (amended 2026-11-24 from "one file"):
   `editorial-marks.typ` (decision 20), the seam modules under `filters/modules/` (registry, loader, bundle
   definitions, `profile_contract.lua`) and the new luaunit files under `tests/unit-lua/`. None is
   q2-specific.
3. **License MIT**, with a notices file for the third-party headers.
4. **q2 consumes the whole repo as one git subtree** at `resources/pandoc-resources/`, synced by an
   xtask following the `extension-subtrees` precedent. q2 embeds only the five tree prefixes, through
   an explicit list in the staging code (the reference copies, tests, scripts and repo-level files are
   skipped); the vendored registry claims the rest, and a q2-owned manifest records the repo commit
   and a hash of the whole subtree. **q2 never edits the subtree.**
5. **Quarto 1 consumes the repo as subtrees, one per tree**, proved by a local quarto-cli branch
   (plan 07). The repo\'s CI publishes one split branch per tree (`git filter-repo --subdirectory-filter <tree>`, decision 38)
   and split tags `split/<release>/<tree>` per release (ruled 2026-11-24); Q1 adds rows to its existing `pull-git-subtree` tool, one per tree,
   pulling from a tag. This replaces the earlier path-preserving sync. The repo\'s layout therefore
   keeps mirroring Q1\'s.
6. **History:** build the repo with `git filter-repo` on a fresh, full clone of quarto-cli, keeping
   Q1\'s blame, with `--path-rename` so the repo is root-relative. The repo is public, so history
   is hard to rewrite after the first push, so commit messages are rewritten to be inert (owner-less
   `quarto-cli#N`, a `Quarto-CLI-Commit:` trailer; ruled and tested 2026-11-24) and Q1\'s tags are not
   carried (plan 01). Until Q1 adopts the repo, a documented script applies
   path-renamed patches of Q1\'s changes to the five trees (it applies patches, never mirrors, so
   repo-only files survive); Q1\'s pin is frozen from plan 00 until the first push.
7. **Base: Q1\'s head.** q2\'s vendored copy is refreshed to the same commit first (plan 00), as a
   separately reviewed step, so the identity proofs compare against a head baseline and plan 02\'s
   switch to the subtree stays byte-identical.
8. **Compatibility:** `main.lua`, `quarto-init.lua`, `crossref.lua` and `qmd-reader.lua` keep their
   paths and the `QUARTO_FILTER_PARAMS` protocol is unchanged. The profile is discovered without a
   parameter (decision 9).
9. **A host profile, discovered by presence at a fixed path.** `main.lua` looks for
   `modules/quarto-host-profile.lua` next to itself (the directory of `PANDOC_SCRIPT_FILE`) by
   listing `modules/` (amended 2026-11-24, because `io.open` returns errno 2 natively and 44 under
   pandoc.wasm, and treating every `io.open` failure as "absent" would swallow a permission error), then
   `io.open`, `loadfile` and `pcall`. An absent file means no profile; an unreadable or erroring file
   fails loudly. This replaces `pcall(require, ...)`, which a stray file in the working
   directory can shadow and which leaks `package.path` on failure (both verified, native and
   pandoc.wasm). No new parameter, so `QUARTO_FILTER_PARAMS` and the four recorded-request tests are
   untouched. The profile returns `assembly` (ordered segments; the loader owns the user-filter
   entry-point markers), `modes` (validated enums), `services` (functions), `api_version`, an
    optional `register` and the generated `excluded` table (decision 29; six keys, plan 03). Q1 has no profile and runs its default list unchanged. The name differs from
   Q1\'s existing `param("quarto_profile")` on purpose.
10. **q2 owns its host side in `crates/quarto-core/filter-host/filters/...`:** the profile, the shim,
    its probe and the services. It is a fourth `include_dir!` under logical `filters/` paths in
    `share_tree_entries()`, hashed with the share tree by construction. A test fails if any two of the
    three sources (the repo trees, `formats/docx`, the host directory) produce one logical path,
    compared case-insensitively. The `crossref_numbering` module and its mode stay in the shared repo
    (plan 03); only q2\'s profile chooses `external`.
11. **Seams land in the shared repo; every change there is Q1-safe or allow-listed.** A change is
    Q1-safe when Q1\'s output is byte-identical; a deliberate, declared Q1 change (a bug fix, or row 11)
    goes on the allow-list in plan 07 (see "Rules for the work"). One declared prerequisite (decision 20, ruled
    2026-11-30): a Q1 that takes the repo must carry the one-line `format-typst.ts` partial-list addition, so
    "Q1-safe" for row 14 means safe for a Q1 that has taken the 07b change; Q1 does not pull the repo before
    then, so no released Q1 breaks. **Review date (ruled 2026-11-24):
    2027-06-30, or six months after the first public push if that is later.** If Q1 has then neither merged
    the adoption change (07b) nor given a dated plan to, "Q1-safe" stops being a gate and becomes a
    declared-deviations rule: a seam may change Q1\'s default output if it is listed in a checked-in
    `Q1-DEVIATIONS` file with a reason, Q1\'s default list names and order still match the fixture and the
    luaunit tests pass, and the 07a differential, kept as `scripts/q1-differential`, runs against Q1\'s latest
    release in a scheduled non-gating job whose diff is attached to each import PR. The README then says
    plainly that the repo is q2-first and Q1-compatible on best effort.
12. **Bundles become declarative lists of members, before the profile seam**, so a profile can drop
    a member of a `combineFilters` bundle. Every member gets a name; consecutive members are
    re-bundled into one traversal (plan 05).
13. **The contract:** `CONTRACT.md` plus a machine-readable schema (`filters/modules/profile_contract.lua`)
    and a lock file in the repo, in two directions (what the repo gives a host, and which Q1 internals
    an overlay may rely on). The guards that check the second direction run in the repo\'s CI as well
    as in q2 (plan 03).
14. **Unclassified entries do not run.** The profile names what runs; a Q1 filter nobody has
    classified fails the classification test hard and stays out of q2 until classified.
15. **Order of work:** 00 absorb, 01 repo, 02 q2 consumes, 04 replay oracle, 05 declarative bundles,
    03 registry and profile seam, 08 patches, 07a Quarto 1 proof of concept, then the repo\'s first
    push (the user\'s permission), then the q2 final assembly. 06 pruning follows 03 and does not gate
    the push. A **null-seam rehearsal of 07a runs right after plan 01** (plan 07, "07a-0"; ruled
    2026-11-24). 07b (real adoption) is outside the epic. Plan 02 switches q2 to the subtree while it still
    holds q2\'s current patches, through an unpushed `q2-carry` working branch (a per-row commit stack)
    in the new repo (plan 01); the carry disappears before the first push.
16. **Baseline freeze rule:** every reference artifact (recordings and TeX baselines) is captured at the absorbed baseline, before any refactor (the Q1 params blobs are captured in 07a-0 at the frozen pin, decision 67); the new gfm and odt fixtures and the other fixtures plan 04 adds are
    captured against the tree whose share-tree id equals the baseline\'s (the carry-identical tree), and each such
    capture changes no baseline file (reworded 2026-12-01, third review: plan 04 captures them after plan 02, so
    "at the absorbed baseline" was literally false).
17. **Landing** (see below): development uses the subtree as scaffolding; the final history is a
    squash with the subtree commits dropped and the subtree re-added at the tip.
18. **Trace additions are separate commits**, cherry-pickable. The request manifest of plan 04 also
    records the repo commit, the profile\'s `api_version` and its modes.
19. **Corpus:** gfm and odt join the oracle; no HTML slide format; TeX stays covered by its goldens and
    the Q1 smoke tier.
20. **Patch rows (plan 08):** row 11 (per-occurrence citeproc) lands unguarded and is allow-listed;
    row 12 (book numbering) reverts, with a Rust epub appendix stamp as a stopgap until the fix for
    quarto-cli#15408 lands in the repo; row 14 (Typst editorial marks) becomes a shared partial with a
    conditional include on the variable `editorial-marks`, which q2 sets on every Typst render. **Ruled
    2026-11-30 (option B):** Q1 stages Typst partials from a fixed list (`format-typst.ts:134-142`) and pandoc
    resolves a named partial at template-parse time even in a false branch, so an unpatched Q1 fails every Typst
    render (exit 97; verified). The Q1 adoption change (07b) therefore adds `editorial-marks.typ` to that list,
    one line of TypeScript; 07a applies the same line in its scratch Q1; and the repo\'s `definitions.typ` is
    Q1-safe only for a Q1 that carries it (see decision 11).
21. **CI:** the repo runs luaunit, `luac -p`, the bundle-chunk check, the identity
    tests, the pin check, direction-2 guards and the notices and line-ending checks (plan 01). q2 adds a
    scheduled pull check after the repo is public (plan 02); the pull PR itself is the proof for q2.
22. **WASM is in scope:** the explicit-path loader is gated by a small probe test under pandoc.wasm
    next to the existing `pandocHost.wasm.test.ts` (plan 03; implemented as an extension of an existing wasm test, not a new probe).
23. **Pampa-hosted Lua is out of scope.** Format-agnostic filters that q2 lacks are missing q2
    features, to be carried by option 1 (keep the Lua in pandoc) until they are ported (option 2) or
    dropped (option 4); writer-side filters stay in pandoc.
24. **Planning baseline is `feature/tex-output`** (above). Spike work is throwaway, and only durable
    infrastructure lands, as its own commits.

Rulings of 2026-11-24 (after the four-agent review; the user ruled on each):

25. **Required entries.** The registry holds a `required` set (initially `init-quarto-meta-init`,
    `init-quarto-custom-meta-init`, `normalize-capture-reader-state`, `flags`, in default order, which is the
    order the loader asserts; the earlier order failed the loader, verified 2026-11-30). A profile must still
    name them; the loader asserts each is present once and in default order; `required` is a third
    classification status (plan 03).
26. **Plural `filters=` entries are atomic registry entries named by the parent** (seven of them); the
    loader hands the original entry tables through and does not re-expand them (plans 05, 06).
27. **Two fixture classes.** "q2-reachable" fixtures are rendered through q2; "synthetic" fixtures are
    recordings with a hand-edited input, captured at the baseline. A synthetic fixture satisfies a mutation
    check, but only q2-reachable fixtures count as evidence for `kept`; an entry only a synthetic fixture
    exercises is q2-dead (plans 04, 06, 07a). **Corrected by the round-2 review:** `post-render-docx-fixups`
    is q2-reachable (q2 respells `alt` as `fig-alt` and relies on it) and takes a q2-reachable fixture;
    `pre-shortcodes-filter` has `reach: none` because its gate flag is never set; and no synthetic fixture
    was found for `crossref-preprocessTheorems`. Only `pre-contents-shortcode-filter` and
    `pre-combined-hidden` are satisfied synthetically.
28. **The interference screen has four signals;** the fourth is the member-level leave-one-out output
    diff (plans 04, 06).
29. **The profile\'s `excluded` table is generated one way from plan 06\'s ledger,** with an optional
    `formats` list added to the schema; the classification test resolves per format (plans 03, 06).
30. **Tier 2 and interference rulings so far.** `engine_escape`: side `rust`, q2\'s profile drops the
    member. Citation and license metadata: dropped on the pandoc leg once `normalize` is split into named
    steps (plan 05); authors normalized twice stays undecided. Para image handler: kept, side `lua`, with
    the `image_alt_encode.rs` workaround. `finalize-bookCleanup`: kept, side `rust-relies-on-lua`. The
    `.hidden` footnote is parked with the `strip-notes-from-hidden` ruling. All other Tier 2 candidates
    are open.

Rulings of 2026-11-24, round 2 (after the implementability and risk review; the user ruled on each):

31. **Commit messages are rewritten owner-less.** A bare `#N` becomes `quarto-cli#N`, a qualified
    `owner/repo#N` becomes `repo#N`, and each seeded commit gets a `Quarto-CLI-Commit:` trailer added in
    `--commit-callback`. A throwaway-repo test showed that `owner/repo#N`, a bare issue URL and a markdown link
    all add a backlink, that keywords with the first two also close the issue, and that only the owner-less
    form does neither. Q1 tags are not carried (plan 01).
32. **The first push is rehearsed in a private staging repo** with the same name on the user\'s personal
    GitHub account (Gate 2; plan 01). The public push repeats the same filter-repo command.
33. **Refs, cadence, import and sunset.** Split tags are `split/<release>/<tree>`; releases are
    `vMAJOR.MINOR.PATCH`, cut when content changes; the import is a hybrid (weekly dry-run with one rolling
    issue, a PR monthly or on demand); the review date for "Q1-safe" is 2027-06-30, or six months after the first public
    push if that is later (decision 11; plans 01, 02, 07).
34. **A null-seam rehearsal of 07a runs right after plan 01** (plan 07, "07a-0"), and 07a\'s smoke subset adds
    html, revealjs, dashboard, JATS and asciidoc.
35. **The assembly schema is named segments mirroring Q1\'s group tables** (`init`, `shim`, `normalize`,
    `pre`, `crossref`, `layout`, `post`, `finalize`), concatenated in Q1\'s order with the markers at fixed
    boundaries (plan 03).
36. **The subtree merge commit is the one accepted exception to the linear-history preference** (Landing; the
    julia-engine subtrees are the precedent).

Rulings of 2026-11-30 (round 3; the user ruled on each; row 14 is in decision 20):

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
39. **q2\'s staleness alarm is a gate before the first public push** (round-3 pre-mortem: the tracking machinery
    goes quiet, and the first real pull lands as one large hand-resolved batch). The alarm part of plan 02\'s
    scheduled pull check lands before the push, not after the repo is public; the rest of that workflow stays
    after. Amends decision 21. Plans 02, 01; Gates item 6.
40. **The Q1 differential runs at the end of each of plans 05, 03 and 08**, not only at 07a, widened to revealjs,
    JATS and one extension; the harness is the one 07a-0 builds. Plans 05, 03, 08, 07.
41. **The rule 4 (`@handle`) rewrite stays as applied** (backslash added to the lookbehind; the `@reactive.Calc` and
    `@exm-boids` over-matches accepted). Plan 01.
42. **The ledger bootstrap is written in plan 03** (ruled 2026-11-30, option A): one `kept` row per registry name,
    and the ledger schema gains `gate`, `owner`, `revisit` and `formats`, so the `excluded` generator and its drift
    test exist before the first push. q2\'s profile runs every default entry today (93 at v1.11.6, 94 at Q1\'s
    head), so the generated table starts
    empty; plan 06 only appends rows as rulings land and stays non-gating. The generator is an xtask in q2 beside
    `gen_math_spec.rs`. Plans 03, 06.
43. **The census and signal 4 move from plan 04 to plan 06** (ruled 2026-11-30, option B): the census needs plan 03\'s
    registry and signal 4 needs plan 05\'s member names, and neither gates the push. Plan 04 keeps identity mode,
    the corpus, the request manifest and the mutation check. Plans 04, 06.
44. **The lost `--follow` history of the moved files is accepted** (ruled 2026-11-30, option A). The README says so
    and names the trailer. Plan 01.
45. **Where the Tier 2 Lua is unreachable is q2\'s responsibility, and the plans keep the Lua for now** (the user,
    2026-11-30: all of Tier 2 will eventually be implemented in q2, the QPR work does not wait for it, so keep).
    Plan 04 adds labeled and document-level-option twins to the corpus; the gap list is
    [research-reachability-gaps.md](2026-11-19-quarto-pandoc-resources/research-reachability-gaps.md). Where the
    Rust fixes go is decision 49.

Rulings of 2026-12-01 (round 4; the user ruled on each):

46. **The Q1 default-list identity check compares against a list generated from Q1 itself**, not a hand-recorded
    fixture. The expected list comes from running Q1\'s own `main.lua` at the commit `PINS.toml` pins, with a dumper
    and a `QUARTO_FILTER_PARAMS` blob captured from a real Q1 render; the check compares name, order, `traverser`,
    `flags` and plural shape with the seamed loader\'s list. It runs on every repo PR, on every `import/*` PR and in the
    weekly dry run (with the patches applied in a scratch worktree). The loader\'s default groups stay hand-written.
    Why: round 3\'s hand-written copy lost `pre-citation-title` and `finalize-section-ids` at Q1\'s head with no error,
    and replaying v1.11.6 to the base on a seamed tree loses entries whenever a `main.lua` conflict is resolved by
    keeping the seam side (spike item 7, verified). The check does not see an entry merged in Q1\'s old `filter =
    <call>` shape, because the dumped entry equals Q1\'s; decision 54 makes the loader reject it. The repo\'s CI
    therefore needs a Q1 clone at the pin. Plans 01, 03, 05.
47. **The classification test runs in q2\'s CI, not the repo\'s** (amends decision 21). It checks every registry name
    against a profile\'s lists and its `excluded` table, and the only profile and the ledger that generates that table
    are q2\'s (decisions 10 and 42); the repo, which has no profile, has nothing to check them against. The repo keeps
    the checks that need no profile: the `required` set\'s luaunit test and the identity test. Plans 01, 03.
48. **A `required` name may never appear in `excluded`**, with or without `formats` (amends decision 29\'s schema).
    Otherwise a row excluding, say, `init-quarto-custom-meta-init` for epub passes classification and fails only in
    the loader, at a user\'s render. q2\'s classification test enforces it; dropping a required entry means changing
    the repo\'s `required` set. Plan 03.
49. **The Rust fixes for the reachability gaps are outside the epic, but before the q2 PR** (amends the open item of
    decision 45). The epic\'s identity proofs stay bug for bug and its gates do not wait for the fixes. After the epic
    closes, the fixes continue on the same development branch, each as its own change with the user\'s per-feature
    ruling first (port to Rust, or forward the option to the Lua; forwarding `tbl-colwidths` meets quarto-cli#14778),
    and each declaring its expected output diff instead of claiming identity. They are tracked in a follow-on plan
    written when the epic closes, from the gap list in the reachability note, not as braid strands. Landing step 4.
50. **Q1\'s `COPYRIGHT` gap is raised in the 07b conversation, and the README says nothing about the relicense.** The
    repo\'s own `NOTICE` is complete; per-tree subtrees do not carry it to Q1, so the user proposes that Q1 fill its
    empty `COPYRIGHT` exceptions from it (plan 07, question 15), outside the epic. No README line about the
    2023-11-15 GPL-to-MIT relicense (plan 01).
51. **Gitleaks runs over the full staged history in the private staging rehearsal** (plan 01). A first run on
    2026-12-01, over round 4\'s staging checkout (the seeded history plus the seam and CI commits), found no leaks
    (gitleaks 8.30.1, 2,369 commits, merge diffs not scanned). The token-pattern scan in `check-history` stays.
52. **A Typst partial the repo adds is a declared Q1 change, enforced in CI.** `CONTRACT.md` says a new partial
    referenced from a Typst template goes on plan 07\'s allow-list with the one-line `format-typst.ts` addition and
    does not land before Q1 carries it (generalizing decision 20 beyond `editorial-marks.typ`); a repo CI check
    compares the referenced partials with Q1\'s staged list at the pin. Round 4 found that list is the only place
    where Q1 enumerates files the repo adds. Plans 03, 01.
53. **The pruning ledger lives at `crates/quarto-core/filter-host/ledger.jsonl`**, next to the profile whose `excluded` table it
    generates, outside the embedded `filter-host/filters/` directory (so not in the share tree or its hash). It is
    a build input of the `gen-excluded` xtask and the drift test, so it does not live under `claude-notes/`; the
    `ledger.md` summary and review diffs stay beside plan 06. Plans 06, 03.
54. **The registry rejects `filter` and `filters` on a default-group spec** (ruled 2026-12-01, option A′). Every spec
    in the segments that `default_groups()` adds, including `quarto_ast_pipeline_specs()`, must build its filter
    through `make` (or `members`); `add_entry` fails through `fail_()` (an `assert`, because Quarto overrides `error`)
    with a message that names the entry and says to use `make`. The shim segment and entries a profile adds through
    `register(registry)` keep the fallback, because they hand over filters already built. Why: spike item 7 showed the
    real `import-from-q1` merging Q1\'s definition-list entry in the old `filter = <call>` shape inside the seam\'s
    specs with no conflict; `luac -p`, the loader and decision 46\'s identity check all accepted it, since
    `materialize()` falls back to `spec.filter`. A wrong-shape entry is built even when a profile excludes it, which
    defeats the laziness that pruning relies on. With the rejection the loader aborts, the identity dump comes out
    empty, and the identity check that already runs on every `import/*` PR and in the weekly dry run fails. Rejected:
    a static lint over the spec files (pattern matching over Lua source; it misfires on a `local filter` variable)
    and accepting the gap. Plans 05 (where it lands, decision 55), 03, 01. Decision 56 says how the loader tells default specs from profile entries.
55. **Plan 05 lands the registry skeleton; plan 03 adds the profile** (ruled 2026-12-01, implementability review).
    Plan 05 runs first but its bundles live "behind the registry", which plan 03 used to deliver. Plan 05 now lands
    the registry module, the default groups, `materialize`, the no-profile loader with its explicit-path helper and
    the `QUARTO_HOST_DUMP` hook, identity test first; plan 03 adds profile discovery, `register`, `assembly`, modes,
    services, the `required` set and the contract. Plan 05\'s drop-member test runs through the replay tool\'s `--share-dir` with a throwaway profile, since the repo
    has none (amended by decision 63: that test moves to plan 03). Rejected: running plan 03 first. Plans 05, 03.
56. **A profile registers through a facade, into the shim or new segments only** (ruled 2026-12-01; makes decision 54 implementable; decision 64 narrows it
    to the shim). The loader adds the default groups through an internal call that validates every spec and
    member (no `filter` or `filters`). `register` receives a facade exposing only `add_entry` and `add_segment`; it
    marks its entries as profile-made, accepts only the `shim` segment and segment names the repo does not define,
    and rejects a `members` bundle (a profile may drop members, never define bundles). The registry is sealed after
    `register`, and the standalone pipeline materializer (`quarto_ast_pipeline()`) uses the same validation.
    `materialize()` keeps the `filter` fallback only for profile-made entries. Why: in the prototype, `add_entry`
    sees only a segment name and `register` gets the live registry, so a profile could append to `pre` or edit
    `registry.specs`. Rejected: letting profiles add entries to default segments. Plans 03, 05.
57. **A release publishes its split tags only from a green commit on `main`** (ruled 2026-12-01). On a tag event the
    publish job first checks `git merge-base --is-ancestor $GITHUB_SHA origin/main`, and it `needs` the CI workflow
    (called through `workflow_call`) to pass on that commit, because the tags it pushes never move. Each release is recorded as a GitHub Release whose notes are its
    manifest (the release commit, and per tree the split commit id and tree id; plan 01). Bumping the
    `git-filter-repo` pin is a deliberate MAJOR event under a written rule in `RELEASING.md`, since it can change the
    ids the re-split guard compares (decision 38). Rejected: the ancestry check alone. Plan 01.
58. **The user opens each import PR locally** (ruled 2026-12-01). A PR created with `GITHUB_TOKEN` triggers no
    `pull_request` workflows, so the identity check and check-history\'s import mode would never run on it, and a
    conflict needs a person anyway. The weekly workflow only dry-runs; the user runs `import-from-q1` and pushes
    `import/<sha>` with their own credentials, and a new import PR closes any older open one. Rejected: a workflow
    with an app token. Plan 01.
59. **The repo ships a Q1-side subtree check** (ruled 2026-12-01). `scripts/verify-q1-subtrees` reads a release\'s
    manifest (decision 57\'s GitHub Release) and, in a Q1 checkout, checks that each prefix\'s tree id
    (`git rev-parse HEAD:<prefix>`) equals the manifest\'s tree id, that all six rows come from one release, and that
    each recorded split descends from the previous one (refusing a rollback the pull tool would skip silently).
    `CONTRACT.md` gets a short Q1 pull runbook: merge commits only, never rebase, all six rows from one tag, a
    rollback by hand. Why: every trap in plan 07 was prose, and 07b is outside the epic. Rejected: leaving it to 07b.
    Plans 01, 07.
60. **q2\'s staleness alarm lands early on q2\'s `main`** (ruled 2026-12-01; amends Gate 6). It is its own small PR,
    reading `QUARTO_CLI_PIN` (`crates/quarto-core/src/pandoc_filters/mod.rs:31`; superseded by decision 62 until the subtree lands) until the subtree lands and then
    `PINS.toml`, because a scheduled workflow runs only from the default branch and `PINS.toml` reaches q2\'s `main` only with the first push. Gate 6\'s evidence is one successful run in `gh run list
    --workflow=<name> --branch main`. Rejected: relaxing Gate 6 to "wired". Plan 02. Decision 62 changes what it
    compares before the subtree lands.

Rulings of 2026-12-01 (second implementability review; the user ruled on each):

61. **Gate evidence is bound to commits.** Gates 2 and 4 record the repo SHA they ran on, and every q2 gate records
    the q2 commit. The repo tip pushed publicly must equal the SHA of Gates 2 and 4, or both re-run at the new tip.
    After the final squash, the re-add and the last rebase, `git diff --name-only <dev-tip> <assembled-tip> -- . ':!resources/pandoc-resources'` lists only files that `main` changed between the two bases (`git diff --name-only <old-base> <new-base>`; OLD-BASE is recorded in plan 00, and the check is a subset test, so a file that both `main` and the branch touched passes) plus the two files the xtask writes outside the prefix (`dev-docs/pandoc-resources-pins.toml` and the `vendored.toml` version), and the replay oracle and `cargo xtask
    verify` (with the WASM leg) re-run on the assembled branch before the q2 PR. Why: 07a and Gate 5 can still add
    repo commits after Gate 2, and Landing step 2 re-checked only the subtree tree. Rejected: a single re-run at the
    end without SHAs, and leaving it as it was. Plans 01, 02, 07.
62. **Before the subtree lands, q2\'s staleness alarm compares Q1\'s `main` with the frozen base commit** (amends
    decision 60). On q2\'s `main`, `QUARTO_CLI_PIN` is still `v1.11.6`, because plan 00\'s refresh stays on the
    unpushed branch, so comparing it would fire on the first night and every night after. The workflow records the
    frozen base (`cda410214`, plan 00\'s commit) and measures the lag the first real import must absorb; after the
    subtree lands it reads `PINS.toml`. The `import-dry-run` check is skipped until the repo is public. Gate 6\'s
    evidence is unchanged. Rejected: keeping `QUARTO_CLI_PIN` with a rolling issue open from day one, and a
    wiring-only gate. Plan 02.
63. **Plan 05 proves member dropping without a profile; the replay-based drop-member test moves to plan 03**
    (amends decision 55). Plan 05\'s loader has no profile discovery, so nothing could load the throwaway profile
    decision 55 named. Plan 05 tests the bundle builder with luaunit (a member list minus one; the remaining
    consecutive members re-bundle into one traversal); plan 03 runs the single-file-book drop-member test through
    `--share-dir` with a throwaway profile. Rejected: a test-only profile hook in plan 05, and moving all of it to
    plan 03. Plans 05, 03.
64. **`register` accepts only the `shim` segment** (amends decision 56). Decision 35\'s loader concatenates segments
    in Q1\'s fixed order with markers at fixed boundaries, so a segment the repo does not define has no position.
    q2\'s profile needs only `shim`; any other segment name fails. A new placement, should one be needed, is a
    contract change in the repo. Rejected: `add_segment(name, {after = <segment>})`. Plan 03.
65. **A conditional omission is classified through an optional `when` on `excluded`** (additive to decision 29\'s
    schema, so `api_version` does not bump). q2\'s profile omits `resource_refs_image` only when `single-file-book`
    is set (plan 08, row 9), and a static, per-format `excluded` table cannot say that. An entry such as
    `when = { param = "single-file-book" }` applies only when that parameter is truthy; the ledger gains the same
    column, and the classification test resolves the list once per declared condition as well as with none, and requires every omitted name to match an entry for that condition. `when` differs from `gate`, which records the parameter an entry self-gates on. Decision 48 still holds: a `required` name never appears, with or without `when`. Rejected: enumerating every parameter combination with no record of the omission, and classifying only the default context. Plans 03, 06, 08.

Rulings of 2026-12-01 (third implementability review, the Lua author\'s and the day-one executor\'s views; the user ruled on each):

66. **The pin is recorded as a 40-character commit sha** in the README line, `resources/vendored.toml`,
    `QUARTO_CLI_PIN` and `ROUTE_N_ARITY_RECORDED_AGAINST_PIN` (amends plan 00\'s "commit and nearest tag"). Q1\'s head
    has no tag, and plan 02 compares the constant with `PINS.toml`\'s commit, so a sha in plan 00 means plan 02
    changes no format. Rejected: a tag now and a sha in plan 02 (two edits to the same tests). Plans 00, 02.
67. **The Q1 params blobs are captured in 07a-0, not in plan 00** (amends decision 16 and plan 01). Plan 00 is q2 only
    and has no Q1 dev tree, Deno 2.9.8 or dumper to check a blob with; 07a-0 has all three. One blob per format
    (typst, html, docx, latex), path-valued keys scrubbed because the files land in a public repo, checked in as
    `scripts/ci/q1-params-<format>.b64`. Plan 01\'s identity job is written in plan 01 and runs once 07a-0 supplies the
    blobs, before Gate 2. Rejected: keeping it in plan 00 with the recipe spelled out. Plans 00, 01, 07.
68. **Windows and second-machine checks** (amends "Not verified"). Windows is now in CI on `main` as a manual
    `workflow_dispatch` of `test-suite.yml` with `runners` set to `["windows-latest"]`, so the subtree-checkout check
    runs on the q2 PR: after it opens, dispatch it on the assembled branch and record the result (Landing step 4; it
    follows the first push, so it cannot gate that push). The recordings recapture is repeated on a Linux runner after
    plan 00 through the new `--out-dir` option, and it requires zero diff for the 18 strict files plus normalized
    epub (plan 04). Rejected: accepting either as a residual risk. Plans 02, 04.

## Decisions deliberately not made

The user takes these in separate sessions. The plans record facts and questions, not answers.

- **The remaining per-filter (Tier 2) and interference rulings** (those made so far are decision 30):
  which individual filters q2 keeps, drops, or ports to Rust, and which side is right for each Lua and
  Rust interference entry. The list is in
  [research-tier2-front-end-features.md](2026-11-19-quarto-pandoc-resources/research-tier2-front-end-features.md);
  the screen that finds interference is in plan 04.
- **Open after the round-2 review** (each is written up in the plan that owns it):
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

1. **Development.** The subtree is scaffolding. The repo clone holds the work; q2 pulls it with
   `git subtree pull --squash` from the local path, committed with a marker message, and never edits
   the prefix (a hash manifest and a lint guard it). Each step runs the gates and the identity
   oracle, and the results go in the plan notes.
2. **Final assembly.** Snapshot the development branch (`/git-revise` does this to `history/...`). Every gate
   has recorded the commit it ran on (decision 61).
   Run `/git-revise squash` with the subtree commits dropped, then re-add the subtree at the tip with the xtask, as the user usually does, from the local clone at the Gate SHA (`cargo xtask pull-pandoc-resources re-add --from ~/src/quarto-pandoc-resources --ref <gate-sha>`; `v0.1.0` does not exist until step 4). The squashed q2 commits need not build individually. Then check, with `DEV=<the history/... snapshot name>`, `OLD=<OLD-BASE from plan 00>` and `NEW=$(git merge-base <assembled> origin/main)`, that `comm -13 <(git diff --name-only $OLD $NEW | sort) <(git diff --name-only $DEV <assembled> -- . ':!resources/pandoc-resources' | sort)` prints only the two allow-listed files of decision 61, and re-run the replay oracle and `cargo
   xtask verify` (with the WASM leg) on the assembled branch; the repo tip being pushed must equal the SHA of Gates
   2 and 4, or they re-run (decision 61).
3. **Rebases of the assembled branch.** The development branch is not rebased after plan 02; the assembled
   branch follows `main` until the PR merges. A rebase breaks a subtree (verified: files move to the repo root),
   so before each rebase drop the tip subtree merge, rebase, then re-add it; the xtask has a mode that
   re-adds the subtree at the current tip. The subtree merge commit is the one accepted exception to the
   user\'s linear-history preference (ruled 2026-11-24; the julia-engine subtrees are the precedent).
4. **Order of pushes.** The repo first (the user\'s permission, then verify with `git ls-remote`), once the
   public CI is green on `main`, tag `v0.1.0`, wait for the publish job, and check that `git ls-remote origin
   'refs/tags/split/v0.1.0/*'` lists six tags and that the six split ids equal the ones 07a pulled locally (the same
   commits split by the same pinned `git-filter-repo`). Then the final subtree re-add from `v0.1.0`, then check that `git rev-parse HEAD:resources/pandoc-resources` equals the step 2 value and `git -C <repo> rev-parse 'v0.1.0^{tree}'`, then the q2 PR as a merge. Once the PR is open, dispatch the Windows suite on it (`gh workflow run test-suite.yml --ref <branch> -f runners='["windows-latest"]'`) and record the result (decision 68). Nothing goes to
   quarto-cli. Between the epic\'s close and the q2 PR, the reachability-gap fixes continue on the same branch
   (decision 49), each with its declared output diff; where they sit relative to the final squash is settled when
   the epic closes.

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
  (175 used), `crossref` (107) and `quarto-init` (at most 50), and the other five have 188 to 200 spare (round 4). q2\'s patched `main.lua` inlines to more than 200 locals because the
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
  parameter, so those tests need no scrub. Verified: all 18 docx, pptx and typst recordings replay
  byte-equal on this machine (plan 04).
- **q2\'s embedding.** `pandoc_filters/mod.rs` embeds the trees with `include_dir!`; the runtime
  layout needs `filters/` and `pandoc/datadir/` as siblings (`init.lua:257`). Templates are not
  share-tree entries: they are staged per request as `pandoc-tex-template/`,
  `pandoc-beamer-template/` and `pandoc-typst-template/` (`pandoc_target/tex_template.rs:71-117`,
  `pandoc_write.rs:595`). Verified.
- **Pins and lints.** `PANDOC_PIN` is 3.13. Q1 pins 3.10 from v1.11.6 through v1.12.1 and 3.13 from
  v1.12.2, so at Q1\'s head the two agree (verified, `configuration`); the unmodified pandoc-derived
  partials are byte-identical across both (verified against pandoc 3.13 at v1.11.6 and v1.12.3). The
  `vendored-pandoc-filters`, `pandoc-pin-agreement` and `vendored-registry` lints and the README
  sections they read all change (plan 02). `callout.lua` and `theorem.lua` emit `@preview/...`
  imports that must match `resources/typst-packages`.
- **q2\'s drift from Q1:** against v1.11.6, 15 differing files (about 375 lines) and 3 q2-only files
  under `filters/` (verified again 2026-11-20), and a patched `typst-template/definitions.typ` plus a
  q2-only `typst-template/editorial-marks.typ` (plan 08, row 14). Eight patches carry the label of
  quarto-cli PR #14913, which is **closed, not merged**; only #15077 is a real backport (in v1.11.7
  and later, so it disappears at Q1\'s head). See [plan 08](2026-11-19-quarto-pandoc-resources/08-patches-to-extension-points.md).
- **Q1 already uses git subtrees:** `src/resources/extension-subtrees`, driven by `quarto dev-call
  pull-git-subtree` (rows of prefix, remote and branch, doing `git subtree add` or `pull --squash` and
  skipping a row with no new commits), with a rule not to rebase a branch that contains subtree pulls.
  Verified. Its `resourcePath()` is a single-root join, which is why one subtree at a new prefix would
  need Q1 code changes and per-tree subtrees do not.

## The TeX epic\'s interactions

Verified against `feature/tex-output`:

- It adds `latex-template/` (23 files) and `beamer-template/` (22 files), unmodified, with sibling
  manifests and two tests. It changed no Lua and no filter entry.
- Six Lua markers pair with the Rust `tex_fixup` text pass (which has 20 slots in all); the pass
  depends on which entries emit them, not on filter order (table in plan 03).
- The TeX family never receives `crossref-numbering: external`, so the whole crossref group runs
  for latex, pdf and beamer. The external set is docx, pptx, odt, gfm, s5, dzslides, slidy and
  slideous (`params.rs:352-366`); typst and epub also run the group.
- Seven (pdf) and six (beamer) `.latex` partials are copied unchanged from pandoc and must be
  checked against each consumer\'s pandoc version.
- The tex branch\'s `tex_goldens` and the 51-document Q1 LaTeX smoke tier are the existing oracle
  for TeX output; plan 00 refreshes both at Q1\'s head.

## Phases and child plans

In execution order. Plan numbers are stable; the order is not numeric.

- [ ] [00 Absorb Quarto 1\'s head](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) (repo:
  q2) - refresh the vendored copy to Q1\'s head, recapture the baselines, record the pin
- [ ] [01 Repo bootstrap](2026-11-19-quarto-pandoc-resources/01-repo-bootstrap.md) (repo:
  quarto-pandoc-resources) - history, six paths, license and notices, README, CI, split publishing
- [ ] [02 q2 consumes the repo](2026-11-19-quarto-pandoc-resources/02-q2-consumes-repo.md) (repo:
  q2) - subtree, xtask, embedding, filter-host, registry and lints, byte-identical output
- [ ] [04 Replay oracle](2026-11-19-quarto-pandoc-resources/04-replay-oracle.md) (repos: q2,
  quarto-pandoc-resources) - recordings and trace as the identity proof, corpus,
  mutation check
- [ ] [05 Declarative bundles](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) (repo:
  quarto-pandoc-resources) - bundle members as registry entries
- [ ] [03 Registry and profile seam](2026-11-19-quarto-pandoc-resources/03-registry-and-assembly.md)
  (repos: quarto-pandoc-resources, then q2) - registry, profile loader, modes, services, contract
- [ ] [08 Patches to extension points](2026-11-19-quarto-pandoc-resources/08-patches-to-extension-points.md)
  (repos: quarto-pandoc-resources, q2) - each q2 patch moved into a seam
- [ ] [07a Quarto 1 proof of concept](2026-11-19-quarto-pandoc-resources/07-q1-adoption.md) (repo:
  a local quarto-cli branch, never pushed) - the gate before the repo\'s first push
- [ ] **First push and final assembly** (the user\'s permission): push the repo, re-add the subtree at
  the tip, open the q2 PR; then the scheduled pull check (plan 02)
- [ ] [06 Pruning loop](2026-11-19-quarto-pandoc-resources/06-pruning-loop.md) (stub; repos: q2,
  quarto-pandoc-resources; throwaway branch; needs plans 04, 05, 03 and the user\'s Tier 2 rulings)
- Outside the epic: [07b Quarto 1 adoption](2026-11-19-quarto-pandoc-resources/07-q1-adoption.md)
  (the user\'s conversation with Quarto 1\'s maintainers)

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

## Gates before the repo\'s first push

All of these hold, and the user gives permission:

1. Plan 00\'s baseline is recorded and the Q1 pin is frozen.
2. Plans 01 to 05 and 08 are done, each step\'s identity-oracle result is in its plan note, and the
   repo\'s CI is green **in the private staging repo** (ruled 2026-11-24: Actions cannot run on an unpushed
   repo, so the repo is first created private, with the same name, on the user\'s personal GitHub account and
   receives the real history and all workflows; plan 01). `scripts/check-history` passes there too.
3. `CONTRACT.md`, its schema and its lock file exist and the contract tests pass in both CIs.
4. Plan 07a\'s local quarto-cli branch is green: byte-identical subtree adds at a seam-free repo
   commit, then the seams-only diff, luaunit, the bundle build with the 200-local check, and a smoke
   subset that includes html, revealjs, dashboard, JATS and asciidoc samples, with every Q1 output
   difference on the allow-list.
5. The notices and line-ending checks pass, and `cargo xtask verify` (with the WASM leg) is green on
   the development branch.
6. q2\'s staleness alarm exists and has run once (ruled 2026-11-30, decision 39): the scheduled pull check of
   plan 02 warns when q2\'s pinned Q1 commit is too far behind, so the repo\'s own weekly import workflow going
   quiet after 60 days without activity is caught. It lands early on q2\'s `main`, comparing against the frozen base commit until the subtree lands (decisions 60
   and 62); the evidence is one successful run in `gh run list --workflow=<name> --branch main`.
   A quarterly manual `import-from-q1 --dry-run` is on the user\'s calendar, independent of repository activity.

## Spike before the first commit

These checks decide details of plans 03, 05 and 08. Status after the 2026-11-24 review (scratch
prototypes only; nothing landed):

1. **Shim through the explicit-path helper: done for output identity.** A prototype loader plus a stub
   profile that loads the shim by `dofile` replays all 18 docx, pptx and typst recordings byte-identical,
   natively and under pandoc.wasm 3.13. Open: the shim\'s Rust tests (`pandoc_shim.rs`) against the loaded
   shim.
2. **Seam main-chunk locals:** a replica of `buildFilter` gives Q1 v1.12.3\'s main chunk 175 locals (25
   spare) and q2\'s patched `main.lua` 201 names (over the limit). The seam\'s own cost, measured with Q1\'s
   real `buildFilter` in a real `prepare-dist` chunk, leaves 33 spare in `main` (verified in round 4, 2026-11-30).
3. Lazy shortcode-filter refactor neutral for Q1: not run.
4. **Profile loads early enough for mode readers: done** (the first `assign_crossref_numbers()` call comes
   after "profile loaded"; no import-time reader exists). A guard that asserts when a mode is read before
   the loader finishes would make a future import-time reader fail loudly.
5. **Real `main.lua` loading a profile under pandoc.wasm: done with an adjacent file** (the spike\'s
   `dofile` of an assembly file passed 59 of 59 wasm tests, with a negative control; the prototype loader
   ran under wasm too). The listing-based loader (decision 9) was prototyped in round 2 and replayed a recording under pandoc.wasm byte-identical to the native baseline (verified); the real loader does not exist yet.
6. **Replay the recordings against the new share tree: done for the spike\'s assembly** (24 of 24 once
   `post-render-docx-fixups` is in the list, 93 entries); plan 04\'s `--share-dir` option makes this
   repeatable.
7. **Git spike: done for (a), (b) and (c); (d) deferred** (2026-12-01, all verified in scratch repos). One script,
   `qpr-git-harness.sh a|b|c`, approved once, built every repo in the session scratchpad.
   (a) Re-splitting `v0.2.1` with `git-filter-repo` 2.45.0 does more than change ids. A 2.47.0 control re-split
   reproduced the published ids, but 2.45.0\'s beamer split has 4 files instead of 24: it prunes the merge that
   restores the tree after Q1\'s julia-engine squash commit `8e79b8072`. Q1\'s `pull-git-subtree` took both bumped rows
   with exit 0 and no conflict, because it never checks that the last split is an ancestor and a squash pull applies
   only the tree difference. The beamer pull deleted 20 files from the Q1 root, so decision 38\'s guard protects
   content, not only ids; plan 01 adds a tree assertion to the publish job, and plan 07 records the trap.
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
  it. **Candidates accumulate; none is filed unless the user says so** (ruled 2026-12-01). Adoption alone fixes none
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
| EPUB appendix chapters never get `epub:type="appendix"`: `book-numbering.lua:111` reads `file.appendix` (nil) instead of `currentFileMetadataState().appendix` | Reproduced 2026-11-20 with a dev build of Q1 (0 marks; 1 with the one-line fix); same code at `origin/main` `cda410214` | [quarto-cli#15408](https://github.com/quarto-dev/quarto-cli/issues/15408) (filed 2026-11-20) | Open; fix not yet in the repo | Appendix chapters gain `epub:type="appendix"` (intended behavior) | q2 already emits the mark through its row 12 patch; row 12 reverts with a Rust stamp as a stopgap, and after the fix lands in the repo q2 gets the mark from the shared Lua and the stamp goes (plan 08) |

Existing Q1 issues the round-2 search found (not filed by us): quarto-cli#14778 (`tbl-colwidths` round-trips
through `SimpleTable` and drops table attributes; q2 would activate that path if it forwarded the option) and
#15215 (the first of two annotated cells is dropped; open PR #14170 adds Typst code annotations and a new
TypeScript-supplied param, the main risk for the first real import). The author-particle fix is already in
the base commit (#12649, `5f06c8dae`).

Deferred candidates (not filed; they accumulate until the user says otherwise; reviewed 2026-12-01, none worth
filing yet):

| Candidate | Evidence | Affects q2? | Does adoption change it? |
|---|---|---|---|
| A `.proof` Div crashes Q1\'s JATS render: `crossref/theorems.lua:71` indexes `el.attr.identifier` on a node with no `attr` | `::: {.proof}` with one line of text, `--to jats`, exit 1; found in round 4 at `cda410214` (the line read and confirmed); no existing issue in three searches | Probably not; q2 does not render JATS through pandoc (inferred) | No; the fix (a nil check) would be carried in the repo |
| A user-authored `.hidden` Div probably prints its content in typst and docx | Inferred; needs a Q1 repro first | Possibly, since q2 runs the same Lua for typst and docx; the one to repro first | No |
| `coalesce_filters` drops `traverser` for plural `filters=` entries | Read | Only if a plural entry relies on it (not checked) | No; plan 05 hands plural entries through unchanged (decision 26) |
| The `package.path` leak after a failed `require` (`init.lua:286-307`) | Verified, native and pandoc.wasm | No, for the profile lookup | Sidestepped: the explicit-path loader never triggers it; the wrapper still leaks for other requires |
| The LaTeX contents title is forced to English | Inferred; needs a `lang: es` fixture | Probably, since q2 runs the same LaTeX Lua (inferred) | No |

## Verification status

Checked against code on 2026-11-19 and 2026-11-20 (the second by four read-only agents plus the
tex pass; each claim is marked in the child notes): the spike branch contents, the 92-entry list
and its duplicate name, the `error` override, the subfloat deferral and its consumers, the
never-set gate parameters, the patch inventory and the closed status of PR #14913, the Q1
packaging and consumer docs, the license headers, `share_tree_version` coverage, the local-variable
margin, `dofile` under packaging, the six marker pairs, and about 38 of 92 survey rows.

**Added by the 2026-11-20 cross-cutting review and the design session that followed** (two read-only
agents, plus my own re-checks): Q1\'s pandoc pin by tag, the q2-only Typst partial, the arity table, the
missing `git-filter-repo`, the shallow quarto-cli clone, the `quarto_profile` name collision, the
`main.lua` line numbers, the row 11 outputs, the epub appendix repro and one-line fix in a real Q1
build, the `package.path` shadowing and leak, the explicit-path probe under pandoc.wasm and natively,
the subtree strip-and-replay and per-tree split-and-pull experiments in scratch repos, and the
conditional-partial behavior in pandoc 3.13. Agent claims that I did not re-run: the base-tag
`merge-file` results, the `buildFilter` replica, the 24-recording replay, the census counts, the
`pdftotext` equality in row 11 and the rebase-breaks-subtree experiment (I confirmed the subtree
strip-and-replay separately).

**Added by the 2026-11-24 review** (four read-only agents in scratch copies; I re-ran the `tbl-cap`
fixture, the plural-entry count and the tag-name collision myself): the 93-entry list and the spike\'s output
identity on 24 recordings; epub identity under `quarto-output-extract compare`; recapture reproduces
outputs but not inputs (85 files change); the Q1 smoke recipe at Q1\'s head (typst and docx); the
explicit-path loader prototype natively and under pandoc.wasm; the 12-of-93 leave-one-out result and the
15-minute full loop; the seven plural entries; per-tree subtree add and pull from tags at the real prefixes
(a port of the tool\'s git calls); the `split/<release>/<tree>` ref constraint; the pandoc-derived scope of
the TeX and Typst partials. Agent claims I did not re-run: the leave-one-out and fixture sweeps, the
471-commit `#N` count, the prototype loader runs, the recapture in a scratch copy, the license
line-match counts and the survey spot-check.

**Added by the round-4 review (2026-11-30 to 12-01)** (two agents in scratch copies; I re-checked that the recordings
store no stderr, that docx books fail with Q-5-33 on `main`, that the two parity wasm tests read the live tree, that
the round-3 default list lacks `pre-citation-title` and `finalize-section-ids`, that `prepare-dist` inlines eight
filters, that `theorems.lua:71` reads `el.attr.identifier` unguarded, and the import script\'s dry-run return order):
plan 02\'s move in a scratch copy (110 of 110 targeted `quarto-core` tests, `cargo xtask lint` green, 24 of 24
identity replays); loader failures mapping to Q-20-3; the reachability twins on `main` 0.48.0; an epub book recording
showing the double anchoring; the census counts (75 ran, 18 changed); 07a\'s whole shape at Q1\'s head with the
round-3 seam (58 of 59 differential comparisons and 99 of 103 smoke outputs identical, the rest allow-listed or
nondeterministic), a real `prepare-dist`, `quarto check` and `validate-bundle` with the seam (33 spare locals), the
negative control and the files-added variant; `check-history` against 31 mutations; split ids under three
`git-filter-repo` versions; a first-push rehearsal against a local bare remote; and the import replay with its
silent mis-merge. Agent claims I did not re-run: the render and differential counts, the mutation results, the
split-id differences, the twin results and the build timings.

**Not verified:** the remaining survey rows (the review spot-checked all 28 decision rows and 14 sampled
rows: 5 of 28 wrong or stale); the shim\'s Rust tests against a loaded shim; the lazy shortcode filter; that the Julia-engine tests fail on the reference machine;
the Windows checkouts of subtree content (round 4 simulated autocrlf on macOS only; decision 68 runs the Windows suite on the q2 PR); the wasm gate of plan 03 (plan 03\'s gates item runs it); and a recapture on a second machine (decision 68: a Linux recapture in plan 04).
