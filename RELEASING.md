# Releasing

A release is `vMAJOR.MINOR.PATCH`, starting at `v0.1.0`, and never follows
quarto-cli's version numbers. Cut one when content changes:

| Change | Bump |
|---|---|
| Only an import from quarto-cli | PATCH |
| A seam, or a move of the quarto-cli base | MINOR |
| A break of [CONTRACT.md](CONTRACT.md), or a new `git-filter-repo` pin | MAJOR |

Published tags never move.

## Cut a release

1. Tag the green commit on `main` and push the tag:

   ```bash
   git tag vX.Y.Z main
   git push origin vX.Y.Z
   ```

2. Watch `publish-splits`. It runs CI on the commit, checks that the commit is
   on `main`, splits the six trees, checks every earlier release's split tags
   against a fresh split, pushes six tags in one atomic push, and creates the
   GitHub Release with `manifest.json` and `commit-map`.

3. Check that six tags exist:

   ```bash
   git ls-remote origin 'refs/tags/split/vX.Y.Z/*'
   ```

`manifest.json` is the record of a release. Release notes are only a rendering
of it, so no tool reads them.

## When something fails

- **A publish job fails:** re-run it. A tag that already has the same id is
  accepted, and the Release step updates the assets of an existing Release. A
  later release fails until the failed one has its six tags.
- **A release has a wrong tree:** do not delete or move it. Publish a new PATCH
  release, and say in the bad release's notes not to pull it. Hosts pull only
  `v*` tags and roll forward, as [CONTRACT.md](CONTRACT.md) describes.
- **A first publish on a new repository cannot be retried** by deleting and
  tagging again, because the ruleset forbids deleting `v*` and `split/**`. The
  repository admin has a bypass for this case.

Before the first release, check whether the organization makes releases
immutable, which could forbid adding an asset to a published Release.

## Changing the `git-filter-repo` pin

Split commit ids depend on the build. Before changing the pin, split every
published release with the new build in a scratch clone and compare the ids
with the published tags. If any differs, stop: the guard would fail every later
publish, so the owner has to decide what to do first.

## One import cycle from quarto-cli

1. On an up-to-date `main`, run `scripts/import-from-q1`. It creates
   `import/<sha>` and applies the patches. On a conflict, resolve it,
   `git add`, and run `scripts/import-from-q1 --continue` (or `--abort`).
   Commit any other fix as an ordinary commit after the import.
2. The pin advance is the last commit the script makes.
3. If the report lists a changed `param` key, recapture the four params blobs
   and commit them as ordinary commits:

   ```bash
   for f in typst html docx latex; do scripts/capture-q1-params $f --q1-root <checkout>; done
   ```

4. Push the branch with your own credentials and open the pull request, so
   that CI runs on it. Close any older open `import/*` pull request.
5. Merge by rebase. Never squash: a squash joins the trailers into one commit.
6. Cut the release. Nothing triggers it.

Use `git subtree pull` in the hosts for later releases; `re-add` is only for
a rebased history.

The weekly `import-dry-run` workflow keeps one rolling issue. GitHub disables
schedules after 60 days without repository activity, so run
`scripts/import-from-q1 --dry-run` by hand every quarter as well.

## Repository settings

Apply these to a new repository before its first tag. They do not carry over
from another repository. Set `R` to `owner/repo`.

```bash
gh api -X PATCH "repos/$R" -F allow_squash_merge=false -F has_issues=true

gh api -X PUT "repos/$R/actions/permissions" -F enabled=true -f allowed_actions=selected
gh api -X PUT "repos/$R/actions/permissions/selected-actions" \
  -F github_owned_allowed=true -F verified_allowed=false

# Published and base tags never move; the repository admin (role 5) may bypass.
gh api -X POST "repos/$R/rulesets" --input - <<'JSON'
{
  "name": "immutable tags",
  "target": "tag",
  "enforcement": "active",
  "bypass_actors": [{"actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always"}],
  "conditions": {"ref_name": {"include": ["refs/tags/v*", "refs/tags/split/**", "refs/tags/q1/**"], "exclude": []}},
  "rules": [{"type": "update"}, {"type": "deletion"}]
}
JSON

# One required check, `required`, which gathers the CI jobs.
gh api -X POST "repos/$R/rulesets" --input - <<'JSON'
{
  "name": "main is green",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [{"actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always"}],
  "conditions": {"ref_name": {"include": ["refs/heads/main"], "exclude": []}},
  "rules": [{"type": "required_status_checks", "parameters": {
    "strict_required_status_checks_policy": false,
    "required_status_checks": [{"context": "required"}]}}]
}
JSON
```

Read each ruleset back by id, because the list omits the rules:

```bash
for id in $(gh api "repos/$R/rulesets" --jq '.[].id'); do
  gh api "repos/$R/rulesets/$id" --jq '{target, enforcement,
    refs: .conditions.ref_name.include, rules: [.rules[].type], bypass_actors}'
done
gh api "repos/$R" --jq '{allow_squash_merge, has_issues}'
```

The workflows pin every action to a commit and use only GitHub's own actions.
They use no secrets.
