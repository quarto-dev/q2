---
title: 'QPR permission rows: evidence'
description: 'The command, output and SHAs of each owner-run permission row of plan 09.'
status: draft
---

One section per permission row, filled in after the owner has run it (plan 09).

## Row 1

The owner approved, and a worker ran, on 2026-12-22 in `~/src/quarto-pandoc-resources`:

```bash
git merge --ff-only plan/1b
gh repo create gordonwoodhull/quarto-pandoc-resources --private
git remote add staging https://github.com/gordonwoodhull/quarto-pandoc-resources.git
git push staging main:main refs/tags/q1/base
git ls-remote staging
```

Observed: `main` at `224ed01962c67057be727139df6f34ca73de994d` (this push already carried the 01b workflows, so `main` is past the
MAIN-TIP `458818a0b` of plan 01a), and `q1/base` at `8762a612aa572a1cbca986ce78915f689c2ee450`, which equals SEED-TIP. The
repository is private.

## Row 2

### Plan 1b

See [gate2-runs-1b-e3018a1be.json](gate2-runs-1b-e3018a1be.json) and the logs beside it.

The push of row 1 started no run, because Actions was disabled for the account; the owner enabled it. Then, each on the owner's
go-ahead:

```bash
git push staging main:main                             # fc5aac4: publish-splits can be started by hand
gh workflow run import-dry-run.yml -R gordonwoodhull/quarto-pandoc-resources
git push staging main:main                             # e3018a1be: fixes the failures of the first run
```

Observed: `main` at `e3018a1beda7b89d7669bfea8181c2b3545aecb1`.

### Plan 7.1

Pushed by the owner's session on 2026-12-22 during plan 7.1 (the harness and the four Quarto 1 params blobs), to the private staging repo. The staging `main` was `e3018a1` (plan 1b's tip), an ancestor of the pushed tip, so the push was a fast-forward.

```bash
cd ~/src/quarto-pandoc-resources
git push staging main:main
#    e3018a1..af41b1e  main -> main
git ls-remote staging refs/heads/main
# af41b1ede51918a81d154db8968d1fc2b8c8fa50  refs/heads/main
```

- SHA required: the local `main` tip, `af41b1ede51918a81d154db8968d1fc2b8c8fa50`.
- SHA observed on staging: `af41b1ede51918a81d154db8968d1fc2b8c8fa50`.
- Plan 1b's pushes are above and under "Row 2b"; plan 1c appends its own here.

### Plans 05, 1c and 7.3

The owner approved on 2026-12-23, and the worker of plan 7.3 ran it:

```bash
cd ~/src/quarto-pandoc-resources
git push staging main:main
#    6a4d6a9f..a7065a99  main -> main
git ls-remote staging refs/heads/main
# a7065a991e656cee7567ca8551c5faff4548ffdb  refs/heads/main
```

The push started run `51277427553` (`publish-splits`), which succeeded: `lua`, `scripts`, `windows`, `identity`, `history`,
`required` and `publish` green; `contract` and `windows-loader` red, as plan 1c expects until the seam work.

### Plan 3a

The owner approved each of the three actions on 2026-12-23, and the worker of plan 3a ran them:

```bash
cd ~/src/quarto-pandoc-resources
git push staging main:main
#    a7065a99..45b6aa73  main -> main
gh workflow run import-dry-run.yml -R gordonwoodhull/quarto-pandoc-resources
git push staging main:main
#    45b6aa73..1489dd51  main -> main
git ls-remote staging refs/heads/main
# 1489dd51d370251e012cf5aa29c93f1461ce702e  refs/heads/main
```

- Run `51363932479` (`publish-splits`, `45b6aa73`) failed: `windows-loader` crashed, because the loader tests called
  `os.tmpname()`, which overflows its buffer inside pandoc on Windows. `1489dd51` changes the two test files.
- Run `51364378826` (`import-dry-run`, `45b6aa73`) succeeded.
- Run `51364863436` (`publish-splits`, `1489dd51`) succeeded in every job, `identity`, `contract` and
  `windows-loader` included, and published.

The runs and logs: [gate2-runs-3a-1489dd51.json](gate2-runs-3a-1489dd51.json) and
[gate2-logs-3a-1489dd51.txt](gate2-logs-3a-1489dd51.txt).

## Row 2b

The owner approved on 2026-12-22: apply the settings of `RELEASING.md` to staging, push the tag `v0.0.0-rehearsal`, then delete
the release, the tag and its split tags.

The "Repository settings" block, with `R=gordonwoodhull/quarto-pandoc-resources`:

- Applied: squash merging off, Issues on, and `allowed_actions: selected` with only GitHub's own actions.
- Refused: both rulesets, with HTTP 403 `Upgrade to GitHub Pro or make this repository public to enable this feature.` This is a
  known difference from the public repository (row 4), so the tag protection and the required check are not rehearsed.

First rehearsal:

```bash
git tag v0.0.0-rehearsal main            # af41b1e, with plan 7.1's two commits, already on staging
git push staging v0.0.0-rehearsal        # run 51242345606
git push staging :refs/tags/v0.0.0-rehearsal
git tag -d v0.0.0-rehearsal
```

Run `51242345606` failed in `ci / scripts`, so `publish` was skipped and no release or split tag existed. The failing test took a
PNG fixture for a text file with CR LF.

Second rehearsal, on the owner's further approval of 2026-12-22 (push the fix, rehearse again, delete what it published):

```bash
git push staging main:main                      # 6a4d6a9, run 51244430357, green
git tag v0.0.0-rehearsal main
git push staging v0.0.0-rehearsal               # run 51252904261, green
gh release delete v0.0.0-rehearsal -R gordonwoodhull/quarto-pandoc-resources --yes
git push staging --delete refs/tags/v0.0.0-rehearsal <the six refs/tags/split/v0.0.0-rehearsal/* refs>
git tag -d v0.0.0-rehearsal
```

Observed: the publish job pushed six `split/v0.0.0-rehearsal/*` tags and created a Release with `manifest.json` (schema 1,
`root_tree` and all six tree ids equal to the commit's) and `commit-map`. After the deletions, `git ls-remote staging` lists
`main`, the six `split/*` branches and `q1/base` only, and there is no Release. No ruleset existed, so no bypass was needed.
The runs are in [gate2-runs-1b-6a4d6a9f0.json](gate2-runs-1b-6a4d6a9f0.json).
