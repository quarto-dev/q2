---
title: '01b - Repo CI, split publishing and Q1 import'
date: 2026-12-01
description: 'Builds the quarto-pandoc-resources repo''s automation: the CI workflows and their expected-red jobs, per-tree split publishing with a manifest asset, the weekly dry run and the import script, release and rollback procedures, the tag ruleset, and the private-staging rehearsal of all of it.'
status: done
id: "1b"
depends-on: ["1a"]
files:
  # in the quarto-pandoc-resources repo
  - .github/workflows/ci.yml
  - .github/workflows/publish-splits.yml
  - .github/workflows/import-dry-run.yml
  - .github/workflows/q1-differential-scheduled.yml
  - RELEASING.md
  - CONTRACT.md
  - scripts/import-from-q1
  - scripts/check-history
  - scripts/regenerate-templates
  - scripts/make-manifest
  - scripts/verify-q1-subtrees
  - scripts/ci/q1-declared-partials.txt
  - scripts/tests/
  # in q2
  - claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/permissions.md
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** `quarto-dev/quarto-pandoc-resources` (private staging repo first; the public repo is plan 09), and q2 (appends its run ids to `09-evidence/` on the development branch)
**Starts when done:** [01a](01a-repo-seed.md)
**Blocks:** [01c](01c-identity-job.md), [05](05-bundle-splitting.md), [07.3](07.3-q1-revert-rehearsal.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [1a](01a-repo-seed.md): the seeded staging repo and the seeded mode of `scripts/check-history`.

## Done when

every workflow in the inventory below is in the staging repo and is either green or red with its recorded expected message; a throwaway-tag rehearsal on the staging repo (with the same ruleset and required-check names) publishes six `split/<release>/<tree>` tags, the `manifest.json` asset and `commit-map`; `scripts/verify-q1-subtrees`, `scripts/import-from-q1`, `scripts/regenerate-templates` and the second mode of `scripts/check-history` pass their tests; `RELEASING.md` is written; and the plan records the staging repo SHA, the run ids and the exported logs (the evidence file that plan 09 specifies), per decision 61.

Dependents rely on: plan [1c](01c-identity-job.md), the repo workflows and the luaunit runner in the staging repo; plan [5](05-bundle-splitting.md), the luaunit runner; plan [9](09-gates-and-first-push.md), the repo machinery and its recorded run ids.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 11: Seams land in the shared repo; every change there is shown Q1-safe by a luaunit test or a differential fixture, or is declared and allow-listed (decision 164).
- 21: CI.
- 38: Per-tree splits are published with `git filter-repo --subdirectory-filter`, not `git subtree split`.
- 39: q2\'s staleness alarm is a gate before the first public push, and it lands early on q2\'s `main`.
- 51: Gitleaks runs over the full staged history in the private staging rehearsal.
- 52: A Typst partial the repo adds is a declared Q1 change, enforced in CI.
- 54: The registry rejects `filter` and `filters` on a default-group spec.
- 57: A release publishes its split tags only from a green commit on `main`.
- 58: The user opens each import PR locally.
- 59: The repo ships a Q1-side subtree check.
- 61: Gate evidence is bound to commits.
- 67: The Q1 params blobs are captured in 07.1, not in plan 00.
- 68: Windows and second-machine checks.
- 71: Staging stays until the q2 PR merges, and its evidence is exported.
- 72: The release manifest is a `manifest.json` asset.
- 80: `RELEASING.md` carries the ruleset and settings payload.
- 96: A pull is checked against the release, and a human reads it first.
- 117: Plan [07.3](07.3-q1-revert-rehearsal.md) rehearses the Q1 revert and writes the rollback commands into the runbook.
- 136: Process gaps in plans 01b, 02a, 02b and 03a.
- 145: The documents the epic leaves behind stand without the epic.

## Overview

Plan 01a seeded the history and fixed the things that cannot change after the first push. This plan builds what
runs on top of it: publishing the six per-tree split branches and tags that Quarto 1\'s subtrees pull
(plan 07.2), tracking Quarto 1 until it adopts the repo, the CI inventory, the release procedure and the
rehearsal of all of it in the private staging repo. The Q1 default-list identity job and the `param()` guard are
[plan 01c](01c-identity-job.md); they need the blobs that [plan 07.1](07.1-null-seam-rehearsal.md) captures.

## Publishing the per-tree splits (for Quarto 1\'s subtrees)

Quarto 1 takes each tree as a subtree at its existing prefix (plan 07.2), and `git subtree` needs a branch whose root is the tree.
The repo\'s CI publishes, on every push to `main` and on every release tag, one split branch per tree, `split/<tree>`, made with
`git filter-repo --subdirectory-filter <tree>` in a fresh bare clone (decision 38; `git subtree split` also works but took 6.3 min
for six trees and gave two roots and 2,769 commits on the beamer branch, against about 6 s, one root and 17 commits), and a split
tag per release, `split/<release>/<tree>` (a plain `<release>/<tree>` cannot exist beside a `<release>` tag, because git refs form
a path tree; verified), so Q1 can pull all trees from one release. The `<tree>` slug is the tree\'s Q1 path, so Q1\'s rows, q2\'s
xtask and the registry derive names from one table. Real pulls pin to the tags; the `split/<tree>` branches serve a row that wants
to float. Verified in scratch repos: the split is deterministic (re-splitting gave the same commit id, in two fresh clones), it is
append-only when `main` grows (the split of `base~40` is an ancestor of the split of `base`, for two trees), the tip tree equals
`main`\'s, and `git subtree add` and `pull` at nested prefixes leave sibling files untouched; with `git subtree split`, a tree a
commit did not touch also got no new split commit, and with `filter-repo` the second root and the noise are gone. Split ids depend
on the `git-filter-repo` version (verified: splitting the same history with 2.47.0, 2.45.0 and 2.38.0 gave equal tips for four
trees but different ones for `formats/pdf/pandoc` and `formats/beamer/pandoc`, 73 against 72 and 17 against 16 commits; the
2,778-commit seed rewrite gave the same tip under all three). The beamer difference is not only in ids: the 2.45.0 split of
`v0.2.1` has 4 files where 2.47.0 and the repo have 24 (spike item 7; verified). Q1\'s julia-engine squash commit `8e79b8072`
becomes an empty-tree commit in the split, and 2.45.0 prunes the merge that restores the tree after it (`f58a5d4` in 2.47.0\'s
output), so the Pandoc 3.13 commit lands on an empty tree; the pdf tree came out equal. Pulled into a Q1 root, that split deletes
20 files with no conflict (plan 07.2). So CI pins it (`git-filter-repo==2.47.0`, on PyPI, verified) and checks the pin by
comparing the build id that `git filter-repo --version` prints (`a40bce548d2c` for the PyPI 2.47.0; 2.45.0 prints `eb5179299436`;
the Homebrew build prints another id and gives equal output). Each release also re-splits the previous release in a fresh clone
and fails if any published `split/<release>/<tree>` tag differs, or if a published release lacks any of its six split tags (a
guard that skips a missing tag, as the prototype `resplit-guard.sh` does, never trips on a half-published release); published tags
never move. The publish job splits from the commit that triggered it (`$GITHUB_SHA`, as a branch in the fresh clone), not from
`--refs main`: on a tag event `actions/checkout` leaves a detached HEAD with no local `main`, and `filter-repo --refs main` then
fails (verified by simulating that checkout), and a tag event must not rewind `split/<tree>`.

On a tag event the publish job first checks `git merge-base --is-ancestor $GITHUB_SHA origin/main` and `needs` the CI workflow
(called through `workflow_call`) to pass on that commit, because the tags it pushes never move (decision 57). The publish job runs
in two phases. Phase 1 is `scripts/split-trees` (plan 01a): it splits all six trees into one local bare repository and asserts,
per tree, that the tip\'s tree equals `<commit>:<tree>` (this catches a wrong tree on a release\'s first publication, which no
re-split comparison can), that the history has one root, and that the tip has a parent (plan 07.2\'s `FETCH_HEAD^` trap). Phase 2
pushes all six refs with one `git push --atomic`, so a failure publishes none of them. It pushes to an explicit URL,
`https://x-access-token:${GITHUB_TOKEN}@github.com/${GITHUB_REPOSITORY}.git`: inside the fresh bare clone `origin` is the
runner\'s workspace, so a `push origin` never reaches GitHub (verified by reading the prototype `split.sh`, which was only
exercised against a local bare remote). After pushing, the job runs `git ls-remote` on that URL and fails unless every pushed ref
equals its local tip. Its concurrency group is `publish-splits-${{ github.ref }}`: a single group keeps only one pending run, so a
branch push queued behind a tag push could cancel the tag\'s publication (inferred from GitHub\'s documented concurrency
behavior). A re-run of a failed job is safe, because an existing tag with the same id is accepted; the release step creates the
Release when it is absent and otherwise uploads `manifest.json` and `commit-map` with `gh release upload --clobber` (`gh release
create` fails when the Release exists). Check the organization's immutable-releases setting before the first public run, since
that setting can forbid adding an asset to a published Release (inferred, not tested; decision 57).

