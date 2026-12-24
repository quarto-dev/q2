---
title: '01a - Seed the quarto-pandoc-resources repo'
date: 2026-12-01
description: 'Seeds the empty repo from Quarto 1''s head with preserved, rewritten history and Quarto 1''s own resource trees at Quarto 1''s paths, adds the license, notices, README, pins, line-ending rules, the history checker and the split script, builds the q2-carry stack, and puts the seeded history in a private staging repo.'
status: done
id: "1a"
depends-on: ["0"]
files:
  # in the quarto-pandoc-resources repo; the seeded Q1 trees are not listed
  - LICENSE
  - NOTICE
  - README.md
  - PINS.toml
  - CONTRACT.md
  - .gitattributes
  - .gitignore
  - scripts/replace-message.txt
  - scripts/split-trees
  - scripts/check-history
  - scripts/tests/
  - scripts/ci/commit-map
  - scripts/ci/emails.txt
  - scripts/ci/allow-at.txt
  # in q2
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/permissions.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-dev/quarto-pandoc-resources` (first as a private staging repo on the user\'s personal account; the public push is plan 09), and nothing in q2
**Starts when done:** [00](00-absorb-q1-head.md)
**Blocks:** [01b](01b-repo-machinery.md), [02a](02a-q2-consumes-repo.md), [07.1](07.1-null-seam-rehearsal.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

**Terms in this header.** The *frozen base* is the Q1 commit recorded in plan 00 (`4550edb47`); `q2-carry` is the unpushed working
branch that adds q2\'s patches on top of the pure Q1 base; *seeded mode* is `scripts/check-history`\'s mode for the rewritten seed
history (checklist item "History hygiene"); *permission rows* are the user\'s push permissions, listed in plan 09 (decision 103).

## Depends on

- [0](00-absorb-q1-head.md): the frozen Q1 pin and the q2 vendored tree as plan 00 leaves it.

## Done when

the seeded history is built from the frozen base and passes `scripts/check-history` in its seeded mode; the tree at the base commit is byte-identical to `git archive <base>` of the six paths; `LICENSE`, `NOTICE`, `README.md`, `PINS.toml`, `.gitattributes` and `.gitignore` are committed and their checks pass; `scripts/split-trees` passes its tests; the `q2-carry` tip tree equals q2\'s vendored tree after plan 00; the seeded history is in the private staging repo with gitleaks clean, or each finding ruled by the user; and the plan records, under a `## Recorded values` heading, SEED-TIP, MAIN-TIP and the exact `filter-repo` command (decision 61).

Dependents rely on: plan [1b](01b-repo-machinery.md), the seeded staging repo and the seeded mode of `scripts/check-history`; plan [2a](02a-q2-consumes-repo.md), the seeded repo and the `q2-carry` branch to add as a subtree; plan [7.1](07.1-null-seam-rehearsal.md), the seeded repo to rehearse against; plan [9](09-gates-and-first-push.md), the seeded history and its SHAs for the first push.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 2: Scope: five trees, mirroring Q1\'s `src/resources/` exactly.
- 11: Seams land in the shared repo; every change there is Q1-safe or allow-listed.
- 164: Everything that landed on q2 `main` goes into the shared repo and none of it is assumed Q1-safe; each q2 change has its own catalog row and analysis (plan 08a).
- 44: The lost `--follow` history of the moved files is accepted.
- 50: Q1\'s `COPYRIGHT` gap is raised in the 07b conversation, and the README says nothing about the relicense.
- 51: Gitleaks runs over the full staged history in the private staging rehearsal.
- 61: Gate evidence is bound to commits.
- 79: The permission list gains rows 0, 2b and 3a.
- 103: Permission rows 0 to 2b are given in the plans that produce them; plan 09 records them.
- 105: Plan 01a creates a `CONTRACT.md` stub.

## Overview

The repo exists, is public, and is empty. This plan fills it (first in a private personal staging
repo, then, in plan 09, in the public one) so that q2 (plan 02a) can consume it
as one subtree and Quarto 1 (plan 07.2) can consume it as per-tree subtrees. The base is Quarto 1\'s
own bytes at the commit that plan 00 recorded, in Q1\'s own paths, with Q1\'s history. q2\'s patches do
not land as patches on top: each becomes a change that is safe for Q1 as written, or an allow-listed
Q1 change, and lands in plans 08a to 08c as its own commit (see [plan 08a](08a-upstream-fixes.md)).

