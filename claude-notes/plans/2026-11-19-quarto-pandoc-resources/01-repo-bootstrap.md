---
title: '01 - Bootstrap the quarto-pandoc-resources repo'
date: 2026-11-19
date-modified: 2026-11-24
description: 'Seeds the empty public repo from Quarto 1''s head with preserved history and Quarto 1''s own resource trees at Quarto 1''s paths, adds the license, notices, README, CI, split-branch publishing and the import script, and leaves q2-specific behavior to plans 03 and 08.'
status: draft  # Rewritten 2026-11-20 with the settled design; history hygiene, ref scheme, import ownership and the staging rehearsal ruled 2026-11-24.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-dev/quarto-pandoc-resources` (and nothing in q2)
**Runs:** after plan 00, before plan 02

## Overview

The repo exists, is public, and is empty. This plan fills it (first in a private personal staging
repo, then in the public one) so that q2 (plan 02) can consume it
as one subtree and Quarto 1 (plan 07) can consume it as per-tree subtrees. The base is Quarto 1\'s
own bytes at the commit that plan 00 recorded, in Q1\'s own paths, with Q1\'s history. q2\'s patches do
not land as patches on top: each becomes a change that is safe for Q1 as written, or an allow-listed
Q1 change, and lands in plan 08 as its own commit (see [plan 08](08-patches-to-extension-points.md)).

## Decisions already made

- **Layout: six paths mirroring Q1\'s layout exactly:** `filters/`, `pandoc/datadir/`,
  `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/`, `formats/beamer/pandoc/` (each a whole
  directory in Q1, verified at v1.12.3: 221, 27, 8, 25 and 24 files) and `tests/unit-lua/`. The repo
  root also holds repo-level files: `README.md`, `LICENSE`, `NOTICE`, `CONTRACT.md`, `PINS.toml`,
  `scripts/`, `.github/` and its own `.gitattributes`. Mirroring is what lets Q1 take each tree as a
  subtree at its existing prefix (plan 07).
