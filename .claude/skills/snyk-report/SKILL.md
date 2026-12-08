---
name: snyk-report
description: Investigate what a Snyk PR check flagged on a q2 PR and write a local Markdown report (new issues, severity, dependency path, fix availability) that can be posted as a PR comment or committed. Use when the user pastes a posit-snyk-bot "Snyk checks have failed" comment or app.snyk.io pr-check link, or asks what Snyk found on PR N. Invoke as /snyk-report <PR#>. Needs no Snyk web access, only the Snyk CLI.
---

# snyk-report: reproduce a Snyk PR check locally

The bot's comment links to `app.snyk.io/.../pr-check/<uuid>` pages that need an
SSO login and have no public API (checked 2026-12: no REST/v1 endpoint returns
PR-check results). Instead, this skill re-runs the same Open Source scan with
the Snyk CLI on the PR head and base and diffs them, then enriches each new
issue from the public `security.snyk.io/vuln/<id>` page.

## Prerequisites (the script checks these and stops if missing)

- `snyk` CLI, authenticated: `brew install snyk-cli`, then `snyk auth`
  (SSO browser flow; the user must type `! snyk auth` themselves).
- `uv`: **required.** Without it Snyk silently skips `uv.lock`, so Python
  issues (e.g. pillow via matplotlib on PR #1486) vanish from the diff.
- `gh`, authenticated.

Any other missing tool can hide a whole ecosystem the same way. The report's
"Coverage notes" lists every project the CLI could not scan; read it, and if a
skipped manifest looks like one the platform would scan, say so to the user.

## Workflow

1. Read the bot comment for the expected counts:
   `gh api repos/quarto-dev/q2/issues/<PR>/comments --jq '.[] | select(.user.login=="posit-snyk-bot") | .body'`
   The `refs=` in its links is the head commit that was scanned.
2. From the repo root run
   `python3 .claude/skills/snyk-report/snyk_diff.py <PR> --publish`.
   It scans head and base in throwaway `.worktrees/snyk-<PR>-{head,base}`
   (removed afterwards; `--keep` retains them), takes minutes, and writes
   `claude-notes/snyk/pr-<PR>.md`. Drop `--publish` if the user wants the
   report kept local.
3. Compare "new issues" with the bot's counts. If they disagree, say so and
   investigate before reporting; do not present the local result as the
   platform's. Run without `--publish` first when you expect a mismatch, then
   publish once you've explained it.
4. `--publish` decides where the report goes, from the `gh` user's access:
   - **WRITE/MAINTAIN/ADMIN on the repo and the PR is not from a fork:** commits
     `claude-notes/snyk/pr-<PR>.md` to the PR's branch and pushes it, then
     checks the remote tip matches (a new commit re-triggers CI and Snyk).
   - **Otherwise** (read-only access, or a fork PR): posts the report as a PR
     comment.
   - **A push that fails** (e.g. branch protection) falls back to the comment.
   Tell the user which happened. This push is the one the user has
   pre-authorized for this skill; it does not extend to any other push.

## Known limits

- **Rust/Cargo is not scanned**, by the CLI or by Snyk's platform (`snyk test`
  and SCM import don't support Cargo; only `snyk sbom test` and the API do).
  Don't claim Rust crates are clean.
- npm projects with a `package.json` but no lockfile
  (`vscode-sync-experiment`, `crates/tree-sitter-doctemplate/grammar`) fail in
  the CLI without `node_modules`.
- A local scan can differ from the platform's (different resolution, policies,
  ignores). The report says so; keep that caveat when posting.