This plan covers the seed and the things that are fixed once, before anything is built on the repo:
history, trees, license, notices, pins, line endings and the two scripts that guard them
(`scripts/check-history` in its seeded mode and `scripts/split-trees`). The CI workflows, publishing,
import automation and rulesets are [plan 01b](01b-repo-machinery.md); the Q1 default-list identity job and the `param()` guard are
[plan 01c](01c-identity-job.md).

## Decisions already made

- **Layout: six paths mirroring Q1\'s layout exactly:** `filters/`, `pandoc/datadir/`,
  `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/`, `formats/beamer/pandoc/` (each a whole
  directory in Q1, verified at v1.12.3 and at the pin: 221, 27, 8, 25 and 24 files) and `tests/unit-lua/`. The repo
  root also holds repo-level files: `README.md`, `LICENSE`, `NOTICE`, `CONTRACT.md`, `PINS.toml`,
  `scripts/`, `.github/` and its own `.gitattributes`. Mirroring is what lets Q1 take each tree as a
  subtree at its existing prefix (plan 07.2).
- **History for all six paths** is kept (filter-repo on Q1\'s paths), including the Typst, LaTeX and
  Beamer partials.
- **Reference copies stay.** `formats/pdf/pandoc/` holds 25 files and `formats/beamer/pandoc/` 24,
  including `latex.template`, `latex.common` and `beamer.template`. Q1 uses them as the pristine
  baseline for a manual diff at each pandoc bump (`dev-docs/update-pandoc-checklist.md`, "Pandoc\'s"
  against "Ours"). The cost lands on q2 (plan 02a), which skips them at stage time.
- **No q2-only files; a short list of repo-only files.** The shim, probe, profile and services live in q2
  (`crates/quarto-core/filter-host/`, plans 02a and 03b). The manifests (`latex-template.sha256`,
  `beamer-template.sha256`) are q2 test artifacts and stay in q2. The repo-only files inside the mirrored
  trees are: `formats/typst/pandoc/quarto/editorial-marks.typ`, a shared partial that q2 uses and Q1 ships
  unused (plan 08c, row 14); the seam modules under `filters/modules/` (the registry and loader, the bundle
  definitions of plan 05, and `profile_contract.lua` of plan 03a, all of which Q1 ships in its dist
  because `modules/` is copied verbatim); and the new luaunit files under `tests/unit-lua/`. Because
  repo-only files live inside the trees, the import script (plan 01b) applies patches and never mirrors.
- **`crossref_numbering.lua` stays in the repo** (plan 03a); it is not a q2-only file.
- **License MIT**, copyright Posit Software, PBC, matching Quarto 1\'s `COPYING.md`, plus a notices
  file (below).
- **History:** preserve Q1\'s blame with `git filter-repo` on a fresh, full clone of quarto-cli. The repo is public, so this must
  be right before the first push. Commit messages are rewritten so that none of them can link into this repo or into Q1 (the form
  was tested, see "History hygiene" below), and Q1\'s release tags are not carried over.
- **Compatibility:** no renames of `main.lua`, `quarto-init.lua`, `crossref.lua`, `qmd-reader.lua`.
  The tree is the one Q1 packages and the editor and RStudio read by path.
- **The base is Q1\'s head**, the commit recorded by plan 00 (`4550edb47`, the tag `v1.12.4`; pandoc 3.13). Q1\'s
  pin is frozen from plan 00 until the first push.

## The carry branch (a working branch, never pushed)

Plan 02a switches q2 to the subtree before plans 05, 03a, 03b and 08a to 08c refactor the filters, and that switch
has to be byte-identical to q2\'s vendored tree after plan 00, which includes q2\'s patches. So the
repo keeps an unpushed working branch, `q2-carry`, that adds q2\'s patches on top of the pure Q1 base
**as a stack, one commit per patch row** (rows 1 to 12 and 14 to 20; rows 13 and 21 are absorbed at Q1\'s head, so the catalog\'s 21
rows leave 19). The stack matters because the carry mixes q2-only parts (shim, probe, flag patches) with q2 changes that must land in the
repo, so "the carry disappears" cannot mean "drop it". Everything that landed on q2 `main` goes into the repo and none of it is assumed
safe for Q1 (decision 164): plan 08a analyzes each row, and a row moves to `main` (cherry-picked or reordered; `git revise` folds
fixups into the right row) only after its Q1-safety analysis or an explicit user ruling for a declared change. The q2-only rows
are dropped as their seams land. The seam commits of plans 05, 03a and 08a to 08c are made on `main`;
after each step `q2-carry` is rebased onto `main` with the rows that step replaced dropped, and the replay oracle
(plan 04a) runs again on its tip. Plan 02a pulls the subtree from the tip of the stack, from a local path, until the
stack is empty. Plans 05, 03a and 08a to 08c replace the carried patches step by step, with the
oracle of plan 04a proving identical output. The first push to `main` happens only after the carry is
gone and plan 07.2 is green: `main` holds the pure Q1 base plus the final commits. The public history
therefore has no Q1-unsafe intermediate states.

## History hygiene

Facts, measured on a full bare clone of Q1 up to the first pin, `cda410214` (verified unless marked). At the pin `4550edb47`,
`git rev-list` over the six paths gives 2,583 (2,579 before), and 2,382 non-merge commits with `--full-history` (2,378
before). The filtered history\'s counts and tip come from a new run: the real `filter-repo` output has
**2,778 commits** (2,378 non-merge and 400 merge; verified, two runs, same tip). `git rev-list cda410214 -- <paths>` gives 2,579
only because git simplifies history by default; the equivalent `--full-history` set is the 2,778. 34 author and 25 committer
emails, all already public in Q1 (a mailmap would break blame attribution, so none is used); 25 commits carry `Co-authored-by:`
(GitHub will credit those co-authors on the new commits, which is fine); 4,540 unique blobs, 45 MB uncompressed, none over 1 MB,
the only binaries two 2 KB `typst-template.pdf` copies; no secrets in the added lines of 8 MB of patch text, and gitleaks 8.30.1
found no leaks in the staging checkout (the seeded history plus the seam and CI commits; 2,369 commits scanned, 3.2 MB, under a
second; merge-commit combined diffs not scanned, gitleaks\' default); 13 files moved into the paths from elsewhere and 7 out, so
`git log --follow` stops at each move (13 by the first count; `--follow` over all 310 files finds 22 whose ancestry leaves the
paths, about 15 of them real moves; in the rewritten repo each starts at its relocation commit); 70 percent of the commits predate
the MIT relicense of 2023-11-15 (decision 50: the README carries no line about it).

**Reference rewrite: owner-less.** A throwaway-repo test (two repos on a personal account, one commit per form on the default
branch) showed that `owner/repo#N`, a bare issue URL and a markdown link `[#N](url)` all add a backlink on the target issue, that
`fixes owner/repo#N` and `fixes <URL>` also close it (the markdown link after a keyword does not), and that **`repo#N` without an
owner does neither**. So a bare `#N` becomes `quarto-cli#N`; a qualified `owner/repo#N` becomes `repo#N`; and closing keywords
then have nothing to act on. Leaving `#N` bare is also wrong: it links to this repo\'s own issues once any exist. 651 of the 2,778
commits carry a bare `#N` (471 of the default-simplified 2,579); 215 have a closing keyword (214 of the 2,579). Small numbers
(`#1` to `#20`) are real PR numbers from Q1\'s early history.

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

The commit callback appends `Quarto-CLI-Commit: quarto-dev/quarto-cli@<original id>` after a blank line. A real `git filter-repo`
run (command under "Checklist"; 6.7 s on a full bare clone, 3.8 MiB after gc) left 0 autolink-shaped bare `#N` except the intended
one, the Lua message "bad argument #1 to 'concat'" (the `(?<!argument )` guard), and 0 issue or PR URLs and 0 `@handle` mentions.
Rule 3 is safe. **Rule 4 over-matches 3 of the 11 distinct handles** (verified): `\@ifundefined` (TeX; the backslash is lost),
`@reactive.Calc` (code) and `@exm-boids` (a Quarto crossref) lose their `@`; the other 8 are real accounts. Add the backslash to
rule 4\'s lookbehind (``(?<![\w@/`\\])``) so the TeX form survives; accept the other two, because a crossref or a code sample
cannot be told from a handle by regex (byte-level change in 2 messages). Rehearse the final rules in the staging repo. Publish
`.git/filter-repo/commit-map` (about 200 KB) as a release asset; the trailer is the durable record.

**Tags.** Clone with `--no-tags`, or rename every kept tag with `--tag-rename ':q1/'`. Q1\'s 1,874 tags would
otherwise collide with the repo\'s `vMAJOR.MINOR.PATCH` namespace and with any "latest tag" tool. Only the
base commit gets a tag, `q1/base`, which `check-history` scopes to; the Q1 version it corresponds to is in its
trailer and in `PINS.toml`\'s `describe`. Public tags are hard to retract once consumers fetch them.

**Irreversible before the first push:** the reference form, the tag namespace, the exact `filter-repo` command (every commit hash
derives from it, and q2\'s `git-subtree-split` trailers and Q1\'s rows pin those hashes; GitHub keeps force-pushed commits
fetchable by hash), the ref scheme and the default branch.

## Notices

Third-party headers that a bare MIT `LICENSE` does not cover (verified by grep; table in the [license
note](research-license-and-notices.md)): Apache-2.0 (Google `prettify.js` and `lang-lua.js` under
`pandoc/datadir/luacov/reporter/html/`), the ISC-style `pagebreak.lua` header, rxi\'s MIT in `_json.lua`, the public-domain
`base64.lua` and `latexdiv.lua`, MIT headers in `jog.lua`, `logging.lua` and `listtable.lua` that refer to a `LICENSE` file that
does not exist, and Typst and TeX partials derived from pandoc\'s dual-licensed (GPL-2.0-or-later or BSD-3-Clause) templates. The
TeX and Typst partials were checked against pandoc 3.13 (byte compare; a line-match heuristic for the rest, so the counts are
evidence, not a legal finding):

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
conversation (the last section of [plan 07.2](07.2-q1-proof-of-concept.md)), by proposing that Q1 fill its `COPYRIGHT` exceptions from the repo\'s `NOTICE` (decision 50).

## Test specification (first)

Checks the finished seed must pass; write them as scripts or CI steps before the final history is
pushed.

- [x] **History hygiene (`scripts/check-history`, seeded mode).** Run locally before any push and in CI afterward, scoped to
  ancestors of a `q1/base` tag (the name must match the tag rule above; the base is read from that commit\'s trailer, not from
  `PINS.toml`, whose commit moves with every import) so later repo-native commits may reference this repo\'s own issues: no
  message contains `(?<![\w/])#\d+` (the `argument #1` Lua message is allowed) or a closing keyword followed by `#\d+`,
  `owner/repo#\d+` or an issue or PR URL (a looser `[\w./-]*#\d+` matches the intended `Fixes quarto-cli#N` and flags 213 correct
  messages; verified); every seeded commit has exactly one `Quarto-CLI-Commit:` trailer; the trailer ids of the non-merge commits
  equal `git rev-list --no-merges --full-history <base> -- <paths>` (at `cda410214`: 2,378, exact match, verified; at the pin: 2,382), every rewritten merge\'s id
  is a Q1 merge (400), and git\'s default-simplified set (2,579) is a subset (the plain `git rev-list ... -- <paths>` set is not
  the rule: it fails by 199); no `@handle` outside an allow-list and no `https://github.com/*/issues/*`; the author and committer
  email set equals a checked-in snapshot (a surprise mailmap fails); no blob over 1 MB; tags only `q1/*`, `split/v*/*` and the
  repo\'s own `v*` releases, and no `v*` tag may point into the seeded history (a Q1-shaped `v1.11.6` on a seeded commit passes a
  bare `v*` rule; after the first split publication the bare rule also fails on the six `split/...` tags; both verified); the
  message rules apply to the whole body except the trailer lines (text after the trailer escaped them); every path in the seeded
  history lies under the six trees; no symlinks or submodules; no CR in the tip tree; and a token-pattern scan of added lines (a
  stand-in for gitleaks, not a replacement). A checker without those rules, fed 31 mutations, caught 22 and missed 9 (text after
  the trailer, a stray `v*` or Q1 tag, a file outside the six trees, a secret-shaped string, a CR file, a symlink); a checker with
  the rules above handled all 31 and passed the real 2,778 commits. Scoped to `q1/base`, the checker passes with an import branch
  on top, and fails at the branch tip by design: the repo-native and `PINS.toml` commits have no `Quarto-CLI-Commit:` trailer,
  they touch paths outside the six trees, and one trailer id is missing (spike item 7: the real import of v1.11.6 to the base over
  the rewritten v1.11.6 commit, with the base read from the tag\'s trailer; verified). The second mode, which checks the commits
  after `q1/base`, is in [plan 01b](01b-repo-machinery.md).
- [x] The tree at the base commit is byte-identical to `git archive <commit>` of the six Q1 paths
  (a script diffs the two and fails on any difference).
- [x] `git log --follow` on a sample of files (for example `filters/crossref/crossref.lua`) reaches
  Q1\'s original history.
- [x] A license check: `LICENSE` is MIT, `NOTICE` names every third-party header found by grep (list in the [license
  note](research-license-and-notices.md); the pattern is `(Copyright|\(c\)|©)[ ,:(c)©]*[0-9]{4}|License:|released under|see
  LICENSE|[Pp]ublic domain|Permission is hereby|Licensed under`, which flags exactly the twelve files of that note\'s table and
  needs no RStudio exclusion, and each flagged file must appear in `NOTICE` by exact path, with globs only for `luacov` and the
  pandoc-derived directories; a mutation test adds a header-bearing file and expects red), and no file carries a header that
  contradicts the notices. `NOTICE` lists the covered files explicitly. The bare pattern `Copyright|\(c\)|©` is too loose (it
  matches `function(c)` and `kCopyright`, and flagged over 200 files in the vendored tree), which is why the pattern above needs a
  year after the marker; the twelve files are the nine third-party files plus `lunacolors.lua`, `tests/unit-lua/luaunit.lua` and
  the Lua-derived `lang-lua.js` and `prettify.js` (verified against the vendored tree; confirm the count at the pinned Q1 commit).
- [x] `scripts/split-trees --out <dir>`: phase 1 of the publish job (plan 01b), shared by CI and by 07.1 step 1 (which needs split refs before any release exists). It asserts the pinned `git-filter-repo` by build id and names the branches it creates; landing step 4\'s "the six split ids equal the ones plan 07.2 pulled" (the Gate 4 evidence) holds only if both sides split with the same build.
- [x] The README states the pins (the Q1 commit, the pandoc versions each consumer targets) and the
  update procedure, and links `CONTRACT.md`; this plan creates `CONTRACT.md` as a stub (a title, "this document is a stub", and a link to `RELEASING.md`, which plan 01b writes), so the link resolves from the first commit (decision 105).
- [x] **`PINS.toml`** at the repo root records the facts the repo owns: the Q1 commit and the pandoc
  target versions. q2 and Q1 read it; neither owns it (see plan 02a, "Where the pins live"). One key set
  for both plans (the two plans had spelled it differently):

  ```toml
  schema = 1
  [quarto-cli]
  commit   = "4550edb47a9e666dfdb4cfa4e19ce96706a04899"   # all Q1 changes up to here are imported
  describe = "v1.12.4"                                    # informational, read by no check; `git describe --tags <commit>` output
  [pandoc]
  targets = ["3.13"]
  ```

  The pandoc-pin check ([plan 01b](01b-repo-machinery.md)) reads `pandoc.targets`, and the CI pandoc version reads it too, not a third
  hard-coded copy.
- [x] **Line endings.** The repo carries its own `.gitattributes` (Q1\'s `src/** text eol=lf` rewritten to the repo paths, since
  `git filter-repo` drops Q1\'s file). The mirrored trees hold no binaries (verified; two empty files only:
  `formats/pdf/pandoc/before-bib.tex` and `filters/layout/epub.lua`). A CI step (plan 01b) fails on any CR in the tree blobs (`git
  grep -I -l -P \'\\r$\' HEAD -- .`, which reads blob content; a working-tree grep on a Linux runner passes vacuously). The
  `scripts/ci/q1-params-<format>.b64` files and `emails.txt` need `eol=lf` too (`base64 -d` fails or yields a trailing CR on a
  CRLF checkout). The file also covers the repo\'s scripts (`* text=auto eol=lf`, plus explicit `*.b64 text eol=lf` and
  `scripts/ci/emails.txt text eol=lf` lines): in a `git -c core.autocrlf=true clone` without a `.gitattributes`, 308 of 316 files
  check out CRLF and every pandoc-pin comparison fails, and with only the tree rules the CI shell scripts check out CRLF and
  `bash` dies on `set -o pipefail` (verified on macOS; only Windows shows the runner side). Q1\'s own `src/** text eol=lf` does
  not cover `tests/unit-lua`, which is CRLF in such a checkout of Q1 today.