- **History for all six paths** is kept (filter-repo on Q1\'s paths), including the Typst, LaTeX and
  Beamer partials.
- **Reference copies stay.** `formats/pdf/pandoc/` holds 25 files and `formats/beamer/pandoc/` 24,
  including `latex.template`, `latex.common` and `beamer.template`. Q1 uses them as the pristine
  baseline for a manual diff at each pandoc bump (`dev-docs/update-pandoc-checklist.md`, "Pandoc\'s"
  against "Ours"). The cost lands on q2 (plan 02), which skips them at stage time.
- **No q2-only files; a short list of repo-only files.** The shim, probe, profile and services live in q2
  (`crates/quarto-core/filter-host/`, plan 02). The manifests (`latex-template.sha256`,
  `beamer-template.sha256`) are q2 test artifacts and stay in q2. The repo-only files inside the mirrored
  trees are: `formats/typst/pandoc/quarto/editorial-marks.typ`, a shared partial that q2 uses and Q1 ships
  unused (plan 08, row 14); the seam modules under `filters/modules/` (the registry and loader, the bundle
  definitions of plan 05, and `profile_contract.lua` of plan 03, all of which Q1 ships in its dist
  because `modules/` is copied verbatim); and the new luaunit files under `tests/unit-lua/`. Because
  repo-only files live inside the trees, the import script (below) applies patches and never mirrors.
- **`crossref_numbering.lua` stays in the repo** (plan 03); it is not a q2-only file.
- **License MIT**, copyright Posit Software, PBC, matching Quarto 1\'s `COPYING.md`, plus a notices
  file (below).
- **History:** preserve Q1\'s blame with `git filter-repo` on a fresh, full clone of quarto-cli. The
  repo is public, so this must be right before the first push. Commit messages are rewritten so that
  none of them can link into this repo or into Q1 (the form was ruled and tested 2026-11-24, see
  "History hygiene" below), and Q1\'s release tags are not carried over.
- **Compatibility:** no renames of `main.lua`, `quarto-init.lua`, `crossref.lua`, `qmd-reader.lua`.
  The tree is the one Q1 packages and the editor and RStudio read by path.
- **The base is Q1\'s head**, the commit recorded by plan 00 (`origin/main` was `cda410214`,
  2026-11-17, whose five trees equal v1.12.3\'s; pandoc 3.13). Q1\'s pin is frozen from plan 00 until
  the first push.

## The carry branch (a working branch, never pushed)

Plan 02 switches q2 to the subtree before plans 05, 03 and 08 refactor the filters, and that switch
has to be byte-identical to q2\'s vendored tree after plan 00, which includes q2\'s patches. So the
repo keeps an unpushed working branch, `q2-carry`, that adds q2\'s patches on top of the pure Q1 base
**as a stack, one commit per patch row** (rows 1 to 12 and 14; row 13 is gone at Q1\'s head). The stack
matters because the carry mixes q2-only parts (shim, probe, flag patches) with Q1-safe fixes (rows 1 to
4, 8, 10 and 14\'s partial) that must land in the repo, so "the carry disappears" cannot mean "drop it".
The Q1-safe rows move to `main` (cherry-picked or reordered; `git revise` folds fixups into the right
row), and the q2-only rows are dropped as their seams land. Plan 02 pulls the subtree from the tip of
the stack, from a local path. Plans 05, 03 and 08 replace the carried patches step by step, with the
oracle of plan 04 proving identical output. The first push to `main` happens only after the carry is
gone and plan 07a is green: `main` holds the pure Q1 base plus the final commits. The public history
therefore has no Q1-unsafe intermediate states.

## Publishing the per-tree splits (for Quarto 1\'s subtrees)

Quarto 1 takes each tree as a subtree at its existing prefix (plan 07), and `git subtree` needs a
branch whose root is the tree. The repo\'s CI publishes, on every push to `main` and on every release
tag, one split branch per tree, `split/<tree>`, made with `git filter-repo --subdirectory-filter <tree>` in a fresh
bare clone (ruled 2026-11-30, decision 38; `git subtree split` also works but took 6.3 min for six trees and gave
two roots and 2,769 commits on the beamer branch, against about 6 s, one root and 17 commits), and a
split tag per release, `split/<release>/<tree>` (ruled 2026-11-24; the earlier `<release>/<tree>` cannot
exist beside a `<release>` tag, because git refs form a path tree, verified), so Q1 can pull all trees from
one release. The `<tree>` slug is the tree\'s Q1 path, so Q1\'s rows, q2\'s xtask and the registry derive
names from one table. Real pulls pin to the tags; the `split/<tree>` branches serve a row that wants to
float. Verified in scratch repos (2026-11-24 for `git subtree split`, 2026-11-30 for `filter-repo`): the split is
deterministic (re-splitting gave the same commit id, in two fresh clones), it is append-only when `main` grows
(the split of `base~40` is an ancestor of the split of `base`, for two trees), the tip tree equals `main`\'s,
and `git subtree add` and `pull` at nested prefixes leave sibling files untouched; with `git subtree split`, a
tree a commit did not touch also got no new split commit, and with `filter-repo` the second root and the noise
are gone. Split ids depend on the `git-filter-repo` version (verified in round 4: splitting the same history with
2.47.0, 2.45.0 and 2.38.0 gave equal tips for four trees but different ones for `formats/pdf/pandoc` and
`formats/beamer/pandoc`, 73 against 72 and 17 against 16 commits; the 2,778-commit seed rewrite gave the same tip
under all three). The beamer difference is not only in ids: the 2.45.0 split of `v0.2.1` has 4 files where 2.47.0 and
the repo have 24 (spike item 7, verified 2026-12-01). Q1\'s julia-engine squash commit `8e79b8072` becomes an
empty-tree commit in the split, and 2.45.0 prunes the merge that restores the tree after it (`f58a5d4` in 2.47.0\'s
output), so the Pandoc 3.13 commit lands on an empty tree; the pdf tree came out equal. Pulled into a Q1 root, that
split deletes 20 files with no conflict (plan 07). So CI pins it (`git-filter-repo==2.47.0`, on PyPI, verified) and
checks the pin by comparing the build id that `git filter-repo --version` prints (`a40bce548d2c` for the PyPI 2.47.0;
2.45.0 prints `eb5179299436`; the Homebrew build prints another id and gives equal output). Before it pushes, the
publish job asserts that each split tip\'s tree equals `<commit>:<tree>`, one `rev-parse` per tree; this catches a
wrong tree on a release\'s first publication, which no re-split comparison can. Each release also re-splits the
previous release in a fresh clone and fails if any published `split/<release>/<tree>` tag differs; published tags
never move. The publish job splits from the
commit that triggered it (`$GITHUB_SHA`, as a branch in the fresh clone), not from `--refs main`: on a tag event
`actions/checkout` leaves a detached HEAD with no local `main`, and `filter-repo --refs main` then fails (verified by
simulating that checkout), and a tag event must not rewind `split/<tree>`. Release naming and cadence are decided at
implementation. The mapping from a release to its split commits is published with the tag so a Q1 CI
check can verify that every prefix came from one release.

**Releases** are `vMAJOR.MINOR.PATCH`, immutable, starting at `v0.1.0`, and never mirror Q1\'s version
numbers. A release is cut when content changes, not per Q1 release (four of Q1\'s last ten releases touched
none of the six paths): PATCH for an import-only change, MINOR for a seam or a base advance, MAJOR for a
contract break. The Q1 commit and its `describe` are recorded in `PINS.toml`, not in the tag name.

## Tracking Quarto 1 until it adopts the repo

Until Q1 takes the repo, Q1 keeps changing the six paths and the repo is downstream. A documented
script, `scripts/import-from-q1`, takes `git format-patch --no-merges` of the six paths between the
recorded Q1 pin and the new one, rewrites only the header lines (`diff --git`, `---`, `+++`, rename and
copy lines) from `src/resources/` to the repo\'s root-relative layout (`tests/unit-lua` keeps its
path), rewrites each patch\'s message and adds the trailer (see "History hygiene"), so it builds its own mbox
from the patches instead of piping `git format-patch` output straight in, applies it with one
`git am --3way --keep-non-patch`, and advances the pin in `PINS.toml`. It applies patches and
never mirrors, so repo-only files survive. It is frozen from plan 00 until the first push. Re-running
`filter-repo` after the first push is not an option, because the history is public.

**Who runs it (ruled 2026-11-24): a hybrid.** A scheduled workflow in the repo runs
`import-from-q1 --dry-run` weekly against Q1\'s `main`; on a conflict it updates one rolling issue (never
one issue per week) naming the failing patch. A real import PR (`import/<sha>`, against the latest Q1
release tag reachable from `main`) is opened monthly or on demand, so the review load is about one PR a
month, not up to 38 a year. Two facts shape this: a public repo\'s scheduled workflows are disabled after 60
days without repository activity (inferred from GitHub\'s documentation), so q2\'s nightly check also warns
when its pinned Q1 commit is more than a set number of Q1 commits or weeks behind (plan 02); and when Q1
never adopts the repo, the person paged on a conflict is the user, not Q1 (about one hand-resolved batch every
5 to 6 weeks, inferred; 32 percent of last year\'s six-path commits touched files the seams or patches also
edit). Round 4 measured it on real ranges: by region overlap with the seam, 31 percent of the 16 commits from
v1.11.6 to the base, 25 percent of the 48 from v1.10.0, 24 percent of the 117 in the last year. The real
`import-from-q1` over those 16 on the v1.11.6 seam (spike item 7, verified 2026-12-01) stops on 3 conflicts, all in
`main.lua` (`c1800b927`, `150f9c9cb`, `e92eb441b`), and makes **one silent wrong merge**: the definition-list commit
(`4b29a1024`) applies cleanly and adds its entry in Q1\'s old `filter = <call>` shape inside the seam\'s
`quarto_ast_pipeline_specs()`, and `luac -p` and the loader accept it. Git is therefore not the safety net for the
default list. The default-list identity check, which runs on every `import/*` PR, catches entries a conflict
resolution loses (keeping the seam side of the three conflicts dropped `pre-citation-title`, `post-render-docx-fixups`
and `finalize-section-ids`, flagged in typst, html, docx and latex), but it does **not** catch the wrong shape: the
registry falls back to `spec.filter` when `make` is absent, so the dumped entry equals Q1\'s. Decision 54 closes
that gap: the registry rejects `filter` on a default-group spec, so the loader aborts, the dump is empty and the
identity check fails, naming the entry. The import report also prints, per imported commit, the non-six-path files it dropped (TypeScript,
tests, news: 19 percent of six-path commits touched Q1 TypeScript outside `resources/`), and a CI step on
`import/*` PRs diffs the set of `param("...")` keys and `import()` lines against the base, so a Q1 change that
needs a host-side change fails loudly instead of landing silently. `--dry-run` must run the pandoc-pin warning
and the `param()`/`import()` key diff before it returns: the round-3 prototype returns at "dry run: applies
cleanly" first, so the weekly job printed neither, while a real import over the same range printed the pin warning
for the `configuration` bump `84c49163f` (verified in round 4). The rolling issue is created, not only commented
on: create the label if missing, open the issue when none is open, comment only when the report changes, and
close it when a dry run is clean again (a stub-`gh` run of that sequence passed; the real API calls are untested).

Interface (prototyped in a scratch repo on 2026-11-24; the prototype applied the 16 Q1 commits between
v1.11.6 and `cda410214` cleanly and the six trees came out byte-identical to `git archive cda410214`):

```text
import-from-q1 [--to <ref>] [--from <sha>] [--q1 <path|url>] [--dry-run] [--continue|--abort]
  --from  default: PINS.toml [quarto-cli].commit
  --to    default: the latest Q1 release tag reachable from main; any ref is allowed
  --q1    default: a blobless cache clone at .cache/q1 (cloned on first use, fetched after)
```

It refuses a dirty tree or a branch not named `import/*` and creates `import/<to-short>`; it refuses to
skip a **merge** commit that carries changes of its own, meaning a non-empty combined diff
(`git diff-tree -c`; `--no-merges` drops merges, and an evil-merge resolution would be lost). Refusing on
every merge touching the paths would refuse nearly every import: 1,390 merges up to the base touch them
(`--full-history`) and only 32 carry changes of their own (verified 2026-11-30; the refusal fires on
`467bf6b96`, a real evil merge). It reports mixed commits (73 percent of Q1\'s six-path commits in the
last year also touch other paths, whose hunks are dropped by design; all 16 commits between v1.11.6 and
the base did) and warns when an imported commit changes `configuration`\'s pandoc pin, because
`configuration` is a dropped file and the import advances the Q1 commit but not `pandoc.targets`; it
stops at the first conflict, leaving `git am` in progress (the prototype kept going, which a real
script must not); and a last commit advances `PINS.toml`, carrying a `Quarto-CLI-Import-To:` trailer, never
`Quarto-CLI-Commit:` (that trailer would duplicate the real commit\'s id for tooling that maps trailers to
commits). Imported messages get the same rewrite and trailer as the seeded history (see "History
hygiene"). Verified 2026-11-30 on the 16 commits: they applied in one `git am`, and their messages, authors
and dates equal the seeded history\'s rewrites of the same commits; a forced conflict stops at the first
failing patch, `--abort` restores the branch and `--continue` finishes. `PINS.toml`\'s `describe` needs
tags in the Q1 clone, so the cache clone keeps its tags (a `--no-tags` clone leaves `describe` unchanged). A bare blobless clone of Q1 (`git clone --bare --filter=blob:none`, 26 MB,
3 s) supplies commit-level statistics; `filter-repo` itself still needs a full clone.

## History hygiene (ruled 2026-11-24)

Facts, measured on a full bare clone of Q1 up to the base `cda410214` (verified unless marked): the real
`filter-repo` output has **2,778 commits** (2,378 non-merge and 400 merge; verified 2026-11-30, two runs, same tip).
`git rev-list cda410214 -- <paths>` gives 2,579 only because git simplifies history by default; the
equivalent `--full-history` set is the 2,778. 34 author and 25 committer emails, all already public in Q1 (a mailmap would
break blame attribution, so none is used); 25 commits carry `Co-authored-by:` (GitHub will credit those
co-authors on the new commits, which is fine); 4,540 unique blobs, 45 MB uncompressed, none over 1 MB, the
only binaries two 2 KB `typst-template.pdf` copies; no secrets in the added lines of 8 MB of patch text, and
gitleaks 8.30.1 found no leaks in round 4\'s staging checkout (the seeded history plus the seam and CI commits; 2,369
commits scanned, 3.2 MB, under a second; merge-commit combined diffs not scanned, gitleaks\' default); 13 files moved into the paths from elsewhere and 7 out, so
`git log --follow` stops at each move (13 by the first count; `--follow` over all 310 files finds 22 whose ancestry
leaves the paths, about 15 of them real moves; in the rewritten repo each starts at its relocation commit; not ruled); 70 percent of the commits predate the MIT
relicense of 2023-11-15 (ruled 2026-12-01, decision 50: the README carries no line about it).

**Reference rewrite: owner-less.** A throwaway-repo test on 2026-11-24 (two repos on a personal account, one
commit per form on the default branch) showed that `owner/repo#N`, a bare issue URL and a markdown link
`[#N](url)` all add a backlink on the target issue, that `fixes owner/repo#N` and `fixes <URL>` also close it
(the markdown link after a keyword does not), and that **`repo#N` without an owner does neither**. So a bare
`#N` becomes `quarto-cli#N`; a qualified `owner/repo#N` becomes `repo#N`; and closing keywords then have
nothing to act on. Leaving `#N` bare is also wrong: it links to this repo\'s own issues once any exist.
651 of the 2,778 commits carry a bare `#N` (471 of the default-simplified 2,579); 215 have a closing keyword
(214 of the 2,579). Small numbers (`#1` to `#20`) are real PR numbers from Q1\'s early history.

**Callback design** (read from `git-filter-repo`\'s source; the order is `--replace-message`, then
`--message-callback`, then the abbreviated-hash rewrite, then `--commit-callback`). A message callback sees
only the message bytes, so the Q1 commit trailer goes in `--commit-callback`, which sees
`commit.original_id` and runs after the hash rewrite:

```text
# replace-message.txt   (Python regexes on bytes)
regex:(?<!argument )(?<![\w/&#])#(\d+)\b==>quarto-cli#\1
regex:(?<![\w/])[\w.-]+/([\w.-]+)#(\d+)==>\1#\2
regex:https://github\.com/([\w.-]+/[\w.-]+/(?:issues|pull)/\d+)==>github.com/\1
regex:(?<![\w@/`\\])@([A-Za-z0-9][A-Za-z0-9-]*)\b==>\1
```

The commit callback appends `Quarto-CLI-Commit: quarto-dev/quarto-cli@<original id>` after a blank line.
A real `git filter-repo` run on 2026-11-30 (command under "Checklist"; 6.7 s on a full bare clone, 3.8 MiB after
gc) left 0 autolink-shaped bare `#N` except the intended one, the Lua message "bad argument #1 to 'concat'"
(the `(?<!argument )` guard), and 0 issue or PR URLs and 0 `@handle` mentions. Rule 3 is safe. **Rule 4
over-matches 3 of the 11 distinct handles** (verified): `\@ifundefined` (TeX; the backslash is lost),
`@reactive.Calc` (code) and `@exm-boids` (a Quarto crossref) lose their `@`; the other 8 are real accounts.
Add the backslash to rule 4\'s lookbehind (``(?<![\w@/`\\])``) so the TeX form survives; accept the other
two, because a crossref or a code sample cannot be told from a handle by regex (byte-level change in 2
messages). Rehearse the final rules in the staging repo. Publish `.git/filter-repo/commit-map` (about 200 KB) as a release asset; the
trailer is the durable record.

**Tags.** Clone with `--no-tags`, or rename every kept tag with `--tag-rename ':q1/'`. Q1\'s 1,874 tags would
otherwise collide with the repo\'s `vMAJOR.MINOR.PATCH` namespace and with any "latest tag" tool. Only the
base release tag is worth keeping, as `q1/v1.12.3`. Public tags are hard to retract once consumers fetch them.

**Irreversible before the first push:** the reference form (ruled), the tag namespace, the exact
`filter-repo` command (every commit hash derives from it, and q2\'s `git-subtree-split` trailers and Q1\'s rows
pin those hashes; GitHub keeps force-pushed commits fetchable by hash), the ref scheme (ruled) and the default
branch.

## Rehearsal in a private staging repo (ruled 2026-11-24)

GitHub Actions cannot run on a repo that was never pushed, so the earlier "the repo\'s CI is green before the
first push" could not be met. Instead, `quarto-pandoc-resources` is first created **private, with the same
name, under the user\'s personal GitHub account**, and receives the real filter-repo output (the 2,778
commits) and all the workflows. It rehearses: the history-hygiene check, the split-publishing job (writes
`split/*` branches and tags, needs `contents: write`, and one `filter-repo --subdirectory-filter` run per tree
over the full history, about 6 s for six trees locally), the pandoc-pin job, and the scheduled workflows. A private repo rehearses CI, not how references
show up publicly. The push needs the user\'s permission, as every push does. The public push then repeats
the same command and is verified with `git ls-remote`; the staging repo is deleted afterward.

