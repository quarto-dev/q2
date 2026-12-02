---
title: 'Epic: Shared pandoc resources repo for Quarto 1 and Quarto 2'
date: 2026-11-19
date-modified: 2026-12-01
description: 'Moves the Quarto 1 Lua filters, the pandoc data directory, and the Typst, LaTeX and Beamer template partials into quarto-dev/quarto-pandoc-resources, consumed by q2 as one subtree and by Quarto 1 as per-tree subtrees (proved locally), through a host profile that q2 owns.'
status: draft  # Split into twenty child plans on 2026-12-01 (decision 77) so every dependency is on a complete plan; decisions 69-77 ruled 2026-12-01 (fourth implementability review). Open: the per-filter (Tier 2) and interference rulings and the items listed under "Decisions deliberately not made".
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
chain, neutralizing pieces with gate parameters and patches (fourteen rows in plans 08a to 08c; thirteen once the head refresh drops row 13). The goal:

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
  (tip `1369cebe7`, rebased onto `main` at `d8995f7ee`) is 16 commits ahead of `origin/main`, and `main`
  has one commit it lacks (#1450). This branch was rebased onto that tip on 2026-12-01 (rebase review). The
  TeX epic\'s own done and open list lives in `claude-notes/plans/2026-11-30-tinytex-plans-run-order.md`;
  read it there. The TeX epic does touch `resources/pandoc-filters` (it adds the `latex-template` and
  `beamer-template` trees and their `.sha256` manifests), `crates/quarto-core/src/pandoc_filters` (two new
  `include_dir!` roots and `tex_params.rs`), the lints (`tinytex-pin-agreement`, `unledgered-skip`) and
  `vendored.toml` (the `pandoc-filters` entry and a `tex-fixup-source` entry); the plans below already account
  for those. The overlap with the files this epic changes is `pandoc_request/formats.rs` (recheck its
  size when it matters) and `pandoc_request_exports.rs`. Plan 00 starts only after the TeX epic is on `main` and this branch is
  rebased onto it once.
- **Trace foundation (merged to `main`, and in this branch since the 2026-12-01 rebase):** PR
  [#1271](https://github.com/quarto-dev/q2/pull/1271) records the exact pandoc invocation (AST,
  decoded filter params, argv, job id) in the pipeline trace. It merged as `0ac753bd8` on 2026-11-19;
  `0ac753bd8` is an ancestor of this branch (verified 2026-12-01).
- **Spike (throwaway):** branch `spike/filter-registry` (local only, worktree
  `.worktrees/spike-filter-registry`), commit `58f53899e`, proves that a registry plus an assembly
  list reproduces Q1\'s list: list identity only (92 names, same table identities), not output
  identity. It has no tests.
- **Survey research:** under `claude-notes/research/2026-10-05-q1-lua-filter-survey*`; model output,
  about 41 percent spot-checked ([status](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md)).

## Branch and worktree state

| Thing | Where |
|---|---|
| Integration branch for this epic | `feature/quarto-pandoc-resources`, worktree `.worktrees/workspace-1`, rebased onto `feature/tex-output` (tip `1369cebe7`, 2026-12-01); it is the **development branch**; it is rebased onto `main` once before plan 00 (#1271 is already in the tree) and never after plan 02 adds the subtree; the assembled final branch is the one that follows `main` (Landing 3) |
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
    push (the user\'s permission), then the q2 final assembly. 06 pruning starts after plan 10 and does not gate the push. A **null-seam rehearsal of 07a runs right after plan 01a** (plan 01c closes after it, decision 69; plan 07, "07a-0"; ruled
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
    steps (plan 05); authors normalized twice is kept, as in Quarto 1 (decision 100). Para image handler: kept, side `lua`, with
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
    GitHub account (Gate 2; plan 01). The public push sends the rehearsed local branch\'s commits (decision 71); the README\'s filter-repo command reproduces only the seeded part.
33. **Refs, cadence, import and sunset.** Split tags are `split/<release>/<tree>`; releases are
    `vMAJOR.MINOR.PATCH`, cut when content changes; the import is a hybrid (weekly dry-run with one rolling
    issue, a PR monthly or on demand); the review date for "Q1-safe" is 2027-06-30, or six months after the first public
    push if that is later (decision 11; plans 01, 02, 07).
34. **A null-seam rehearsal of 07a runs right after plan 01a** (plan 07, "07a-0"), and 07a\'s smoke subset adds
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
40. **The Q1 differential runs at the end of each of plans 05, 03b and 08c**, not only at 07a, widened to revealjs,
    JATS and one extension; the harness is the one 07a-0 builds. Ruling 78 (2026-12-01): the "08" differential is plan 08c's, and 08c starts after 08b. Plans 05, 03b, 08c, 07a0.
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
    marks its entries as profile-made, accepts only the `shim` segment (decision 64),
    and rejects a `members` bundle (a profile may drop members, never define bundles). The registry is sealed after
    `register`, and the standalone pipeline materializer (`quarto_ast_pipeline()`) uses the same validation.
    `materialize()` keeps the `filter` fallback only for profile-made entries. Why: in the prototype, `add_entry`
    sees only a segment name and `register` gets the live registry, so a profile could append to `pre` or edit
    `registry.specs`. Rejected: letting profiles add entries to default segments. Plans 03, 05.
57. **A release publishes its split tags only from a green commit on `main`** (ruled 2026-12-01). On a tag event the
    publish job first checks `git merge-base --is-ancestor $GITHUB_SHA origin/main`, and it `needs` the CI workflow
    (called through `workflow_call`) to pass on that commit, because the tags it pushes never move. Each release is recorded as a GitHub Release carrying a schema-versioned `manifest.json` asset (decision 72; the release commit, and per tree the split commit id and tree id; plan 01b); the notes are a rendering of it. Bumping the
    `git-filter-repo` pin is a deliberate MAJOR event under a written rule in `RELEASING.md`, since it can change the
    ids the re-split guard compares (decision 38). Rejected: the ancestry check alone. Plan 01.
58. **The user opens each import PR locally** (ruled 2026-12-01). A PR created with `GITHUB_TOKEN` triggers no
    `pull_request` workflows, so the identity check and check-history\'s import mode would never run on it, and a
    conflict needs a person anyway. The weekly workflow only dry-runs; the user runs `import-from-q1` and pushes
    `import/<sha>` with their own credentials, and a new import PR closes any older open one. Rejected: a workflow
    with an app token. Plan 01.
59. **The repo ships a Q1-side subtree check** (ruled 2026-12-01). `scripts/verify-q1-subtrees` reads a release\'s
    `manifest.json` asset (decision 72) and, in a Q1 checkout, checks that each prefix\'s tree id
    (`git rev-parse HEAD:<prefix>`) equals the manifest\'s tree id, that all six rows come from one release, and that
    each recorded split descends from the previous one (refusing a rollback the pull tool would skip silently).
    `CONTRACT.md` gets a short Q1 pull runbook: merge commits only, never rebase, all six rows from one tag, a
    rollback by hand. Why: every trap in plan 07 was prose, and 07b is outside the epic. Rejected: leaving it to 07b.
    Plans 01, 07.
60. **q2\'s staleness alarm lands early on q2\'s `main`** (ruled 2026-12-01; amends Gate 6). It is its own small PR,
    reading `QUARTO_CLI_PIN` (`crates/quarto-core/src/pandoc_filters/mod.rs:32`; superseded by decision 62 until the subtree lands) until the subtree lands and then
    `PINS.toml`, because a scheduled workflow runs only from the default branch and `PINS.toml` reaches q2\'s `main` only with the first push. Gate 6\'s evidence is one successful run in `gh run list
    --workflow=pandoc-resources-pull-check.yml --branch main (the name is fixed in plan 02b)`. Rejected: relaxing Gate 6 to "wired". Plan 02. Decision 62 changes what it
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
    `scripts/ci/q1-params-<format>.b64`. The identity job is written in plan 01c and runs once 07a-0 (plan 07a0) has committed the blobs, before Gate 2 (amended by decision 69). Rejected: keeping it in plan 00 with the recipe spelled out. Plans 00, 01c, 07a0.
68. **Windows and second-machine checks** (amends "Not verified"). Windows is now in CI on `main` as a manual
    `workflow_dispatch` of `test-suite.yml` with `runners` set to `["windows-latest"]`, so the subtree-checkout check
    runs on the q2 PR: after it opens, dispatch it on the assembled branch and record the result (Landing step 4; it
    follows the first push, so it cannot gate that push). The recordings recapture is repeated on a Linux runner after
    plan 00 through the new `--out-dir` option, and it requires zero diff for the 18 strict files plus normalized
    epub (plan 04). Rejected: accepting either as a residual risk. Plans 02, 04.

Rulings of 2026-12-01 (fourth implementability review: the mid-epic executor\'s and the Q1 maintainer and release
engineer\'s views; the user ruled on each, and ruling 77 follows the user\'s request to split the plans):

69. **07a-0 commits the four Q1 params blobs and `scripts/q1-differential` to the repo\'s `main`; the identity job
    closes after it** (amends decision 67). Plan 01 listed the identity job and Gate 2 as needing blobs that 07a-0
    produces, while 07a-0 "runs right after plan 01" and handed the blobs back to plan 01, so neither could finish
    first. Now 07a-0 (plan 07a0) commits both, and plan 01c wires the identity job red until they land. Gate 2 needs
    plan 01c. Rejected: stub blobs in plan 01 (Gate 2 would prove less), and moving the identity job into 07a-0
    (Gate 2 would lose the check). Plans 01c, 07a0.
70. **The repo carries a recapture script and a guard against a stale blob.** `scripts/capture-q1-params <format>
    --q1-root` builds the fake root from a full `git archive` of the pin, captures, scrubs path-valued keys and
    verifies; it vendors the 91-line capture wrapper that q2 keeps as `scripts/pandoc-capture.sh`. The weekly dry run
    fails when the Lua\'s `param()` key set minus the blob\'s key set is non-empty and the key is not in an explicit
    allowlist. Why: the import report\'s key diff names the `param()` reads but cannot tell whether the blob carries
    the value, and both sides of the identity check read the same blob, so a gated entry passed silently (Q1 PR 14170
    adds a TS-supplied param, which is this case). Rejected: the guard alone with the recipe left in prose, and
    neither. Plans 07a0 (script), 01c (guard).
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
    Plans 01b, 07a1, 10.
73. **Row 12\'s epub appendix stamp is a post-merge epub-only pass** (amends plan 08\'s row 12 design).
    `fn stamp_epub_appendix(&mut Pandoc)` is called from `single_file_render.rs:454` when the target is epub;
    `merge_book_chapters` (`merge.rs:345`) and its callers keep their signature. Rejected: an `epub` parameter on
    `merge_book_chapters`, which changes three callers and sets a precedent for passing a format flag into the merge.
    Plan 08c.
74. **The ledger derives the `excluded` status; "latest corpus" is file order** (amends plan 03\'s generator item).
    `dropped` iff `side == rust`, else `inert`; `pending` iff `verdict == excluded-pending` (amended by decision 124: an `excluded-pending` row stays in the list and emits no table row). The latest corpus is the
    `corpus_id` of the last real row in file order (the ledger is append-only and the generator takes the last row per
    name); a name whose last row is from an older corpus fails classification until it is re-judged. Plan 03b carries
    the ledger schema table. Rejected: an explicit `status` column that can disagree with `side` and `verdict`.
    Plans 03b, 06a, 06b.
75. **A whole-bundle removal is one parent row with `members_removed`.** Plan 05 forbids naming a bundle by its parent
    in an assembly, so a whole-bundle removal excludes each member, but leave-one-out proves only single-member
    removals. The parent row is verified by the combined run (06 stage 6), and `gen-excluded` expands it to member
    rows. Rejected: per-member rows with a "joint-verified" note, which nothing mechanical enforces. Plans 03b, 06b.
76. **`removed` needs a run on a reachable fixture** (amends plan 06\'s evidence rule). `removed` requires census
    `ran = true` and the gate true on at least one q2-reachable fixture of every format the profile still serves, or
    the gate key proved absent by the `inert` test; TeX-family names run the TeX tier in the per-entry run or are
    pinned by the pin class. The `inert` test builds the blob from a fixture that uses the feature; `excluded-pending` (no table row after decision 124) needs a
    ledger row that names a fixture on which the entry runs; `dropped` needs a named Rust test or transform path plus a fixture showing that
    the Lua output equals Rust\'s, recorded in `evidence`; `reach` means "the entry ran in a trace on a q2-reachable
    fixture". Rejected: relying on the combined gate alone, which cannot say which entry broke. Plans 06a, 06b, 03b.
77. **The nine child plans become twenty, so that every dependency is on a complete plan.** Plans 01, 02, 03, 04, 06,
    07 and 08 split; 05 and 00 stay; plans 09 (gates and first push) and 10 (final assembly) hold what was the epic\'s
    "Gates" and "Landing". Old plan numbers stay as prefixes; the mapping table below gives old to new. Plans all.

### Rulings of 2026-12-01 (fifth review)

The fifth implementability review (four reviewers, 60 findings) found these points that change the graph, a gate or a plan\'s scope. Ruled by the user on 2026-12-01.

78. **Plan 08c starts after 08b, and the "end of 08" differential is 08c\'s** (amends decision 40). 08a and 08b carry no
    differential, and 08c started after 03b only, so it could end before the Lua seams landed. Rejected: a differential
    in 08b as well. Plans 08b, 08c.
79. **The permission list gains rows 0, 2b and 3a** (amends decisions 60 and 71). Row 0: the staleness-alarm PR on q2
    `main`, its merge and one workflow dispatch (Gate 6 needs them before the first push). Row 2b: the staging
    repo\'s administration (a throwaway tag pushed and deleted, the ruleset and settings, workflow dispatches).
    Row 3a: the push of the `q1/base` tag to the public repo, before `main`, because the public CI runs `scripts/check-history`
    against it. Permissions 1 and 2 are given when the staging work begins (plan 01a), and their evidence is recorded in
    `09-evidence/`. The public repository already exists and is empty; the epic does not create it. Plans 09, 02b, 01a, 01b.
80. **`RELEASING.md` carries the ruleset and settings payload** (resolves the circular reference between plans 01b and 09).
    The tag ruleset (target tag; `refs/tags/v*`, `refs/tags/split/**` and `refs/tags/q1/**`; rules `update` and `deletion`; the repo-admin
    bypass), the settings call, the aggregate required-check name and a read-back by ruleset id (decision 155) live there, and the
    same payload is applied to the staging repo first (permission 2b). Plans 01b, 09.
81. **The repo identity job is written wholly in plan 01c** (amends decision 69\'s split of the job). Plan 05 owns the registry,
    the `QUARTO_HOST_DUMP` hook and a luaunit test of the hook; it does not edit `identity.sh` or the CI job. Plan 01c is
    red with "no loader" if it lands before 05 and 03a, and green after. Plans 01c, 05, 03a.
82. **How a repo commit reaches q2.** Plans 05 and 03a replay with `--share-dir <the repo\'s staged tree>` and make no q2
    commit. Plans 03b, 08a, 08b and 08c pull the subtree (`cargo xtask pull-pandoc-resources pull --from <clone> --ref <carry tip>`; decisions 128 and 141)
    and regenerate `pandoc-request.golden.json` in that q2 commit. Plans 02a, 04a, 05, 08a.
83. **The golden file moves in a fixed order.** 03b, then 08a, then 08b, then 08c, each regenerating the golden last, after
    its final Lua change, in its own commit. 08a therefore starts after 03b. Plan 09 records Gate 5\'s SHAs after 08c.
    Plans 03b, 08a, 08b, 08c, 09.
84. **No repo commit is pulled into q2 before plan 04b is done** (protects decision 61\'s baseline id). Plan 05 uses
    `--share-dir` (decision 82) and plan 03b starts after 04b. Plans 04b, 05.
85. **Prototype inputs are committed first.** Plan 00\'s first items copy the spike and round 3 and 4 prototypes and the
    eleven reachability-twin fixtures into `claude-notes/plans/2026-11-19-quarto-pandoc-resources/prototypes/`, with fixtures stored as `<name>.qmd.txt`
    so the strict notes render does not treat them as notes, and create `09-evidence/`. Plans 00, 01b, 01c, 03a, 04b, 05.
86. **A row that becomes excluded must carry `gate`, `owner` and `revisit`** (amends decision 74). `gen-excluded` fails with the
    entry name when one is missing. An entry with no known gate stays in the list until someone finds the gate or writes
    the Rust replacement and marks `side = rust`. Plan 03b.
87. **A `members_removed` expansion overrides older rows** (amends decision 75). The expansion runs after the per-name pass
    and replaces any older row for a listed member, bootstrap `kept` rows included. A member row from the same or a later
    real corpus than the parent row is an error, and so is a listed member that is `required` (decision 48). Plan 03b.
88. **The generated `excluded` table is a sibling file.** `gen-excluded` writes it to `crates/quarto-core/filter-host/filters/modules/quarto-host-excluded.lua`, next to the profile (the ledger stays one level up, outside the embed root); the profile loads it through the loader\'s explicit-path helper, and `--check` compares
    bytes after CRLF normalization. The file name is fixed in plan 03b\'s first commit. Plans 03a, 03b.
89. **Staleness applies only to rows that would exclude a name** (clarifies decision 74). A stale `kept` row leaves the name in
    the list and passes; with no real row yet, every name reads as `kept` and the table is empty. Plan 03b.
90. **Row 14\'s fallback is pre-approved, and the byte check runs first** (amends plan 08c\'s conditional). If q2\'s Typst
    bytes differ with the glued guard, put a newline inside the `$if$` body. Q1 stays identical because the body is emitted
    only when the variable is set. The comparison with pandoc 3.13 is the first item of row 14. Plan 08c.
91. **Q2-side gates and reports are explicit.** Plans 02a, 02b and 03b run `cargo xtask lint`, `cargo nextest run -p xtask`
    and the Windows cross-check; 02a also requires the WASM leg of `cargo xtask verify`; 02a and 03b record an end-to-end
    `q2 render` (docx and typst) with the invocation and an inspected snippet; every plan that regenerates a golden
    or adds recordings reports the count and one line per change; every plan that changes embedded bytes names the rebuild chain.
    `crates/quarto-core/build.rs` watches every embedded root, so `include_dir!` re-embeds a file added inside one (decision 98). Plans 02a, 02b, 03b, 04b, 08b, 08c.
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

### Rulings of 2026-12-01 (sixth review: runtime, platform, user-facing, trust)

The user ruled on each; the implementation-detail fixes of the same review (embed root and generated file name, dump hook and
environment, failure message texts, `.gitattributes` lines, CI token split) are in the plans and amend decision 88\'s file location.

95. **q2 has a downgrade path, never a revert.** `cargo xtask pull-pandoc-resources pull --ref <older v* tag>` is allowed to go
    backwards, prints `downgrade`, and rewrites the manifest, the pins file and the `vendored.toml` version; a `git revert` of a
    subtree merge is forbidden (it leaves the `git-subtree-split` trailers behind). q2\'s equivalent of the repo\'s no-delete tag policy:
    pull only `v*` tags, and withdraw a bad release by publishing a higher tag whose notes say not to pull it. Plans 02a, 01b.
96. **A pull is checked against the release, and a human reads it first.** `pull` and the pull-check must compare the tag\'s tree id
    with `manifest.json` (amends plan 02a\'s "may") and accept only `v*` tags at or after v0.1.0 (decision 115). The runbook says to read the diff
    before running any test and states the trust level (repo Lua is as trusted as the q2 binary). No Lua-pattern scanner and no
    CODEOWNERS file are added; both stay open for the user. Plans 02a, 02b.
97. **Contract skew is loud.** The loader rejects unknown profile keys and unknown `excluded` fields, naming the key; the schema
    carries the `param()` table, checked against the lock file; q2 keeps an `unsupplied_params` list and a test that every
    non-excluded filter\'s param is supplied or listed. `api_version` still bumps only for breaking changes. Plans 03a, 03b.
98. **A build script replaces the touch** (amends decision 91). `crates/quarto-core/build.rs` calls `watch_dir` on every
    `include_dir!` root. Plans 02a, 03b.
99. **Plan 10 records a docs decision.** Each user-visible change gets a usage-level docs line or `no docs change, because ...`. Plan 10.

Rulings of 2026-12-01 (rebase review of `main` and `feature/tex-output`; the user ruled):

100. **Authors are normalized twice, as in Quarto 1: the Rust pass stays and the Lua author step stays.** `main` now
    rewrites object-form `author` entries to plain names before pandoc runs and keeps the raw entries in `authors`
    (`pandoc_filters/author_names.rs`, GH #1316; the same split as Quarto 1\'s `pandoc.ts`). `authors.lua`
    (`modules/authors.lua`, `processAuthorMeta`) reads `authors` and writes its normalized structure back to
    `authors`, so the plain `author` survives for pandoc\'s writers. The Lua step also builds affiliations (ids,
    merge with the `affiliations` and `institute` keys, undefined-reference failure), numbering, `by-author`,
    `by-affiliation`, `funding`, title-block labels and the `biblio-config` default, none of which the Rust pass
    does. So the pandoc leg keeps the Lua author step; plan 05 does not split it out and plan 06b does not
    test dropping it. The decision settles the "authors-twice" question in decision 30 and in plans 05 and 06a.

Rulings of 2026-12-01 (seventh review; the user ruled):

101. **Identity mode compares stderr on every recording and fails on unrecorded output.** After normalization the driver
    fails when the replay wrote stderr and the recording has no `stderr.txt`, or when the two differ. A mutation test
    (a warning added to a scratch `main.lua`) must fail all 24 recordings; today it passes all 18 strict replays. Plan 04a.
102. **The `post-render-docx-fixups` mutation is a done-condition of plan 04b.** Disabling the `Image` handler\'s
    `image.caption` line must fail the identity driver, which needs the `alt=` docx fixture. A green identity run before
    that fixture exists does not count. Plan 04b.
103. **Permission rows 0 to 2b are given in the plans that produce them; plan 09 records them.** Row 0 in plan 02b,
    row 1 in 01a, row 2 in 01b, 07a-0 and 01c, row 2b in 01b. Rows 3a to 5 are asked for in plan 09. Plan 09.
104. **Plan 02b merges to `main` before plan 02a starts.** The two plans edit `pandoc_pin.rs`, `AGENTS.md` and the xtask
    registration; 02b owns the first edit and 02a rebases onto it. The graph changes: 02a starts after 00, 01a and 02b;
    02b blocks 02a and 09. The epic table, the lanes paragraph and both plan headers say so.
105. **Plan 01a creates a `CONTRACT.md` stub.** Plan 01b adds the release runbook section and plan 03a fills in the contract,
    so the README link resolves from the first commit.
106. **The contract carries the construction order.** `CONTRACT.md` and `profile_contract.lua` (`construction_order`) state
    it beside the assembly order, and a luaunit test generates it from Q1\'s own `main.lua` and fails on a difference. Plans 03a and 05.
107. **The marker-pair count is a repo test.** Every file Q1 inlines carries exactly one `-- [import]` / `-- [/import]` pair,
    and no seam text contains either marker; plan 07a-1 repeats the count in Q1. Plan 03a.
108. **Plan 07a-1 checks that new luaunit files run in Q1.** Every file under `tests/unit-lua/` is in `LUA_TESTS` or has its
    own `.test.ts`, (the `tests/timing-for-ci.txt` clause is withdrawn by decision 146). Plan 07a-1.
109. **The corpus manifest test has a per-format floor.** Each format has at least as many recordings as plan 04b built for it, so an
    accidentally smaller corpus fails instead of changing `corpus_id` silently. Plan 04b.

Rulings of 2026-12-01 (eighth review; the user said to use the reviewer\'s recommendations):

110. **The luaunit check matches `*.test.lua` only.** `tests/unit-lua/luaunit.lua` is the library, not a test, and is not flagged;
    every `*.test.lua` is in `LUA_TESTS` or has its own `.test.ts`, and a new `.test.ts` wrapper needs nothing in `tests/timing-for-ci.txt` (refines decision 108; the timing clause is withdrawn by decision 146). Plan 07a-1.
111. **The marker-pair test derives the inlined set.** It reads the files `buildFilter` inlines and does not list them; today
    those are `main.lua`, `quarto-init.lua`, `crossref.lua` and `normalize/normalize.lua`, each with one pair, and `qmd-reader.lua`
    has none (refines decision 107). Plan 03a.
112. **Plan 01c pushes to staging under permission row 2.** Its staging run says so, as plan 07a-0 already does (decision 103). Plan 01c.
113. **`CONTRACT.md` gets a Contributing section** with recipes for a new filter entry, a new `param()` key and a new format, each
    ending in a named command and the test that fails if the step is skipped. Plan 03a.
114. **Rows 7 and 9 are outside decision 99.** Current q2 already carries both patches, so they change nothing against it. Plan 10.
115. **The pull rule accepts `v*` tags at or after v0.1.0**, so a downgrade may name v0.1.0 itself (refines decision 96). Plan 02a.
116. **A recapture is reviewed.** The runbook requires reading every changed `reference/` file and `pandoc-input.json` diff, with the
    capture `date` churn filtered out, and tracing each remaining change to a line of `git log <old>..<new>`; otherwise the replay
    oracle compares a tree with its own output. Plan 02a.
117. **Plan 07a-0 rehearses the Q1 revert** in the scratch Q1 and records the procedure, and plan 01b\'s Q1 pull runbook states it
    instead of "a rollback by hand". Plans 07a-0 and 01b.
118. **The `required` set stays in the shared repo\'s registry module**, not in a profile, the ledger or the entry tables; q2\'s profile
    cannot add or remove a name (as plan 03a states; decisions 25 and 48). Plan 03a.
119. **The excluded table is the sibling file `modules/quarto-host-excluded.lua`** that plan 03b generates beside the profile
    (decision 88); plan 03a and `CONTRACT.md` name it. Plans 03a and 03b.
120. **Plan 02b\'s workflow file is byte-identical to the development branch\'s copy only when the alarm PR lands.** Afterward the file
    changes on one side until the final PR carries the other side\'s edits; a `main`-side edit conflicts with it. Plans 02a and 02b.
121. **Plan 01a\'s `CONTRACT.md` stub settles the README link** (decision 105); the 01a README item already says so. Plan 01a.

Rulings of 2026-12-01 (ninth review; the user said to use the reviewer\'s recommendations):

122. **`pull` and `re-add` have two source policies.** (Refined by decisions 140 and 151.) With `--from <local path>` they accept any commit of that clone and skip the
    manifest check (the development pulls of decision 82); with a remote `--from`, or once the repo is public, only a `v*` tag
    at or after v0.1.0 whose tree matches the manifest (decisions 96 and 115). `re-add` takes `--from` and `--ref`. Plans 02a and 10.
123. **The Q1 revert rehearsal (decision 117) uses local manifests.** Plan 07a-0 builds two with `scripts/make-manifest` and passes
    them to `scripts/verify-q1-subtrees` by path; the rehearsal item waits for plan 01b\'s two script items, and plan 01b\'s
    runbook item waits for the rehearsal result. The order is between items, so the plan graph does not change. Plans 07a-0 and 01b.
124. **An `excluded-pending` row stays in the list and has no table row** (amends decision 74 and the `pending` clause of decision
    76). The table\'s statuses are `inert` and `dropped`. The expected-failure golden is dropped; the ledger row names a fixture
    on which the entry runs, so the Tier 2 ruling can read it. This keeps decision 45 (the Lua stays) and removes the clash
    between the table and plan 06b. Plans 03a, 03b and 06b.
125. **`gate` is required only on rows that derive `inert`.** A `dropped` row needs `owner` and `revisit`; the Rust twin is its
    condition (refines decision 86). Plan 03b.
126. **The census writes `census.jsonl`; the loop driver writes `reach`.** The file holds `{entry, fixture, format, ran,
    changed_ast, changed_output}`; a member gets a per-member `ran` from a probe in the bundle\'s combine. The driver joins it with
    plan 04b\'s fixture `class` (`q2-reachable` or `synthetic`) to derive `reach` (`q2`, `synthetic`, `none`) per entry. A fixture has
    a `class` and an entry has a `reach`. Plan 04b names the recording-set manifest `recordings/corpus-manifest.json`. Plans 04b, 06a, 06b.
127. **`manifest.json` gains `root_tree`**, the tree id of the release commit, and q2\'s `pull` compares it with `<tag>^{tree}`
    (refines decision 96). Plans 01b and 02a.
128. **Each seam row lands on `main`, then the carry is rebased** with the row dropped, the identity oracle runs on the carry tip, and
    q2 pulls with `--ref <carry tip>` (decision 93). Plans 08a, 08b and 08c carry the step in their per-row gate item.
129. **`scripts/q1-differential` takes `--q1-patch <name>`.** The first patch is `format-typst-partials`, row 14\'s one-line
    `format-typst.ts` addition; plan 08c\'s run uses it, and plan 07a-1 step 7 reuses it. Plans 07a-0, 07a-1 and 08c.
130. **The differential allow-list takes only row 11.** The `editorial-marks` entry is not needed (the glued guard gives identical
    Typst output) and quarto-cli#15408 (stage 2 of row 12) is outside this epic. Plans 07a-0 and 07a-1.
131. **A nonzero Linux recapture diff makes the Linux capture the baseline** and reopens plan 00; the user decides. Plan 04a.
132. **The pre-push check runs gitleaks at the Gate 2 SHA**, and a push-protection rejection stops the push until the user chooses
    bypass or rewrite. The first public push is row 3a (`q1/base`), not row 3. Plan 09.
133. **Checkpoints and gates in the seam rows.** Plans 08a, 08b and 08c write each row\'s repo `main` SHA and q2 SHA beside its tick, so
    a stopped session names its last green commit. Plan 08b splits into two sessions (rows 5 and 1 to 3, then rows 7 and 9) and runs the
    WASM gate on every row that changes embedded Lua. Plans 08a, 08b and 08c.
134. **The lock file holds `{api_version, schema_sha256}`**, with the param table and the required set inside the hashed schema; the
    param table is generated by a scan that resolves `k*` constant reads, so it reaches 75 keys, not the 68 a literal grep finds.
    Plan 03a.
135. **Plan 04b\'s cached smoke set is a breadth check only**: outside `corpus_id`, never cited as ledger evidence. Plan 06b\'s corpus
    is the six-format committed set (docx, epub, pptx, typst, gfm, odt). Plan 04b also lists plan 06a in `Blocks`. Plans 04b and 06b.
136. **Process gaps in plans 01b, 02a, 02b and 03a.** The 02b alarm PR is a cherry-pick on a topic branch off `main`, and its "After
    the first push" items wait for the final q2 PR. Before v0.1.0 the registry version is the pulled commit SHA. The pull-day
    runbook says to update the two pin constants and re-check the arity rows when the Q1 commit moves. The aggregate required check
    ignores expected-red jobs. Plan 03a pushes to staging and records the run that turns the identity and Windows jobs green.
137. **Plan 07a-0 and 07a-1 housekeeping.** The dumper item precedes the blobs; `scripts/pandoc-capture.sh` and the dumper join the
    commit and Done-when lists; the scratch Q1 root is named and kept outside the scratchpad directory; the path-leak grep runs on the
    staged diff before the blob commit. `Q1-DIFF.md` is saved as `09-evidence/Q1-DIFF.md`, and 07a-1 verifies against a locally
    built manifest. Plans 07a-0 and 07a-1.

Rulings of 2026-12-02 (tenth review; the user said to use the reviewer\'s recommendations):

138. **The repo is pushed and tagged before the final assembly.** Plan 09 ends with the public repo and `v0.1.0` published; plan 10
    starts after that, and its step 2 re-adds the subtree once, from the `v0.1.0` tag under the release policy. Step 4 keeps only
    the q2 push, the PR and the Windows dispatch. This matches the order in "Landing" (repo, tag, re-add, q2 PR) and removes the
    second re-add. Plans 09 and 10.
139. **`pull-check` has a third source policy.** It takes any ref of the repo (the nightly passes `main`\'s HEAD, which is no `v*` tag and
    has no manifest), skips the manifest check, and writes nothing outside its throwaway branch. Plans 02a and 02b.
140. **The form of `--ref` selects the pull policy** (refines decision 122). A `v*` tag always means the release policy (fetch the
    release\'s `manifest.json`, compare `root_tree`, require v0.1.0 or later); a SHA always means the local policy and needs a local
    `--from`; a SHA with a remote `--from` is refused. Plan 10 step 2 names `re-add --from <repo URL> --ref v0.1.0`. Plan 02a adds
    a source-policy test for each case. Plans 02a and 10.
141. **The carry tip is the base for plans 03a, 03b and 05** (extends decision 128, which covered plans 08a to 08c). Each of them
    rebases `q2-carry` onto the landed `main` with the rows it replaces dropped, runs the replay oracle on the carry tip, and
    records the carry tip; plan 03b pulls the carry tip, not `main`. Plan 05 owns the conflicts that rebase meets (the `main.lua`
    list it replaces and the `resourcerefs.lua` Image handler it splits). Plan 08b lands the crossref module and its callers on
    `main` first, because they exist only in the carry, and its row 9 drops the carry\'s guard commit instead of reverting a repo
    commit. Plans 03a, 03b, 05, 08a, 08b and 08c.
142. **A red differential has a fixed triage.** Fix the seam first; a normalizer is a harness change that needs the user\'s
    approval; a wanted output change is never added to the allow-list by a worker, because widening it is a new ruling (decision
    130). Plan 04a defines the expected-diff list the oracle reads, `expected-diffs.toml`, for fix-class commits. Plans 04a, 07a-0,
    08a and 08c.
143. **A push-protection rejection states the cost of a rewrite before the user chooses.** A rewrite changes every seeded commit id,
    so it invalidates Gates 2 and 4, the staging SHAs, the six split ids, plan 07a-1\'s evidence, the q2 pulls and plan 10; a
    bypass invalidates nothing. Neither is chosen without the user\'s own yes (refines decision 132). Plan 09.
144. **Plan 10 has a "Resuming after a pause" procedure, and the staleness alarm has one trigger.** On resuming, compare
    `origin/main` with the recorded `NEW`; when `main` moved, redo step 3, re-run the `comm -13` check, the oracle and `cargo xtask
    verify`, treat the later rows\' evidence as stale, and ask again for the permission 6 push (a force-push) and the permission 7
    run. Plan 02b\'s alarm warns on six-path lag only; the frozen base\'s commit date is not a trigger, so the alarm does not fire
    while no six-path commit has landed. Plans 02b and 10.
145. **The documents the epic leaves behind stand without the epic.** The release procedure lives only in `RELEASING.md` (the
    `CONTRACT.md` stub links it). Plan 03b writes `dev-docs/filter-host.md` (ledger schema, `gen-excluded`, the classification and
    drift tests, how to add a row); plan 03a writes `scripts/gen-host-lock` and rewrites the three Contributing recipes as a repo
    half and a q2 half, each ending in a command and a failing test; plan 04b\'s recording floor also fails for a format with no
    row. Text that lands in the repo or q2 (documents, doc comments, error messages, test names) cites no decision number and no
    plan file: it states the rule and the next command. Gate 5 greps for the citations. Plans 01a, 01b, 02a, 03a, 03b, 04b and 09.
146. **Smaller gaps.** (a) The ledger has a `fixture` column, required on `excluded-pending` rows and checked against
    `census.jsonl` when that file exists (refines decision 124); plan 03b. (b) Plans 08a and 08c run the WASM gate on every row
    that edits embedded Lua, as plan 08b does (extends decision 133). (c) If the Q1 revert rehearsal leaves neither procedure
    working, the worker stops and asks the user; a Q1 branch reset is the user\'s decision after the rehearsal (decision 117);
    plan 07a-0. (d) The publish job creates the Release when it is absent and otherwise uploads with `gh release upload
    --clobber`, and the organization\'s immutable-releases setting is checked before the first public run; plan 01b. (e) Plan
    07a-1 neither edits nor checks `tests/timing-for-ci.txt`, which Q1\'s `update-test-timing.yml` bot regenerates (amends
    decision 108). (f) Every plan that cites a replay-oracle result records the replayed count, because the oracle skips without pandoc 3.13;
    plan 04a.
147. **Plan 07a-1 builds on the pin, `cda410214`, not on Q1\'s head.** On 2026-12-02 the six subtrees were byte-identical between
    the pin and `07cd4e352`, 29 commits later, and `format-typst.ts` differed only by a `deno_ral` import. Before the 07b PR the
    worker re-runs `prepare-dist`, step 7 and `verify-q1-subtrees` against the head, because Q1\'s TypeScript is moving. Plans
    07a-1 and 07b.

Rulings of 2026-12-02 (eleventh review; the user said to use the reviewer's recommendations):

148. **Plan 05 starts after plan 02a.** Plan 05 rewrites `q2-carry`, and plan 02a's `add` and identity check need the carry as plan 01a
    recorded it. Plan 05's "Starts when done" gains 02a, 02a's "Blocks" gains 05, and the epic table and the lanes paragraph agree.
    Plans 02a and 05.
149. **Each plan that rebases the carry owns the conflicts of its rebase** (extends decision 141, which named plan 05 only).
    Each of plans 03a, 08a, 08b and 08c resolves a conflict by re-expressing the carried patch against the new code, not by
    keeping the old hunk, and records each conflict with its resolution. Plan 05 replaces no carry row; it re-expresses rows
    3, 5, 6 and 9. Affected: plans 03a, 05, 08a, 08b and 08c.
150. **Gate 5 checks that the carry is gone and that the trees agree.** `git diff main q2-carry` in the clone prints nothing, and q2's
    `HEAD:resources/pandoc-resources` equals the repo tip's tree. If either fails, the worker stops and asks before permission row 3.
    Plan 09.
151. **`pull` and `re-add` have no default `--from`, and a release manifest has a stated source** (refines decisions 122 and 140). For a
    `v*` tag the xtask reads `manifest.json` with `gh release download` from the repo `--from` names, or from the registry's upstream
    repo when `--from` is a local clone. The error and downgrade texts that print a `pull` command include `--from <the repo's URL>`.
    Plans 02a and 03a.
152. **Plan 10's `comm -13` check prints an exact set and is backed by a per-file patch comparison.** With `--no-renames`, the check prints
    exactly `dev-docs/pandoc-resources-pins.toml`, plus `resources/vendored.toml` when `main` did not change it. For each file that
    both `main` and the development branch changed, a comparison of the two patches (`-U0`, hunk headers filtered out) must print
    nothing, or only lines that a conflict resolution legitimately alters. A second mutation check covers a dropped edit in such a
    file (verified in a scratch repository). Amends decision 61. Plan 10.
153. **Plan 10 step 3 re-adds with `--from <the repo's URL> --ref <the v* tag of the dropped subtree merge>`** (`v0.1.0` until a later
    pull lands), the same call as step 2 (applies decision 140). Plan 10.
154. **Plan 09's rows have their missing names, commands and stops.** `<owner>`, `<user>`, `<branch>` and `staging` are defined once;
    the row 0 branch is `feature/pandoc-resources-staleness-alarm`; row 1 also pushes `refs/tags/q1/base`; row 5 creates the
    lightweight tag `v0.1.0` and checks its commit against `gate2-runs.json`; row 4 reads back the squash-merge and Issues
    settings; a refused ruleset on the private repo is recorded as a known difference; row 0's evidence compares `headSha` with `main`
    at the moment of the run and has a stop condition. Plan 09 gains a resume note for rows 0 to 5, and plan 10's resume section
    handles a stop before step 2. Plans 09 and 10.
155. **Tag-ruleset patterns carry the `refs/tags/` prefix, and the read-back is by ruleset id** (amends decision 80). The patterns are
    `refs/tags/v*`, `refs/tags/split/**` and `refs/tags/q1/**`; the listing call `gh api .../rulesets` shows no rules, so the
    `jq` of plan 09's ruleset check is the read-back. Plans 01b and 09.
156. **`census.jsonl` has a `member` field and a fixed path** (refines decision 126). Each line is `{entry, member, fixture, format, ran,
    changed_ast, changed_output}`; `member` is null on an entry's line, and `changed_ast` and `changed_output` are null on a member's
    line. The file is `06-evidence/census.jsonl`. Plan 06a.
157. **The differential allow-list has one grammar.** One entry per line: `<fixture-path>`, a tab, `<output-file-or-glob>`, a tab and
    `<reason>`. Plan 07a-0 writes the parser in `scripts/q1-differential` (refines decision 130). Plan 07a-0.
158. **Plan 05 starts after plan 01b.** Plan 05's luaunit tests need plan 01b's runner. Plan 05's "Starts when done" gains 01b, 01b's
    "Blocks" gains 05, and the epic table and the lanes paragraph agree. Plans 01b and 05.
159. **Plan 07a-0's Done-when includes the revert rehearsal and the empty allow-list** (decision 117 stays a promise until the
    rehearsal runs). The rehearsal item waits on plan 01b's `make-manifest` and `verify-q1-subtrees`; plan 01b's `RELEASING.md`
    rollback commands wait on the rehearsal (applies decision 123). Plan 07a-0.
160. **The lock file is `filters/modules/profile_contract.lock`** (JSON, `{api_version, schema_sha256}`). Plans 01b, 03a and 03b.
161. **Plans cite Q1 by symbol where a line number drifts.** A cite names the symbol and gives lines "at the pin" and, where they
    differ, at `07cd4e352`; a line number of the carried tree from before plan 00 is re-derived after plan 00, with the entry's
    `name =` key as the stable reference. Corrected: `update-pandoc.ts` (`[latexOutdir]` at 294 and `[beamerOutdir]` at 305), the
    `format-typst.ts`, `format-pdf.ts` and `filters.ts` cites, and plan 07a-0's claim that `cmd.ts` is byte-identical at the head.
    Plans 01b, 03a, 05, 07a-0, 07a-1, 08b and 08c.
162. **Smaller wording fixes.** Plan 02b passes the branch name `main` and records the SHA it resolved to. Decision 122 now points at
    decisions 140 and 151. Plans 02b and the epic.
163. **Plan 02a drops the carry's shim and probe rows** (settles the owner left open in decision 141). Plan 02a is the first plan
    to put q2's copies in `filter-host`, and its collision test rejects a file present in both places, so 02a rebases `q2-carry`
    with the rows for `quarto2-shim.lua` and the probe dropped before it runs `add`, runs the identity oracle on that tip, and
    records it. Plan 03b only turns the shim into the profile. Plans 02a and 03b.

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
  `pandoc_write.rs:639`). Verified.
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
  and later, so it disappears at Q1\'s head). See [plan 08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) (the catalog).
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
- The tex branch\'s `tex_goldens` and the 62-document Q1 LaTeX smoke tier are the existing oracle
  for TeX output; plan 00 refreshes both at Q1\'s head.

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
| 07 Q1 adoption | [07a0](2026-11-19-quarto-pandoc-resources/07a0-null-seam-rehearsal.md) (07a-0), [07a1](2026-11-19-quarto-pandoc-resources/07a1-q1-proof-of-concept.md) (07a and 07b) |
| 08 patches | [08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) (rows 4, 8, 10, 11), [08b](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) (rows 1-3, 5, 6, 7, 9), [08c](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) (rows 12, 14) |
| the epic\'s "Gates" and "Landing" | [09](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md), [10](2026-11-19-quarto-pandoc-resources/10-final-assembly.md) |

## Phases and child plans

Every plan below starts only when the plans it lists are **done**, so a plan can be scheduled against whole plans and
never against the middle of another. The list is transitive: a plan may rely on anything the plans it lists needed. "Done when" is in each plan\'s header and names the evidence to record (decision
61). Plan numbers are stable (decision 77); the order is the dependency graph, not the numbering.

| Plan | Repo | Starts when done | Blocks |
|---|---|---|---|
| [00 Absorb Q1\'s head](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) | q2 | the TeX epic on main (external) | 01a, 02a, 02b, 04a, 09 |
| [01a Repo seed](2026-11-19-quarto-pandoc-resources/01a-repo-seed.md) | repo (staging) | 00 | 01b, 02a, 07a-0, 09 |
| [01b Repo CI, publish, import](2026-11-19-quarto-pandoc-resources/01b-repo-machinery.md) | repo | 01a | 01c, 05, 09 |
| [07a-0 Null-seam rehearsal, params blobs](2026-11-19-quarto-pandoc-resources/07a0-null-seam-rehearsal.md) | scratch quarto-cli, repo | 01a | 01c, 05, 09 |
| [01c Identity job, params guard](2026-11-19-quarto-pandoc-resources/01c-identity-job.md) | repo | 01b, 07a-0 | 03a, 07a-1, 08a, 09 |
| [02a q2 consumes the repo](2026-11-19-quarto-pandoc-resources/02a-q2-consumes-repo.md) | q2 | 00, 01a, 02b | 03b, 04b, 05, 09 |
| [02b Staleness alarm](2026-11-19-quarto-pandoc-resources/02b-staleness-alarm.md) | q2 | 00 | 02a, 09 |
| [04a Replay mode](2026-11-19-quarto-pandoc-resources/04a-replay-mode.md) | q2 | 00 | 04b, 05, 06a, 08a, 09 |
| [04b Corpus](2026-11-19-quarto-pandoc-resources/04b-corpus.md) | q2 | 02a, 04a | 03b, 06a, 06b, 08a, 09 |
| [05 Declarative bundles](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) | repo | 01b, 02a, 04a, 07a-0 | 03a, 06a, 09 |
| [03a Seam, shared repo](2026-11-19-quarto-pandoc-resources/03a-seam-shared-repo.md) | repo | 01c, 05 | 03b, 09 |
| [03b Seam, q2 side](2026-11-19-quarto-pandoc-resources/03b-seam-q2-side.md) | q2 | 02a, 03a, 04b | 06a, 08a, 08b, 08c, 09 |
| [08a Catalog and upstream-fix rows](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md) | repo, q2 (pull and golden) | 01c, 03b, 04a, 04b | 08b, 09 |
| [08b Seam-consumer rows](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) | repo, q2 profile | 03b, 08a | 08c, 07a-1, 09 |
| [08c q2 Rust rows](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) | q2 | 03b, 08b | 07a-1, 09 |
| [07a-1 Q1 proof of concept](2026-11-19-quarto-pandoc-resources/07a1-q1-proof-of-concept.md) | local quarto-cli branch, never pushed | 01c, 08b, 08c | 09 |
| [09 Gates and first push](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md) | all (the user\'s permissions) | every plan above except 06a, 06b and 10 | 10 |
| [10 Final assembly](2026-11-19-quarto-pandoc-resources/10-final-assembly.md) | q2 | 09 | the q2 PR, 06a |
| [06a Census](2026-11-19-quarto-pandoc-resources/06a-census.md) | q2, repo (throwaway) | 03b, 04a, 05, 10 | 06b |
| [06b Leave-one-out](2026-11-19-quarto-pandoc-resources/06b-leave-one-out.md) | q2, repo (throwaway) | 04b, 06a | none; it does not gate the push |

Lanes that can run at once, as the graph allows: after 00, plans 01a, 04a and 02b; after 01a, plans 01b and 07a-0, and plan 02a once 02b has merged to `main` (decision 104);
after 01b, 02a, 04a and 07a-0, plan 05. The shared-repo Lua chain 05, 03a, 08a, 08b edits the same files and stays serial, and so does the golden file: 03b, 08a, 08b and 08c each regenerate `pandoc-request.golden.json`, in that order (decisions 82 and 83). Each worker has its own checkout (decision 93). Outside the
epic: 07b, the user\'s conversation with Quarto 1\'s maintainers (the last section of plan 07a-1).

- [ ] [00](2026-11-19-quarto-pandoc-resources/00-absorb-q1-head.md) done
- [ ] [01a](2026-11-19-quarto-pandoc-resources/01a-repo-seed.md), [01b](2026-11-19-quarto-pandoc-resources/01b-repo-machinery.md), [01c](2026-11-19-quarto-pandoc-resources/01c-identity-job.md) done
- [ ] [02a](2026-11-19-quarto-pandoc-resources/02a-q2-consumes-repo.md) and [02b](2026-11-19-quarto-pandoc-resources/02b-staleness-alarm.md) done
- [ ] [04a](2026-11-19-quarto-pandoc-resources/04a-replay-mode.md) and [04b](2026-11-19-quarto-pandoc-resources/04b-corpus.md) done
- [ ] [07a-0](2026-11-19-quarto-pandoc-resources/07a0-null-seam-rehearsal.md) and [05](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) done
- [ ] [03a](2026-11-19-quarto-pandoc-resources/03a-seam-shared-repo.md) and [03b](2026-11-19-quarto-pandoc-resources/03b-seam-q2-side.md) done
- [ ] [08a](2026-11-19-quarto-pandoc-resources/08a-upstream-fixes.md), [08b](2026-11-19-quarto-pandoc-resources/08b-seam-consumers.md) and [08c](2026-11-19-quarto-pandoc-resources/08c-q2-rust-rows.md) done
- [ ] [07a-1](2026-11-19-quarto-pandoc-resources/07a1-q1-proof-of-concept.md) done
- [ ] [09 Gates and first push](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md) (the user\'s permissions)
- [ ] [10 Final assembly](2026-11-19-quarto-pandoc-resources/10-final-assembly.md)
- [ ] [06a](2026-11-19-quarto-pandoc-resources/06a-census.md) and [06b](2026-11-19-quarto-pandoc-resources/06b-leave-one-out.md) (a stub; needs the user\'s Tier 2 rulings; starts after plan 10 and does not gate the push, decision 94)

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

The six gates, their evidence, the order of the user\'s permissions and the Windows dispatch (decision 68) are plan
[09](2026-11-19-quarto-pandoc-resources/09-gates-and-first-push.md). In short: Gate 1 (plan 00\'s baseline and the
frozen pin), Gate 2 (every plan in plan 09\'s header done, except 07a-1 (Gate 4) and 02b (Gate 6), and the repo\'s CI green in the private staging repo, with
the exported evidence of decision 71), Gate 3 (`CONTRACT.md`, its schema and lock file, and the contract tests in both
CIs), Gate 4 (plan 07a-1\'s local quarto-cli branch green), Gate 5 (the notices and line-ending checks, and `cargo
xtask verify` with the WASM leg on the development branch) and Gate 6 (q2\'s staleness alarm has run once on `main`).
All of them hold and the user gives permission. Permissions 0 to 5 (the staleness-alarm PR, the staging push, the Gate 2 re-push and staging administration, the public push of `q1/base` and of `main`, the repo settings and the tag; decision 79) gate the push; permissions 6 and 7 (the q2 push and the Windows dispatch) follow in plan [10](2026-11-19-quarto-pandoc-resources/10-final-assembly.md).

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
   content, not only ids; plan 01b adds a tree assertion to the publish job, and plan 07a1 records the trap.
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