**The release manifest is a release asset (decision 72).** A release is recorded as a GitHub Release
that carries a schema-versioned `manifest.json` asset, uploaded by the publish job; the release notes are a
rendering of that file, never the other way round, because an edit to the notes or a template change would break a
parser of human text silently. This plan fixes the shape (it is the first definition):

```json
{
  "schema": 1,
  "release": "v0.1.0",
  "commit": "<the release commit>",
  "root_tree": "<tree id of the release commit; q2's pull compares it with <tag>^{tree}>",
  "trees": {
    "filters": { "split": "<split commit id>", "tree": "<tree id>" },
    "formats/typst/pandoc/quarto": { "split": "...", "tree": "..." }
  }
}
```

with one entry per tree (all six), keyed by the tree\'s Q1 path. A consumer can check that every prefix came from one
release without fetching the splits (plan 07.2, `scripts/verify-q1-subtrees` below). `commit-map` is already a release
asset, so the mechanism exists. Plan 01a\'s checklist copies `commit-map` out of the seed; the publish job attaches it to the
`v0.1.0` Release.

**Releases** are `vMAJOR.MINOR.PATCH`, immutable, starting at `v0.1.0`, and never mirror Q1\'s version
numbers. A release is cut when content changes, not per Q1 release (four of Q1\'s last ten releases touched
none of the six paths): PATCH for an import-only change, MINOR for a seam or a base advance, MAJOR for a contract break or a `git-filter-repo` pin bump (decision 57). The Q1 commit and its `describe` are recorded in `PINS.toml`, not in the tag name.

## Tracking Quarto 1 until it adopts the repo

Until Q1 takes the repo, Q1 keeps changing the six paths and the repo is downstream. A documented
script, `scripts/import-from-q1`, takes `git format-patch --no-merges` of the six paths between the
recorded Q1 pin and the new one, rewrites only the header lines (`diff --git`, `---`, `+++`, rename and
copy lines) from `src/resources/` to the repo\'s root-relative layout (`tests/unit-lua` keeps its
path), rewrites each patch\'s message and adds the trailer (see "History hygiene" in [plan 01a](01a-repo-seed.md)), so it builds its own mbox
from the patches instead of piping `git format-patch` output straight in, applies it with one
`git am --3way --keep-non-patch`, and advances the pin in `PINS.toml`. It applies patches and
never mirrors, so repo-only files survive. It is frozen from plan 00 until the first push. Re-running
`filter-repo` after the first push is not an option, because the history is public.