## Test specification (first)

Checks the finished repo must pass; write them as scripts or CI steps before the final history is
pushed.

- [ ] **History hygiene (`scripts/check-history`).** Run locally before any push and in CI afterward,
  scoped to ancestors of a `q1/base` tag (the name must match the tag rule below; the base is read from that
  commit\'s trailer, not from `PINS.toml`, whose commit moves with every import) so later repo-native commits may reference this repo\'s own
  issues: no message contains `(?<![\w/])#\d+` (the `argument #1` Lua message is allowed) or a closing
  keyword followed by `#\d+`, `owner/repo#\d+` or an issue or PR URL (a looser `[\w./-]*#\d+` matches the
  intended `Fixes quarto-cli#N` and flags 213 correct messages; verified); every seeded commit has exactly
  one `Quarto-CLI-Commit:` trailer; the trailer ids of the non-merge commits equal
  `git rev-list --no-merges --full-history cda410214 -- <paths>` (2,378, exact match, verified), every
  rewritten merge\'s id is a Q1 merge (400), and git\'s default-simplified set (2,579) is a subset (the
  plain `git rev-list ... -- <paths>` set is not the rule: it fails by 199); no `@handle` outside an
  allow-list and no `https://github.com/*/issues/*`; the author and committer email set equals a checked-in
  snapshot (a surprise mailmap fails); no blob over 1 MB; tags only `q1/*`, `split/v*/*` and the repo\'s own `v*`
  releases, and no `v*` tag may point into the seeded history (a Q1-shaped `v1.11.6` on a seeded commit passes a bare
  `v*` rule; after the first split publication the bare rule also fails on the six `split/...` tags; both verified);
  the message rules apply to the whole body except the trailer lines (text after the trailer escaped them); every
  path in the seeded history lies under the six trees; no symlinks or submodules; no CR in the tip tree; and a
  token-pattern scan of added lines (a stand-in for gitleaks, not a replacement). Round 4 fed the round-3 checker 31
  mutations: it caught 22 and missed 9 (text after the trailer, a stray `v*` or Q1 tag, a file outside the six trees,
  a secret-shaped string, a CR file, a symlink); a checker with the rules above handled all 31 and passed the real
  2,778 commits. Scoped to `q1/base`, the checker passes with an import branch on top, and fails at the branch tip
  by design: the repo-native and `PINS.toml` commits have no `Quarto-CLI-Commit:` trailer, they touch paths outside
  the six trees, and one trailer id is missing (spike item 7: the real import of v1.11.6 to the base over the rewritten
  v1.11.6 commit, with the base read from the tag\'s trailer, verified 2026-12-01). `scripts/import-from-q1` applies the
  message rules to import commits (all 16 raw Q1 messages in that range would fail them; none fails after the
  rewrite), and a second mode of `scripts/check-history` checks the commits after `q1/base` in CI. Each non-merge commit
  is an import patch with exactly one `Quarto-CLI-Commit:` trailer, a `PINS.toml` advance with
  `Quarto-CLI-Import-To:`, or a repo-native commit. The message rules hold on import patches. Between consecutive
  pins, the trailer ids equal Q1\'s default-simplified `git rev-list --reverse --topo-order --no-merges <old>..<new> --
  <paths>` in order, which is the script\'s own selection. They do not equal the `--full-history` set that the seeded
  rule uses: that set adds the julia-engine squash commit `8e79b8072`, whose diff deletes all six trees. The email
  snapshot stays a seeded-history rule, because an import brings new Q1 authors and its committer is whoever runs it.
- [ ] The tree at the base commit is byte-identical to `git archive <commit>` of the six Q1 paths
  (a script diffs the two and fails on any difference).
- [ ] `git log --follow` on a sample of files (for example `filters/crossref/crossref.lua`) reaches
  Q1\'s original history.
- [ ] A license check: `LICENSE` is MIT, `NOTICE` names every third-party header found by grep
  (list in the [license note](research-license-and-notices.md)), and no file carries a header that
  contradicts the notices. `NOTICE` lists the covered files explicitly: a generic header grep flags 23 files, of
  which 16 carry Q1\'s own "Copyright by RStudio, PBC" and are excluded by a separate rule; the rest are the nine
  third-party files plus `lunacolors.lua` and `tests/unit-lua/luaunit.lua` (verified in round 4).
- [ ] The README states the pins (the Q1 commit, the pandoc versions each consumer targets) and the
  update procedure, and links `CONTRACT.md`.
- [ ] **Pandoc-pin check.** The target set is the `pandoc.targets` list in `PINS.toml` (below).
  For each listed pandoc version, CI runs over an explicit partial list (including
  `document-metadata.latex`) and the reference copies: each partial that Q1 copies unchanged from
  pandoc must equal `pandoc --print-default-data-file templates/<name>.latex`, `latex.template`
  must equal `pandoc -D latex`, and the beamer set likewise. The check names the consumer whose
  version drifts. A partial that is legitimately version-specific needs an explicit `skew` entry.
  Verified 2026-11-20 with pandoc 3.13 at both Q1 v1.11.6 and v1.12.3: `after-header-includes`,
  `fonts`, `hypersetup`, `font-settings`, `passoptions` and `document-metadata` are identical (beamer
  likewise, minus `document-metadata`), only the tweaked `common.latex` differs, `latex.template`
  equals `pandoc -D latex` and `beamer.template` equals `pandoc -D beamer`. Q1 pins 3.10 through
  v1.12.1 and 3.13 from v1.12.2 (verified, `configuration`, line 16), so at Q1\'s head the targets
  agree and `pandoc.targets` has one entry for now; keep the list so the check survives the next skew.
- [ ] **`PINS.toml`** at the repo root records the facts the repo owns: the Q1 commit and the pandoc
  target versions. q2 and Q1 read it; neither owns it (see plan 02, "Where the pins live"). One key set
  for both plans (the two plans had spelled it differently):

  ```toml
  schema = 1
  [quarto-cli]
  commit   = "cda41021442b20964e10e265b9dcdf81f490c18e"   # all Q1 changes up to here are imported
  describe = "v1.12.3"                                    # informational
  [pandoc]
  targets = ["3.13"]
  ```

  The pandoc-pin check above reads `pandoc.targets`, and the CI pandoc version reads it too, not a third
  hard-coded copy.
- [ ] **`CONTRACT.md`, `filters/modules/profile_contract.lua` and a lock file** (plan 03): the host
  contract in prose and as a machine-readable schema; CI fails when one changes without the other.
  The direction-2 guards (plan 03) also run here.
- [ ] **Q1 default-list identity (decision 46).** The resolved list with no profile equals the list Q1\'s own
  `main.lua` builds at the commit `PINS.toml` pins, generated on each run, never hand-recorded: the job checks out Q1
  at the pin (a blobless clone is 26 MB, 3 s), runs its `main.lua` with a dumper inserted before
  `inject_user_filters_at_entry_points`, runs the seamed loader with no profile, and compares name, order,
  `traverser`, `flags` and plural shape. Both runs need a `QUARTO_FILTER_PARAMS` blob captured from a real Q1 render
  (checked in; the spike died at `main.lua:832` on sparse hand-made params, and q2\'s recordings carry q2\'s params,
  not Q1\'s). It runs on every PR, on every `import/*` PR and in the weekly dry run, where the patches are applied in
  a scratch worktree first. Round 4 built it (`identity.sh`): 94 entries identical at head for typst, html, docx and
  latex, and it failed with the diff when `pre-citation-title` was removed and when the pin lagged the content. It
  compares the list, not how an entry is built: an entry merged in Q1\'s `filter = <call>` shape dumps the same as
  Q1\'s, so the check catches that only through decision 54\'s registry rejection, which makes the dump empty (an
  empty dump already fails the job). The output side of the claim still needs a Q1 binary; plan 07a proves it.
- [ ] luaunit: Q1\'s `tests/unit-lua` has **four** test files (`path`, `mediabag`, `typst-css`,
  `quarto-version-repr`). Three run with plain `pandoc lua` 3.13 and
  `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;` (verified: 2, 3 and 54
  tests, all passing, 0.3 s). The fourth is a filter, not a script: `pandoc lua` has no `--data-dir` option. Run it
  as `QUARTO_FILTER_PARAMS=<blob> QUARTO_SHARE_PATH=$PWD pandoc --data-dir pandoc/datadir -f markdown -t plain
  --lua-filter tests/unit-lua/quarto-version-repr.test.lua` on a one-line input, once for each of the four cases in
  Q1\'s `quarto-version-repr.test.ts` (verified in round 4).
- [ ] **Split publishing.** A test re-splits each tree in a fresh clone and checks that the split is
  deterministic, that its tip tree equals the path\'s, that each tree\'s split has one root, that the previous
  release\'s split is an ancestor of the new one (append-only), and that every published
  `split/<release>/<tree>` tag equals a fresh re-split of that release (the guard against a tool-version change).
- [ ] **Line endings.** The repo carries its own `.gitattributes` (Q1\'s `src/** text eol=lf`
  rewritten to the repo paths, since `git filter-repo` drops Q1\'s file). The mirrored trees hold no
  binaries (verified; two empty files only: `formats/pdf/pandoc/before-bib.tex` and
  `filters/layout/epub.lua`). A CI step fails on any CR in the trees. The file also covers the repo\'s scripts
  (`*.sh text eol=lf`, or `* text=auto eol=lf`): in a `git -c core.autocrlf=true clone` without a `.gitattributes`,
  308 of 316 files check out CRLF and every pandoc-pin comparison fails, and with only the tree rules the CI shell
  scripts check out CRLF and `bash` dies on `set -o pipefail` (verified in round 4 on macOS; only Windows shows the
  runner side). Q1\'s own `src/** text eol=lf` does not cover `tests/unit-lua`, which is CRLF in such a checkout of
  Q1 today.

## Checklist

- [ ] Record the Q1 head commit (plan 00 does this) and freeze it.
- [ ] Prerequisites: `git filter-repo` (installed 2026-11-30) and a fresh, full clone of quarto-cli, because
  the local `external-sources/quarto-cli` is a shallow clone (only 63 commits reach `v1.11.6`), so neither
  it nor `git log --follow` there can show real history.
- [ ] Run `git filter-repo` on that fresh clone (never in `external-sources/quarto-cli`). The command below ran
  green on 2026-11-30 (verified; deterministic: two runs gave tip `30bcb2c599951388bb14644514c48ecec2886fba`,
  2,778 commits, tree equal to `git archive cda410214` of the six paths). It selects the base commit as the only
  ref, because a full clone otherwise rewrites every branch (156 refs) and the tip is not the base, and the
  `--no-local --no-tags` clone lets `filter-repo` run without `--force`. Record the exact command in the
  README: it is the one irreversible input.

  ```bash
  git clone --bare --no-tags <full quarto-cli> q1full.git           # 127 s, 343 MB
  git clone --bare --no-local --no-tags -q q1full.git work.git
  cd work.git
  git branch -f base cda41021442b20964e10e265b9dcdf81f490c18e
  for r in $(git for-each-ref --format='%(refname)' | grep -v '^refs/heads/base$'); do git update-ref -d "$r"; done
  git symbolic-ref HEAD refs/heads/base
  git filter-repo --refs base \
    --path src/resources/filters --path src/resources/pandoc/datadir \
    --path src/resources/formats/typst/pandoc/quarto --path src/resources/formats/pdf/pandoc \
    --path src/resources/formats/beamer/pandoc --path tests/unit-lua \
    --path-rename src/resources/: \
    --replace-message replace-message.txt \
    --commit-callback 'msg = commit.message
  if not msg.endswith(b"\n"): msg += b"\n"
  commit.message = msg + b"\nQuarto-CLI-Commit: quarto-dev/quarto-cli@" + commit.original_id + b"\n"'
  git reflog expire --expire=now --all; git gc --prune=now         # 345 MB to 5.9 MB
  ```

  The callback order holds: the trailer survives the message rules intact (all 2,778 ids are real Q1 shas).
- [ ] Inspect the result before any push: commit count, authors, size, no unrelated paths, the base
  commit matches the recorded Q1 commit, and `scripts/check-history` passes.
- [ ] Add `LICENSE`, `NOTICE`, `README.md` (what the repo is, how q1 and q2 consume it, the pins, how to
  import from Q1, how to regenerate the pandoc-derived files at a bump), `PINS.toml` and `.gitattributes`.
- [ ] Build `q2-carry` as the per-row stack (above) from q2\'s tree after plan 00.
- [ ] Add `scripts/import-from-q1` (above).
- [ ] Add `scripts/regenerate-templates <pandoc-version>`, owned by this repo. Scope (verified
  against Q1\'s `update-pandoc.ts`): only the `formats/pdf/pandoc` and `formats/beamer/pandoc`
  blocks, including `document-metadata.latex`. That file is **not** written by `update-pandoc.ts`
  (it lists `default.latex`, `common.latex` and four partials around lines 222-235), so it is
  hand-maintained in Q1 today, and a script that copied Q1\'s list would miss it. The function in
  `update-pandoc.ts` also writes html, revealjs, jats, asciidoc and the typst top-level files
  (`typst.template`, `template.typst`), which are outside the mirrored trees and stay with Q1, so Q1
  would have to split that function (a note for the user\'s conversation, plan 07b). The script
  downloads pandoc\'s source archive (`github.com/jgm/pandoc/archive/refs/tags/<version>.zip`,
  `data/templates`), as Q1 does. Plan 02 holds the merged bump procedure.
- [ ] Add CI: luaunit (four files, 0.3 s, verified); `luac -p` over every `.lua` file (0.25 s,
  verified); the bundle-chunk check over the eight filters `prepare-dist` inlines (`prepare-dist.ts:280-289`:
  `main`, `pagebreak`, `quarto-init`, `crossref`, `customwriter`, `qmd-reader`, `llms`, `leveloneanalysis`),
  replicating `buildFilter` and calling `load()` (0.3 s for `main`, verified; with the round-3 seam at Q1\'s head
  the spare locals are main 33, crossref 93, the others 188 to 200, equal to the real `prepare-dist` chunks, verified
  in round 4); the identity and contract tests (the
  classification test runs in q2\'s CI, decision 47); the Typst-partial check against Q1\'s staged list at the pin
  (decision 52); the direction-2 tests once plan 03\'s contract lists
  the Q1 internals an overlay may rely on (they have no input before then); the pandoc-pin check (one pandoc install
  per target, about 10-20 s, inferred); a grep that Q1\'s default list never names a q2-only entry; the
  notices and line-ending checks; `scripts/check-history` in both modes (seeded history and import commits); the
  split publishing job with its tree assertion; and the weekly
  `import-from-q1 --dry-run` workflow with its rolling issue. Q1 smoke tests are not run here; plan
  07a does that locally. The proof that a repo change is safe for q2 is the q2 pull itself (plan 02); a
  repo-side cross-repo trigger is not used.
- [ ] Create the private staging repo (same name, personal account) and push the real history and every
  workflow there, with the user\'s permission; run the workflows once and record the result in this plan. Run
  gitleaks over the full staged history, the exact history to be pushed (decision 51); a finding in our commits is
  fixed before the public push, and one in the seeded Q1 history goes to the user.
- [ ] Put a quarterly manual `import-from-q1 --dry-run` on the user\'s calendar, independent of repository activity
  (decision 39; the weekly workflow is disabled after 60 days without activity, inferred from GitHub\'s documentation).
- [ ] Ask the user before the first public push (after the gates in the epic); push `main` and the split
  branches and verify with `git ls-remote`. Delete the staging repo afterward.
- [ ] Note the commit in the epic.

## Open design questions

- **Lost history for the moved files: ruled 2026-11-30 (decision 44), accept the loss.** `filter-repo --path`
  keeps only commits that touch the six paths, so `git log --follow` and `git blame` stop at the move for the 13
  files first counted (22 by `--follow` over all 310 files, about 15 real moves; the rest are artifacts on empty
  files). Measured on 2026-11-30, commit counts only: keeping the old paths with `--path` and `--path-rename` adds
  45 commits for `lua/crossref/*` (2,778 to 2,823), 17 for `email.lua` and 16 for `luaunit.lua`, about 3 percent
  together; the four Typst partials crash `fast-import` on a path collision (old and new paths coexist at some
  commits) and would need a custom commit callback. The extra commits touch only the old files, so they are not
  "unrelated", but they would show files at paths that never existed in Q1 at those dates. The README states the
  loss and points to the `Quarto-CLI-Commit:` trailer, which finds the original commit in Q1 for blame.
- **The Q1 NOTICE gap and the relicense line: ruled 2026-12-01 (decision 50).** The repo\'s `NOTICE` is complete;
  Q1\'s `COPYRIGHT` exceptions are raised in the 07b conversation (plan 07, question 15); the README says nothing
  about the 2023-11-15 relicense.

Settled 2026-11-24 and written above: owner-less reference rewrite and the Q1 trailer, no Q1 tags,
`split/<release>/<tree>` refs, release cadence, hybrid import ownership, and the private staging rehearsal.
The review date and the rule that would relax "Q1-safe" are in the epic (decision 11).

## Notices (from the 2026-11-20 license review)

Third-party headers that a bare MIT `LICENSE` does not cover (verified by grep; table in the
[license note](research-license-and-notices.md)): Apache-2.0 (Google `prettify.js` and
`lang-lua.js` under `pandoc/datadir/luacov/reporter/html/`), the ISC-style `pagebreak.lua` header,
rxi\'s MIT in `_json.lua`, the public-domain `base64.lua` and `latexdiv.lua`, MIT headers in
`jog.lua`, `logging.lua` and `listtable.lua` that refer to a `LICENSE` file that does not exist, and
Typst and TeX partials derived from pandoc\'s dual-licensed (GPL-2.0-or-later or BSD-3-Clause)
templates. The 2026-11-24 review checked the TeX and Typst partials against pandoc 3.13 (byte compare;
a line-match heuristic for the rest, so the counts are evidence, not a legal finding):

- Pdf `.latex`: `after-header-includes`, `document-metadata`, `font-settings`, `fonts`, `hypersetup` and
  `passoptions` are byte-identical to pandoc\'s templates (six); beamer has the same names minus
  `document-metadata` (five); `common.latex` is a tweaked copy in both. `latex.template`,
  `beamer.template` and `latex.common` equal pandoc\'s.
- The Quarto-division `.tex` partials are mostly pandoc text: `citations.tex`, `graphics.tex`,
  `tables.tex`, `babel-lang.tex`, `tightlist.tex` and `toc.tex` match pandoc line for line (24 of 24, 11
  of 11, 10 of 10, 7 of 7, 2 of 2, 3 of 3), `pandoc.tex` 27 of 31 and `template.tex` 22 of 28 (beamer
  `template.tex` 44 of 46).
- Typst partials: `typst-template.typ` 23 of 51 substantive lines, `typst-show.typ` 12 of 41,
  `biblio.typ` 3 of 8, `template.typ` 3 of 4, `definitions.typ` 17 of 138, `page.typ` 2 of 20,
  `numbering.typ` and `notes.typ` none. `editorial-marks.typ` is q2-new.
- Pandoc 3.13 `COPYRIGHT` (lines 71-75): `data/templates` is "dual-licensed as either GPL (v2 or higher) or
  (at your option) the BSD 3-clause license", Copyright (c) 2014-2024 John MacFarlane.

So a bare MIT `LICENSE` is not enough for public distribution. Scope of `NOTICE`: directory-granular
entries for `formats/pdf/pandoc/`, `formats/beamer/pandoc/` and the five named Typst partials ("contains
text derived from pandoc\'s templates, offered under BSD-3-Clause"), plus the in-file headers listed
above; the notices check fails when a file in those directories is not covered by a `NOTICE` glob, and
keeps the header grep as its second half. Q1\'s own practice (verified at `origin/main`): `COPYING.md`
is the MIT text, `COPYRIGHT` has an empty "exceptions noted below" section, there is no NOTICE, no SPDX
tag and no REUSE layout, and third-party code carries in-file headers plus a `LICENSE` beside large
vendored directories (axe, pdfjs, Typst packages). Do not copy the stale "2020-2024" range from
`COPYING.md` into `NOTICE`. **Per-tree subtrees never carry the repo\'s `LICENSE` or `NOTICE` to Q1**
(verified in a scratch repo): for Q1 the trees\' compliance rests on Q1\'s own `COPYING.md`, `COPYRIGHT`
and the in-file headers, as today; q2\'s single subtree does carry both. The gap is closed in the 07b
conversation, by proposing that Q1 fill its `COPYRIGHT` exceptions from the repo\'s `NOTICE` (decision 50).