## Checklist

- [x] Record the Q1 head commit (plan 00 does this) and freeze it.
- [x] Prerequisites: `git filter-repo` and a fresh, full clone of quarto-cli (`git clone --bare --no-tags
  https://github.com/quarto-dev/quarto-cli q1full.git`), because the local `external-sources/quarto-cli` is a shallow clone (only
  63 commits reach `v1.11.6`), so neither it nor `git log --follow` there can show real history. That shallow checkout (the main
  repo\'s `/Users/gordon/src/q2/external-sources/quarto-cli`) serves only `git archive` and `cat-file`, never `filter-repo`. The
  pinned build is `git-filter-repo==2.47.0` (`uv tool install git-filter-repo==2.47.0`, since `pipx` is not installed here; `git
  filter-repo --version` prints `a40bce548d2c`; the Homebrew build prints another id and is not the pinned one).
- [x] Before the run, write `replace-message.txt` byte for byte from the four rules in "History hygiene" (rule 4\'s backslash lookbehind is the irreversible detail), and commit it as `scripts/replace-message.txt` in the first repo-native commit. The Q1 commit in the command and in `PINS.toml` is the one plan 00 recorded, not a value copied from this plan.
- [x] Run `git filter-repo` on that fresh clone (never in `external-sources/quarto-cli`). The command below ran green (verified;
  deterministic: two runs at `cda410214` gave tip `30bcb2c599951388bb14644514c48ecec2886fba`, 2,778 commits, tree equal to `git
  archive cda410214` of the six paths; the pin gives another tip and count). It selects the base commit as the only ref, because a full clone otherwise rewrites every branch
  (156 refs) and the tip is not the base, and the `--no-local --no-tags` clone lets `filter-repo` run without `--force`. Record
  the exact command in the README: it is the one irreversible input.

  ```bash
  git clone --bare --no-tags <full quarto-cli> q1full.git           # 127 s, 343 MB
  git clone --bare --no-local --no-tags -q q1full.git work.git
  cd work.git
  git branch -f base 4550edb47a9e666dfdb4cfa4e19ce96706a04899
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

  The callback order holds: the trailer survives the message rules intact (all 2,778 ids are real Q1 shas). The message rules live
  in the repo as `scripts/replace-message.txt`; `import-from-q1` (plan 01b) parses the same file instead of carrying its own copy
  (the `import-from-q1` prototype under `prototypes/` hard-codes rule 4 without the backslash in its lookbehind, so it would
  rewrite `\@ifundefined` differently from the seeded history; verified by reading). An import cannot rewrite abbreviated hashes
  the way `filter-repo` does, so the two paths share the message rules, not the whole rewrite.
- [x] Tag the base commit `q1/base` right after the run, as a lightweight tag (so `git rev-parse q1/base` and `git ls-remote origin refs/tags/q1/base` both print SEED-TIP, which plan 09 compares) (the clone is `--no-tags`, so no Q1 tag survives; this is the
  only `q1/*` tag), and copy `.git/filter-repo/commit-map` out of `work.git` before deleting it and commit it as `scripts/ci/commit-map` in the first repo-native commit (about 200 KB), because the publish job can attach only a file it can read; plan 01b\'s publish job attaches it to the `v0.1.0` GitHub Release.
- [x] Write `scripts/check-history` in its seeded mode and its mutation suite under `scripts/tests/` (the 31 mutations above exist
  only in scratch), plus its inputs: the email snapshot `scripts/ci/emails.txt` (generated from the run and reviewed) and the
  `@handle` allow-list `scripts/ci/allow-at.txt`. It needs a Q1 clone at the base. Plan 01b adds the second mode.
- [x] Inspect the result before any push: commit count, authors, size, no unrelated paths, the base
  commit matches the recorded Q1 commit, and `scripts/check-history` passes.
- [x] Add `LICENSE`, `NOTICE`, `README.md` (what the repo is, how q1 and q2 consume it, the pins, how to
  import from Q1, how to regenerate the pandoc-derived files at a bump), `PINS.toml`, `.gitattributes` and a `.gitignore` that lists `.cache/` (the
  blobless Q1 clone of `scripts/import-from-q1`, plan 01b) and `.worktrees/` (decision 93).
- [x] Write `scripts/split-trees --out <dir>` (test specification above), tests first: determinism in two fresh clones, one root per tree, the tip\'s tree equals the path\'s, the build-id assertion.
- [x] Build `q2-carry` as the per-row stack (above) from q2\'s tree after plan 00, and check that its tip tree equals q2\'s vendored tree except the four reference copies (decision 2), which the carry holds and q2 does not. The layouts differ (`filters/` against `resources/pandoc-filters/filters/`, `typst-template/` against `formats/typst/pandoc/quarto/`, `latex-template/` against `formats/pdf/pandoc/`), so write the layout map into the comparison, and add carry rows for q2\'s own files (`quarto2-shim.lua`, the probe, `crossref_numbering.lua`, `editorial-marks.typ`) so no q2-only file is missing. Derive every carry commit from main\'s files as plan 00 leaves them: the shim grew q2-only routing after the planning baseline, and rows 15 to 20 are new (decision 164). The carry is never pushed.
- [ ] (deferred to the owner, permission row 1; the gitleaks run it names is done) Create the private staging repo (same name, personal account) and push the real seeded history there, with the user\'s permission (a push needs it every time). Run
  gitleaks over the full staged history, the exact history to be pushed (decision 51); a finding in our commits is
  fixed before the public push, and one in the seeded Q1 history goes to the user. Plan 01b pushes the workflows and runs them.
- [ ] (local half done: the seeded history and the repository files are on `main` in `~/src/quarto-pandoc-resources`; the staging remote and push are deferred to the owner) Land the seeded history in the shared clone `~/src/quarto-pandoc-resources` (its `origin` is the public URL and its `main` is empty today: `git fetch --update-head-ok <work.git> <seeded branch>:main && git reset --hard main`, because a plain fetch refuses to update the checked-out unborn `main`), then add the staging remote and push under permission row 1 of plan 09: `gh repo create <user>/quarto-pandoc-resources --private`, `git remote add staging <url>`, `git push staging main:main refs/tags/q1/base` (the tag lets staging CI run `scripts/check-history`). The public repository already exists and is empty; the epic does not create it (decision 79). Record two SHAs: SEED-TIP (equal to `q1/base`) and MAIN-TIP (the tip of `main`, later than SEED-TIP because the repo-native files above are committed after the base); plan 09 compares `q1/base` with SEED-TIP only. Record the push (command and observed SHAs) under `## Row 1` in `09-evidence/permissions.md` (plan 09).
- [x] Run gitleaks 8.30.1 (`brew install gitleaks`) over the staged history: `gitleaks git --log-opts="--all" --no-banner .`, with the output saved as `09-evidence/gitleaks-<staging-sha>.txt`. A default run does not scan merge-commit combined diffs, so also run it once with the flag that includes them (check the flag against `gitleaks git --help`).
- [x] The pre-push irreversibles check (default branch `main`, the only tag before the first release is `q1/base` and points at the seeded tip, the README\'s `filter-repo` command equals the one run, the pinned build id) is specified in plan 09 and run just before the public push; record here the seeded tip SHA it compares against.
- [x] Record the repo tip SHA and the exact `filter-repo` command in this plan and note the commit in the epic (decision 61).

## Recorded values

| Name | Value | Command that produced it | SHA it ran on |
|---|---|---|---|
| SEED-TIP | `8762a612aa572a1cbca986ce78915f689c2ee450` | `git rev-parse q1/base` in the shared clone | quarto-cli `4550edb47` |
| MAIN-TIP | `458818a0b4bd86c6d9956498e351d25a5a2576f5` | `git rev-parse main` | repo `458818a` |
| CARRY-TIP | `c5685e93a9fdcbb1008eda5a71756700b557505e` (local branch `q2-carry`, 19 commits on MAIN-TIP, never pushed) | `git rev-parse q2-carry` | q2 `d70c038ec` |

The `filter-repo` command that ran is the one in the checklist below, with the pinned build (`git filter-repo --version` prints
`a40bce548d2c`), installed in a scratch virtual environment. The repository's `README.md` records it byte for byte, and
`scripts/replace-message.txt` holds the message rules.

## Evidence

All commands ran on 2026-12-22 in `~/src/quarto-pandoc-resources` (MAIN-TIP), and their output was inspected.

- **The run:** 2,782 commits (2,382 non-merge and 400 merge), 310 files at the tip, 3.86 MiB packed, 37 author and committer
  emails, the only tag `q1/base`.
- **Checker:** `scripts/check-history --q1 <full clone>` printed `seeded history: ok`.
- **Byte identity:** `diff -r` of `git archive 4550edb47` (the six paths, `src/resources/` removed) against `git archive q1/base`
  printed nothing (310 files).
- **Blame:** `git log --follow q1/base -- filters/crossref/crossref.lua` lists 78 commits, the oldest from 2020-11-27.
- **Split:** `scripts/split-trees --rev q1/base --out <dir>`, run twice, printed identical ids; file counts 221, 27, 8, 25, 24
  and 5.
- **Tests:** `python3 -m unittest discover -s scripts/tests` ran 49 tests, all passing. They were written first and failed for
  the missing scripts and files.
- **Carry:** the `filters/`, `pandoc/datadir/` and `formats/` trees of `q2-carry` against `resources/pandoc-filters` differ only
  in the four reference copies.
- **Secrets:** gitleaks 8.30.1, with and without merge diffs, found no leaks
  ([output](09-evidence/gitleaks-458818a0b.txt)).

## Decided

Choices the plan left open:

- **`commit-map`** holds the header and the 2,782 rewritten commits (228 KB). The 18,000 lines for commits that the path filter
  dropped are left out.
- **`check-history`** is Python, takes the quarto-cli checkout as `--q1` (default `.cache/q1.git`), and prints one `FAIL <rule>:`
  line per violation. It also compares the six tree ids at `q1/base` with quarto-cli's, which proves byte identity on every run.
  Its bare-reference rule skips `&#`, as the rewrite rule does.
- **`split-trees`** names its branches `split/<tree>` and takes `--rev` (default `HEAD`).
- **The license check** is a unit test (`scripts/tests/test_notices.py`), not a separate script.
- **`NOTICE`** lists the five Typst partials `template`, `typst-template`, `typst-show`, `biblio` and `definitions`; `page.typ`
  (2 matching lines of 20) is not listed. It says the pandoc-derived text is partly modified, which covers `hypersetup.latex`.
  `lunacolors.lua` is BSD-3-Clause (checked upstream, `Rosettea/Lunacolors`).
- **`LICENSE`** names Posit Software, PBC with no year.
- **`q2-carry`** has 18 row commits and one more. Row 17 is already gone from q2 (decision 168).

## Open notes for later plans

- **A q2 patch with no catalog row** (for plan [08a](08a-upstream-fixes.md)): `main.lua`'s `post-finalize` filter drops
  internal metadata from docx custom properties (GH #1650, q2 `75fa57dba`). It is the commit `carry(uncataloged)`, the tip of
  `q2-carry`. It needs a row and a Quarto 1 safety analysis (decision 164).
- **q2 changes to `resources/pandoc-filters` after `d70c038ec`** are not in `q2-carry`; plan [02a](02a-q2-consumes-repo.md) must
  add them before it pulls.

## Open design questions

- **Prototype sources are gone.** The `import-from-q1` prototype this plan cites, and the other three scratch prototypes plan 00 names, no longer exist on disk, and no `prototypes/` directory exists yet. Plan 01b rebuilds `import-from-q1` from its plan text; the user decides whether any copy survives elsewhere.
- **Pandoc-derived `hypersetup.latex`.** Once row 20 lands, `hypersetup.latex` is no longer byte-identical to pandoc\'s template in either tree; whether `NOTICE` and the notices check need different wording for it is the user\'s call.
- **Lost history for the moved files: accept the loss (decision 44).** `filter-repo --path` keeps only commits that touch the six
  paths, so `git log --follow` and `git blame` stop at the move for the 13 files first counted (22 by `--follow` over all 310
  files, about 15 real moves; the rest are artifacts on empty files). Measured, commit counts only: keeping the old paths with
  `--path` and `--path-rename` adds 45 commits for `lua/crossref/*` (2,778 to 2,823), 17 for `email.lua` and 16 for `luaunit.lua`,
  about 3 percent together; the four Typst partials crash `fast-import` on a path collision (old and new paths coexist at some
  commits) and would need a custom commit callback. The extra commits touch only the old files, so they are not "unrelated", but
  they would show files at paths that never existed in Q1 at those dates. The README states the loss and points to the
  `Quarto-CLI-Commit:` trailer, which finds the original commit in Q1 for blame.
- **The Q1 NOTICE gap and the relicense line (decision 50).** The repo\'s `NOTICE` is complete; Q1\'s `COPYRIGHT` exceptions are
  raised in the 07b conversation (plan 07.2, question 15); the README says nothing about the 2023-11-15 relicense.

Settled and written above or in plan 01b: owner-less reference rewrite and the Q1 trailer, no Q1 tags, `split/<release>/<tree>`
refs, release cadence, hybrid import ownership, and the private staging rehearsal. The review date and the rule that would relax
"Q1-safe" are in the epic (decision 11).

## Deferred to the owner

Permission row 1 of plan [09](09-gates-and-first-push.md). Plan [01b](01b-repo-machinery.md) needs the staging repo, so run this
before a worker starts 01b.

```bash
gh repo create gordonwoodhull/quarto-pandoc-resources --private
cd ~/src/quarto-pandoc-resources
git remote add staging https://github.com/gordonwoodhull/quarto-pandoc-resources.git
git push staging main:main refs/tags/q1/base
git ls-remote staging refs/heads/main refs/tags/q1/base
```

The last command must print MAIN-TIP for `main` and SEED-TIP for `q1/base`. Record the output under `## Row 1` in
`09-evidence/permissions.md`.