**Who runs it: a hybrid.** A scheduled workflow in the repo runs `import-from-q1 --dry-run` weekly against Q1\'s `main`; on a
conflict it updates one rolling issue (never one issue per week) naming the failing patch. A real import PR (`import/<sha>`,
against the latest Q1 release tag reachable from `main`) is opened monthly or on demand, so the review load is about one PR a
month, not up to 38 a year. The user opens it locally, running `import-from-q1` and pushing the branch with their own credentials
(decision 58): a PR created with `GITHUB_TOKEN` would trigger no CI, and a conflict needs a person. A new import PR closes any
older open `import/*` PR. Two facts shape this: a public repo\'s scheduled workflows are disabled after 60 days without repository
activity (inferred from GitHub\'s documentation), so q2\'s nightly check also warns when its pinned Q1 commit is more than 10
six-path Q1 commits behind (plan 02b); and when Q1 never adopts the repo, the person paged on a conflict is the user, not Q1
(about one hand-resolved batch every 5 to 6 weeks, inferred; 32 percent of last year\'s six-path commits touched files the seams
or patches also edit). Measured on real ranges: by region overlap with the seam, 31 percent of the 16 commits from v1.11.6 to the
base, 25 percent of the 48 from v1.10.0, 24 percent of the 117 in the last year. The real `import-from-q1` over those 16 on the
v1.11.6 seam (spike item 7; verified) stops on 3 conflicts, all in `main.lua` (`c1800b927`, `150f9c9cb`, `e92eb441b`), and makes
**one silent wrong merge**: the definition-list commit (`4b29a1024`) applies cleanly and adds its entry in Q1\'s old `filter =
<call>` shape inside the seam\'s `quarto_ast_pipeline_specs()`, and `luac -p` and the loader accept it. Git is therefore not the
safety net for the default list. The default-list identity check (plan 01c), which runs on every `import/*` PR, catches entries a
conflict resolution loses (keeping the seam side of the three conflicts dropped `pre-citation-title`, `post-render-docx-fixups`
and `finalize-section-ids`, flagged in typst, html, docx and latex), but it does **not** catch the wrong shape: the registry falls
back to `spec.filter` when `make` is absent, so the dumped entry equals Q1\'s. Decision 54 closes that gap: the registry rejects
`filter` on a default-group spec, so the loader aborts, the dump is empty and the identity check fails, naming the entry. The
import report also prints, per imported commit, the non-six-path files it dropped (TypeScript, tests, news: 19 percent of six-path
commits touched Q1 TypeScript outside `resources/`), and a CI step on `import/*` PRs diffs the set of `param("...")` keys and
`import()` lines against the base, so a Q1 change that needs a host-side change fails loudly instead of landing silently (plan 01c
adds the guard that also compares the keys against the recaptured blobs). `--dry-run` must run the pandoc-pin warning and the
`param()`/`import()` key diff before it returns: a dry run that returns at "dry run: applies cleanly" first prints neither in the
weekly job, while a real import over the same range prints the pin warning for the `configuration` bump `84c49163f` (verified).
`--dry-run --keep-worktree <dir>` leaves the patched tree in place, so the weekly job runs the identity check on it against the
import\'s `--to` commit (the pin has not advanced in a dry run). The script\'s exit codes separate the outcomes: 0 clean, 1 a
patch does not apply, 2 a refusal (dirty tree, wrong branch, evil merge), 3 an infrastructure failure (clone, fetch), 4 the guard
of plan 01c finds a `param()` read the recorded blobs lack (returned by the identity job, not by the import script). Each exit
prints its next step: 1 `patch for <sha> does not apply; see the rolling issue`; 2 `refused: <reason>; <how to clean>`; 3
`infrastructure failure; rerun`. The workflow files or updates the rolling issue for 1 and 2 only (4 makes the issue say
"recapture"); 3 fails the run without touching the issue. The report\'s first line is stable, `FAILING: <q1 sha> <subject>` from
`git am`\'s "Patch failed at" line, and the issue is commented on only when that line changes (comparing the first three lines
would comment every week, because they carry commit counts). The rolling issue is created, not only commented on: create the label
if missing, open the issue when none is open, and close it when a dry run is clean again (a stub-`gh` run of that sequence passed;
the real API calls are untested). Every job that commits (`git am`, the `PINS.toml` advance) first sets the committer to
`github-actions[bot]` (`41898282+github-actions[bot]@users.noreply.github.com`): a fresh runner has no identity, so `git am` would
fail and the dry run would report a false conflict every week.

Interface (prototyped in a scratch repo; the prototype applied the 16 Q1 commits between v1.11.6 and `cda410214` cleanly and the
six trees came out byte-identical to `git archive cda410214`):

```text
import-from-q1 [--to <ref>] [--from <sha>] [--q1 <path|url>] [--dry-run] [--continue|--abort]
  --from  default: PINS.toml [quarto-cli].commit
  --to    default: the latest Q1 release tag reachable from main; any ref is allowed
  --q1    default: a blobless cache clone at .cache/q1 (cloned on first use, fetched after)
```

It refuses a dirty tree or a branch not named `import/*` (except with `--dry-run`, which writes nothing and may run on `main`, as
the weekly job does) and creates `import/<to-short>`; it refuses to skip a **merge** commit that carries changes of its own,
meaning a non-empty combined diff (`git diff-tree -c`; `--no-merges` drops merges, and an evil-merge resolution would be lost).
Refusing on every merge touching the paths would refuse nearly every import: 1,390 merges up to the base touch them
(`--full-history`) and only 32 carry changes of their own (verified; the refusal fires on `467bf6b96`, a real evil merge). It
reports mixed commits (73 percent of Q1\'s six-path commits in the last year also touch other paths, whose hunks are dropped by
design; all 16 commits between v1.11.6 and the base did) and warns when an imported commit changes `configuration`\'s pandoc pin,
because `configuration` is a dropped file and the import advances the Q1 commit but not `pandoc.targets`; it stops at the first
conflict, leaving `git am` in progress (it must not keep going past a conflict); and a last commit advances `PINS.toml`, carrying
a `Quarto-CLI-Import-To:` trailer, never `Quarto-CLI-Commit:` (that trailer would duplicate the real commit\'s id for tooling that
maps trailers to commits). Imported messages get the same rewrite and trailer as the seeded history (see "History hygiene" in plan
01a). Verified on the 16 commits: they applied in one `git am`, and their messages, authors and dates equal the seeded history\'s
rewrites of the same commits; a forced conflict stops at the first failing patch, `--abort` restores the branch and `--continue`
finishes. `PINS.toml`\'s `describe` needs tags in the Q1 clone, so the cache clone keeps its tags (a `--no-tags` clone leaves
`describe` unchanged). A bare blobless clone of Q1 (`git clone --bare --filter=blob:none`, 26 MB, 3 s) supplies commit-level
statistics; `filter-repo` itself still needs a full clone.

## Rehearsal in a private staging repo

GitHub Actions cannot run on a repo that was never pushed, so "the repo\'s CI is green before the first push" cannot be met.
Instead, `quarto-pandoc-resources` is first created **private, with the same name, under the user\'s personal GitHub account**
(plan 01a pushes the seeded history), and plan 01b adds all the workflows. It rehearses: the history-hygiene check, the
split-publishing job (writes `split/*` branches and tags, needs `contents: write`, and one `filter-repo --subdirectory-filter` run
per tree over the full history, about 6 s for six trees locally), the pandoc-pin job, and the scheduled workflows. A private repo
rehearses CI, not how references show up publicly. The push needs the user\'s permission, as every push does.

**What the rehearsal adds (decision 71):**

- **Keep the staging repo until the q2 PR merges** (decision 71).  Its run logs and run ids are the evidence for Gates 2 and 4, and a private personal repo is unreadable to anyone else, so deleting it destroys the only record.
- **Record the evidence as a file** next to the plan: `gh run list -R <owner>/quarto-pandoc-resources --json databaseId,headSha,conclusion,workflowName` and the exported logs (`gh run view -R <owner>/quarto-pandoc-resources --log`), with the staging repo SHA (decision 61). The file lives in `claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/` (plan 09 reads it at the gates).
- **Rehearse a throwaway tag** in staging with the same tag ruleset and required-check names applied (a throwaway name such as `v0.0.0-rehearsal`; the staging repo\'s admin can delete it, which the public ruleset\'s `v*` deletion rule would forbid). Applying rulesets to a private repo may need a paid account plan (inferred); if staging cannot carry the ruleset, record that as a known difference below. The rehearsal checks that the publish job\'s `needs` on the CI workflow and its `merge-base --is-ancestor` check work for the first time against real refs on a repo with one `main` and a `workflow_call` CI.
- **The public push sends the same commit objects** that Gates 2 and 4 ran on: push the rehearsed local branch to the second remote. "Repeat the same filter-repo command" reproduces only the seeded part, not the commits added after it .
- **`RELEASING.md` states** that the public ruleset has an admin bypass for the releaser: the ruleset forbids deleting `v*` and `split/**` tags, so a failed first publish on the public repo cannot be retried by deleting and re-tagging without the bypass.

**Known differences between staging and the public repo** (inferred from GitHub behavior, not tested; the rehearsal cannot cover
them, so list them and re-check each when the public repo is created):

- the `quarto-dev` organization\'s default `GITHUB_TOKEN` permission and allowed-actions policy can cap the `contents: write` and `issues: write` the workflows declare, and the personal account mirrors neither;
- secret scanning and push protection apply on a public push and may reject seeded history, while staging may not have them on (gitleaks covers only part of this, and only in staging, decision 51);
- the tag ruleset forbids deleting `v*` and `split/**` tags, so a failed first publish needs the admin bypass (above);
- required-check names and rulesets "do not carry over" from staging to the public repo and must be applied there before the first tag.

## Test specification (first)

Checks the finished machinery must pass; write them as scripts or CI steps before the workflows are relied on.

- [x] **History hygiene, second mode of `scripts/check-history`.** `scripts/import-from-q1` applies the
  message rules to import commits (all 16 raw Q1 messages in that range would fail them; none fails after the
  rewrite), and a second mode of `scripts/check-history` checks the commits after `q1/base` in CI. It walks
  `git rev-list --reverse --topo-order --no-merges q1/base..HEAD` and classifies each commit by its trailers: an
  **import patch** has exactly one `Quarto-CLI-Commit:` trailer and touches only the six trees; a **pin advance** has
  one `Quarto-CLI-Import-To:` trailer, touches only `PINS.toml`, sets `[quarto-cli].commit` to its own trailer id, and
  its previous value equals the previous pin; a **repo-native** commit has neither trailer and may touch anything
  (conflict fixes between import patches are repo-native). The pin sequence is the `q1/base` trailer id followed by
  the `Import-To` ids in order, and each pin descends from the one before in the Q1 clone. For each pair of
  consecutive pins, the import patches between their advances, taken in order, carry exactly the ids of Q1\'s
  default-simplified `git rev-list --reverse --topo-order --no-merges <old>..<new> -- <paths>`, which is the
  script\'s own selection; an advance with no patches is allowed. The runner\'s git version is pinned, because
  `--topo-order` breaks ties differently across versions. The ids do not equal the `--full-history` set the seeded
  rule uses: that set adds the julia-engine squash commit `8e79b8072`, whose diff deletes all six trees. The message
  rules hold on import patches; on repo-native commits only the `@handle` and secret rules apply (they may cite this
  repo\'s own issues). Squash merging is disabled in the repository\'s settings, because a squash of an `import/*` PR
  joins many trailers into one commit; import PRs merge by rebase. The email snapshot stays a seeded-history rule,
  because an import brings new Q1 authors and its committer is whoever runs it. Mutation tests for this mode: two
  trailers on one patch, two patches swapped, a trailer id outside the Q1 range, an `Import-To` that differs from
  `PINS.toml`, a pin advance that also edits `README.md`, a bare `#N` in an import message, a squash-shaped commit,
  and a forged trailer on a repo-native commit.
- [x] **Typst-partial check (decision 52).** The check collects the partials that the repo\'s Typst templates reference (the
  `$<name>.typ()$` calls in every `.typ` file of the Typst template tree, as `template.typ` makes them today) and reads Q1\'s
  list from the blobless cache clone that `scripts/import-from-q1` keeps at `.cache/q1`: `git -C .cache/q1 show
  <PINS commit>:src/format/typst/format-typst.ts`, taking the `"<name>.typ"` string literals inside the `partials: [` array. It
  passes when every referenced partial is on that list or in `scripts/ci/q1-declared-partials.txt` (this item creates the file,
  empty), and it fails, naming the partial, otherwise. Mutation test: reference a dummy partial from a template, and the check
  fails; list it in the declared file, and it passes; remove both, and it passes. Until plan 08c adds `editorial-marks.typ` to
  the template tree and to the declared file in the same commit, nothing is declared and the check passes with the two lists equal.
- [x] **Pandoc-pin check.** The target set is the `pandoc.targets` list in `PINS.toml` (plan 01a). For each listed pandoc version,
  CI runs over an explicit partial list (including `document-metadata.latex`) and the reference copies: each partial that Q1
  copies unchanged from pandoc must equal `pandoc --print-default-data-file templates/<name>.latex`, `latex.template` must equal
  `pandoc -D latex`, and the beamer set likewise. The check names the consumer whose version drifts. A partial that is
  legitimately version-specific needs an explicit `skew` entry. Verified with pandoc 3.13 at both Q1 v1.11.6 and v1.12.3:
  `after-header-includes`, `fonts`, `hypersetup`, `font-settings`, `passoptions` and `document-metadata` are identical (beamer
  likewise, minus `document-metadata`), only the tweaked `common.latex` differs, `latex.template` equals `pandoc -D latex` and
  `beamer.template` equals `pandoc -D beamer`. Q1 pins 3.10 through v1.12.1 and 3.13 from v1.12.2 (verified, `configuration`, line
  16), so at Q1\'s head the targets agree and `pandoc.targets` has one entry for now; keep the list so the check survives the next
  skew.
- [ ] **`CONTRACT.md`, `filters/modules/profile_contract.lua` and the lock file `filters/modules/profile_contract.lock`** (plan 03a; plan 01a created the `CONTRACT.md` stub; this plan adds the Q1 pull runbook to it, and the release procedure lives only in `RELEASING.md`, which the stub links; decision 145): the host (only the pull runbook is added; the contract file and its guards are plan 03a's)
  contract in prose and as a machine-readable schema; CI fails when one changes without the other.
  The direction-2 guards (plan 03a) also run here.
- [x] luaunit: Q1\'s `tests/unit-lua` has **four** test files (`path`, `mediabag`, `typst-css`, `quarto-version-repr`). Three run
  with plain `pandoc lua` 3.13 and `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;` (verified: 2, 3 and 54
  tests, all passing, 0.3 s). The fourth is a filter, not a script: `pandoc lua` has no `--data-dir` option. Run it as
  `QUARTO_FILTER_PARAMS=<blob> QUARTO_SHARE_PATH=$PWD pandoc --data-dir pandoc/datadir -f markdown -t plain --lua-filter
  tests/unit-lua/quarto-version-repr.test.lua` on a one-line input, once for each of the four cases in Q1\'s
  `quarto-version-repr.test.ts` (verified). The fourth test needs a params blob, which plan 07.1 commits, so it is wired now and
  stays red (an expected-red record) until then.
- [x] **Split publishing.** A test re-splits each tree in a fresh clone and checks that the split is
  deterministic, that its tip tree equals the path\'s, that each tree\'s split has one root, that the previous
  release\'s split is an ancestor of the new one (append-only), and that every published
  `split/<release>/<tree>` tag equals a fresh re-split of that release (the guard against a tool-version change).
  The publish job also writes `manifest.json` (decision 72) and a test checks its schema version, that it lists all six trees keyed by Q1 path, that each entry\'s `tree` equals `<commit>:<tree>`, and that `root_tree` equals `<commit>^{tree}` (decision 96).
- [x] **Windows.** One `windows-latest` job in the repo\'s CI runs the no-profile loader luaunit test and `luac -p` on the trees
  (the loader builds a path from `PANDOC_SCRIPT_FILE`; Q1\'s own `import()` handles `[/\\]`), plus a test that the loader is
  silent on stderr when no profile is present. The job is wired now and is red until plan 03a lands the loader (plan 03a turns it
  green). Nothing else runs the loader on Windows: decision 68 runs only q2\'s profile path, as a manual dispatch on the q2 PR.

## Checklist

- [x] Add `scripts/import-from-q1` (the section above), tests first, on a toy Q1 repository fixture with one case per behavior:
  refusal of a dirty tree, of a branch not named `import/*` (`--dry-run` is exempt and may run on `main`) and of an evil merge; a
  stop at the first conflict, then `--continue` and `--abort`; `--dry-run` printing the pandoc-pin warning and the `param()` diff
  before it returns (a script that returns first is a ready failing case); `--keep-worktree`; the exit codes; and the committer
  identity. The rolling-issue script gets the same treatment against a stub `gh`.
- [x] Whoever imports a Q1 commit that adds a `param()` read recaptures the blob by running `scripts/capture-q1-params <format> --q1-root <q1 checkout>` (plan 07.1 writes it) and commits the new blob in the import PR; the import report\'s `param()` key diff flags the need and plan 01c\'s guard enforces it.
- [x] Write the second mode of `scripts/check-history` and its mutation tests (test specification above; the seeded mode is plan 01a).
- [x] Add `scripts/regenerate-templates <pandoc-version>`, owned by this repo. Scope (verified
  against Q1\'s `update-pandoc.ts`): only the `formats/pdf/pandoc` and `formats/beamer/pandoc`
  blocks, including `document-metadata.latex`. That file is **not** written by `update-pandoc.ts`
  (it lists `default.latex`, `common.latex` and four partials, the `[latexOutdir]` and `[beamerOutdir]` entries, lines 294 and 305 at the pin), so it is
  hand-maintained in Q1 today, and a script that copied Q1\'s list would miss it. The function in
  `update-pandoc.ts` also writes html, revealjs, jats, asciidoc and the typst top-level files
  (`typst.template`, `template.typst`), which are outside the mirrored trees and stay with Q1, so Q1
  would have to split that function (a note for the user\'s conversation, plan 07.2\'s 07b section). The script
  downloads pandoc\'s source archive (`github.com/jgm/pandoc/archive/refs/tags/<version>.zip`,
  `data/templates`), as Q1 does. Plan 02a holds the merged bump procedure. Done when running it at 3.13 on the base
  tree leaves `git diff --exit-code` clean.
- [x] Add CI: luaunit (four files, 0.3 s, verified); `luac -p` over every `.lua` file (0.25 s, verified); the bundle-chunk check (run green on staging, with the three expected-red jobs)
  over the eight filters `prepare-dist` inlines (`prepare-dist.ts:280-289`: `main`, `pagebreak`, `quarto-init`, `crossref`,
  `customwriter`, `qmd-reader`, `llms`, `leveloneanalysis`), replicating `buildFilter` and calling `load()` (0.3 s for `main`,
  verified; with the seam at Q1\'s head the spare locals are main 33, crossref 93, the others 188 to 200, equal to the real
  `prepare-dist` chunks, verified) (the one-marker-pair assertion on `main.lua` is a plan 07.2 check); the identity and contract
  tests (plan 01c; the classification test runs in q2\'s CI, decision 21); the Typst-partial check against Q1\'s staged list at
  the pin (decision 52); the direction-2 tests once plan 03a\'s contract lists the Q1 internals an overlay may rely on (they have
  no input before then); the pandoc-pin check (one pandoc install per target, about 10-20 s, inferred); a grep that Q1\'s default
  list never names a q2-only entry; the notices and line-ending checks; `scripts/check-history` in both modes (seeded history and
  import commits); the split publishing job with its tree assertion; the Windows luaunit job; and the weekly `import-from-q1
  --dry-run` workflow with its rolling issue. Q1 smoke tests are not run here; plan 07.2 does that locally. The proof that a repo
  change is safe for q2 is the q2 pull itself (plan 02a); a repo-side cross-repo trigger is not used. Jobs whose input comes from
  a later plan are wired now and expected red or skipped, each with its expected message as this item\'s done-condition: the
  identity job (plan 01c) until plans 05 and 03a land the loader, the contract and direction-2 jobs until plan 03a, the Windows
  loader job until plan 03a, and the Typst-partial check (vacuous until plan 08c). The workflow inventory:
  - Permissions: CI `contents: read`; the publish job `contents: write`; the weekly dry run `contents: read` only, writing its report as an artifact, and a second job (`needs:` the first, no checkout, `issues: write`) that files the rolling issue from the artifact, so no job holds an issues-scoped token while it runs patched or fetched Lua. Every action in the repo is pinned to a full commit SHA, jobs that do not push set `persist-credentials: false`, and the allowed-actions list sits in `RELEASING.md` next to the ruleset payload (decision 80). No secrets.
  - Tools: `fetch-depth: 0` with tags for history, publishing and the dry run; pandoc at each `pandoc.targets`
    version (the `.deb` from pandoc\'s releases); Lua 5.4 with `luac`; Python 3.11 or newer (`tomllib`);
    `git-filter-repo==2.47.0` through `pipx` or `setup-python` (a bare `pip install` may hit PEP 668 on
    ubuntu-24.04, inferred); a pinned git version; a blobless Q1 clone for history, identity and the dry run.
    Gitleaks runs in the staging rehearsal only (decision 51).
  - Repository settings: Issues on; squash merging off; a tag ruleset that forbids updating or deleting `v*`, `split/**` and `q1/**` tags (`check-history` scopes to
    `q1/base`, so a moved base would silently change what it checks) (the enforcement of "published tags never move"), with an admin bypass for the releaser (decision 71); required checks under stable names through one
    aggregate job, because the pandoc-pin matrix legs rename when `pandoc.targets` changes. The aggregate ignores the jobs on the expected-red list until plan 03a removes them from it, so the throwaway-tag rehearsal can publish (decision 136).
- [x] Name the workflow files and the release scripts: `ci.yml`, `publish-splits.yml`, `import-dry-run.yml` (plan 02b reads its runs) and `q1-differential-scheduled.yml` (committed disabled; the script it calls, `scripts/q1-differential`, lands in plan 07.1). Add `scripts/make-manifest` (builds `manifest.json`). The publish job creates the GitHub Release (`gh release create`) and attaches `manifest.json` and `scripts/ci/commit-map` (plan 01a commits it).
- [x] Write `RELEASING.md`: tag `vX.Y.Z` on `main`, watch the publish job, then `git ls-remote origin
  'refs/tags/split/vX.Y.Z/*'` lists six tags; a failed publish is re-run (idempotent); a release with a wrong tree
  is never deleted or moved, a new PATCH release replaces it and the bad release\'s notes say do not pull it (q2 pulls only `v*` tags and may downgrade to an older one). State that the ruleset has an admin bypass for the releaser, and that the `manifest.json` asset (the machine-readable record of a release; the release notes are only a rendering of it) and `commit-map` are attached to the Release. Bumping the `git-filter-repo` pin is a MAJOR release: before it, re-split every published release with the new build in a scratch clone; if any id
  differs, the bump needs the user\'s ruling, because the re-split guard would then fail on every later publish.
- [x] Add `scripts/verify-q1-subtrees` (decision 59), tests first against a scratch Q1 root with the six subtrees
  (the spike item 7 harness builds one): given a release, it reads the release\'s `manifest.json` asset (decision 72; `gh release download <tag> -p manifest.json`, or a local path for tests), not the release notes, and, in a Q1 checkout,
  checks that each prefix\'s `git rev-parse HEAD:<prefix>` equals the manifest\'s tree id, that all six rows record
  splits of that one release, and that each recorded split descends from the previous one. Failing cases: spike
  item 7\'s 2.45.0 beamer pull, a rollback to an older tag, and a pull of one row only. Add the Q1 pull runbook to
  `CONTRACT.md`: merge commits only, never rebase, all six rows from one tag, a rollback by the procedure plan 07.3 rehearses (decision 117; plan 07.3 writes the exact commands into this section, so leave a placeholder line that names it), then run the
  script.
- [x] Push the workflows to the private staging repo that plan 01a created, with the user\'s permission (permission row 2 of plan 09; record the push under `## Row 2` in `09-evidence/permissions.md`), and run each workflow once; record the result in this plan. Check that `git ls-remote` on the
  staging repo lists the six `split/*` branches after the publish job runs. Rehearse the throwaway tag (see the rehearsal section: ruleset, required-check names, `needs`, `merge-base --is-ancestor`), delete it with the admin bypass, and keep the staging repo (decision 71). Record the tag push and the ruleset commands under `## Row 2b` in `09-evidence/permissions.md`.
- [x] Export the run list and logs as the evidence file and record the staging repo SHA; the file lives in `claude-notes/plans/2026-11-19-quarto-pandoc-resources/09-evidence/`, and plan 09 says what each gate reads from it (decision 71).
- [ ] (plan 09's) At Gate 2, the staging repo is pushed again and its green run recorded: the substantive text (push the developed history to the staging repo again and record the green CI run with the repo SHA it ran on, decision 61: the public push must be that SHA, or Gates 2 and 4 re-run) is in plan 09; the first staging push of the workflows is the item above, when later jobs are still red.
- [ ] (the owner's) Put a quarterly manual `import-from-q1 --dry-run` on the user\'s calendar, independent of repository activity
  (decision 39; the weekly workflow is disabled after 60 days without activity, inferred from GitHub\'s documentation).
- [ ] **Sunset reminder (decision 11).** Put a calendar entry on the user\'s calendar for the review date in decision 11 (computed from the actual first-push date), and write a disabled `q1-differential-scheduled.yml` that the user enables at the review; it runs `scripts/q1-differential` (committed by plan 07.1, decision 67), which decision 11 says replaces the gate after the review date. The quarterly `import-from-q1 --dry-run` opens the q2 issue that prompts the decision, and the user decides. (the disabled workflow is written; the calendar entry is the owner's)
- [x] `RELEASING.md` carries the ruleset and settings payload (decision 80): the tag ruleset (target tag; include `refs/tags/v*`, `refs/tags/split/**` and `refs/tags/q1/**`; rules `update` and `deletion`; the repo-admin bypass), `gh api -X PATCH repos/quarto-dev/quarto-pandoc-resources -F allow_squash_merge=false -F has_issues=true`, the aggregate required-check name, and a read-back by ruleset id with the `jq` of plan 09's ruleset check (decision 80). Apply the same payload to the staging repo first (permission 2b of plan 09).
- [x] `RELEASING.md` also states the order of one Q1 import cycle: import patches, advance the pin, recapture the four blobs (`for f in typst html docx latex; do scripts/capture-q1-params $f --q1-root <checkout>; done`; the recapture commit is repo-native for `check-history`), open the import PR, merge it, then cut the release (the maintainer cuts it; nothing triggers it). Steady state uses `pull`, not `re-add` (`re-add` is for rebases). The weekly dry run opens an "import due" issue when the lag passes the 10-commit threshold of the staleness alarm, and the guard\'s failure (a `param()` read the blobs lack, exit code 4) makes the rolling issue say "recapture".
- [ ] (plan 09's) The repository settings are applied on the public repo before the first tag (Issues on, squash merging off, the tag ruleset with the admin bypass, the aggregate required check) and checked with `gh api`; the staging repo\'s settings do not carry over. The operation, with its permission, is in plan 09.
- [x] (under "Recorded values") Record the staging repo SHA and note the commit in the epic (decision 61).

## Progress

The machinery is on `main` of the shared repo and of the private staging repo. CI, split publishing, the import dry run and the
throwaway-tag rehearsal are green on staging. The items left unchecked belong to later plans or to the owner.

### Staging runs

Run ids and logs are in `09-evidence/`; the commands are in [permissions.md](09-evidence/permissions.md). All on 2026-12-22.

- **First run** (`51228029063`, `fc5aac4`): two real failures. The Windows runner has no `unzip`, and `publish` was skipped
  because the expected-red jobs failed the CI workflow that it needs.
- **Green run** (`51228359318`, `e3018a1be`): `lua`, `scripts`, `history`, `windows`, `required` and `publish` succeeded;
  `identity`, `contract` and `windows-loader` failed as expected. `git ls-remote staging` then listed the six `split/*` branches.
- **Import dry run** (`51228194989`, `fc5aac4`): both jobs succeeded, `CLEAN: 0 commits, 4550edb47..37ceb0860`. No issue was
  filed, so the issue's create and close calls are still untested on GitHub.
- **Not run:** `q1-differential-scheduled`, which is disabled.

The expected-red jobs carry `continue-on-error: true`; a test keeps that list and `EXPECTED_RED` equal. Plan 03a removes both.

- **Tag rehearsal** (row 2b): run `51242345606` failed because the autocrlf test of `test_notices.py` took the PNG fixture
  that plan 07.1 added for a CR LF text file. The test now asks git which files are text; it failed before the change, passes
  after it, and still reports 363 files when `.gitattributes` is removed. Runs `51244430357` (`main`) and `51252904261` (the
  tag) are green, with the same three expected-red jobs.
- **Known difference:** GitHub refused both rulesets on the private repo (HTTP 403, a paid plan is needed), so tag protection,
  the admin bypass and the required check are first exercised on the public repo (row 4).

## Recorded values

| Name | Value | Command that produced it | SHA it ran on |
|---|---|---|---|
| STAGING-SHA | `6a4d6a9f02dcadefeb0cb096a371ac6af852234c` | `git rev-parse main` | staging `main` |
| REHEARSAL-RUN | `51252904261` | `gh run list -R gordonwoodhull/quarto-pandoc-resources` | `6a4d6a9f0` |

## Evidence

All commands ran on 2026-12-22 in the shared repo at `224ed01` or its
predecessors on `plan/1b`, and their output was inspected.

- **Tests:** `python3 -m unittest discover -s scripts/tests` ran 93 tests, all
  passing, with the pinned `git-filter-repo` (`a40bce548d2c`) on `PATH`. The
  import and checker tests failed first for the missing script.
- **Real import:** from a tree holding Quarto 1 `v1.11.6`, `import-from-q1 --to
  v1.12.4` printed `CLEAN: 20 commits, 8680bd68d..4550edb47 (v1.12.4)`, warned
  about the pandoc pin (3.10 to 3.13) and listed two new `import` keys. All six
  trees then equaled those at `q1/base`.
- **Checker:** `check-history` printed `seeded history: ok`; `check-history
  --imports` on that import printed `imports: ok`.
- **Trees:** `check-bundle-chunks` (eight bundles), `check-trees`,
  `check-typst-partials`, `check-pandoc-pin` (3.13), `run-luaunit` (seven runs)
  and `luac -p` over every `.lua` file all passed.
- **Templates:** `regenerate-templates 3.13` left `formats/` unchanged.
- **Workflows:** `actionlint` reported nothing.
- **Not run when this section was written** (see "Staging runs"): any GitHub job, `verify-q1-subtrees` against a
  published release, and the `gh` calls of `RELEASING.md` and `rolling-issue`
  (the latter against a stub only).

## Decided

Choices the plan left open, or where the work departs from it:

- **First pin advance.** `PINS.toml` records `4550edb47` but the trailer of
  `q1/base` is `0f8bc6c0d`, the last commit on the six trees, so the rule "the
  pin sequence starts at the `q1/base` trailer" rejected the first real import.
  The first advance may start from a pin that descends from the trailer with no
  six-tree commit between them.
- **Import branch.** A real import runs on `main`, from which it creates
  `import/<sha>`, or on an existing `import/*` branch. Any other branch is
  refused.
- **Messages.** `git am` sees only each subject, and the script then rewrites
  each commit with its full message, because a `---` line in a body would
  truncate the message.
- **The fourth luaunit file is green now,** not expected red: its parameters are
  two keys that `scripts/run-luaunit` builds, as Quarto 1's own test does, so it
  needs no params blob.
- **CI layout.** `publish-splits.yml` calls `ci.yml` on `main` and on tags, so
  `ci.yml` skips pushes to `main`. One job installs every pandoc target, so no
  matrix renames a required check. The `history` job pins git through a
  container image digest; its git version differs from a developer's, which
  matters only if the two order an import differently.
- **Rehearsal tags.** `check-history` and `publish-splits` accept
  `vX.Y.Z-rehearsal`.
- **Unverified.** The ruleset bypass uses `actor_id` 5 for the repository admin
  role; read it back with the command in `RELEASING.md`.
- **Default-list grep.** `check-trees` fails on `quarto2`, `q2-` or `q2_` in
  `filters/main.lua`, outside comments.

## Deferred to the owner

No permission row of this plan is left. Two calendar entries are yours:

- [ ] Calendar: run `scripts/import-from-q1 --dry-run` quarterly (decision 39)
- [ ] Calendar: the review date of decision 11

