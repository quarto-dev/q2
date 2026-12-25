# Pulling quarto-pandoc-resources

`resources/pandoc-resources/` is a git subtree of
[quarto-pandoc-resources](https://github.com/quarto-dev/quarto-pandoc-resources):
the Quarto 1 Lua filters, the pandoc data directory and the Typst, LaTeX and
Beamer template partials, at Quarto 1's paths. Never edit it in q2. A change
belongs in that repository, then a pull. The files q2 adds to the share tree are
in `crates/quarto-core/filter-host/`, and each is listed in
`dev-docs/pandoc-resources-pins.toml`.

## Change a filter or template

1. In a clone of quarto-pandoc-resources, make the change on a branch. Quarto 1
   is meant to share these files, so keep its output unchanged, or declare the
   difference in `scripts/q1-differential-allowlist.txt`. See `CONTRACT.md`
   there.
2. To try it in q2 before it's released, pull your commit on a throwaway
   branch:

   ```bash
   cargo xtask pull-pandoc-resources pull --from <path-to-clone> --ref <sha>
   ```

3. Merge the change in quarto-pandoc-resources, then cut a release as
   `RELEASING.md` there describes.
4. In q2, pull the release tag. Don't commit the throwaway pull from step 2.

## Read the diff first

The tests execute the pulled Lua, so read it before you run any of them. After
the pull commit, whose first parent is the previous tip:

```bash
git diff HEAD^1 HEAD -- resources/pandoc-resources
```

`cargo xtask pull-pandoc-resources` ends with a manifest commit, so the pull
commit is `HEAD^` then: use `git diff HEAD~2 HEAD -- resources/pandoc-resources`.

## Pull

```bash
# A release (the normal case)
cargo xtask pull-pandoc-resources pull \
  --from https://github.com/quarto-dev/quarto-pandoc-resources --ref v0.2.0

# During development, a commit of a local clone
cargo xtask pull-pandoc-resources pull --from <path-to-clone> --ref <sha>
```

`pull` has no default `--from`. The form of `--ref` selects the policy:

- A `v*` tag must be at least v0.1.0, and its tree must equal the `root_tree` of
  the release's `manifest.json`, which is read with `gh release download`.
- A commit id needs a local clone and skips the manifest check.
- A branch name is refused. `add` alone takes one, from a local clone.

The command rewrites `dev-docs/pandoc-resources-pins.toml` and the version in
`resources/vendored.toml`, and prints the commands to run next.
Add `--dry-run` to see what a command would do.

## After the pull

1. If the repo's `PINS.toml` moved `quarto-cli.commit`, update `QUARTO_CLI_PIN`
   and `ROUTE_N_ARITY_RECORDED_AGAINST_PIN`, and check the arity table of the
   shim again. A test fails until `QUARTO_CLI_PIN` equals the commit in
   `PINS.toml`.
2. Run the rebuild chain the command printed. Each embed is a separate build
   step, so a plain `cargo build` leaves the preview, the MCP server and the docs
   mirror with the old filters. Afterward `q2 mcp --launcher-info` and
   `q2 docs llms --embed-info` each name the current commit with no `(dirty)`
   marker. `q2 preview` has no such probe; the chain's exit status confirms its
   rebuild.
3. Run the narrow tests, and compare the pass count with the same run on the tip
   before the pull. The replay identity driver runs on Unix only.

   ```bash
   cargo nextest run -p quarto-core -E 'binary(integration) & (test(pandoc_filters) | test(pandoc_shim) | test(pandoc_goldens) | test(tex_goldens) | test(pandoc_replay_identity))'
   ```

4. If the share tree changed, regenerate the request golden, as the command
   prints.
5. Once the carried patches are gone, record the pandoc recordings again with
   `cargo xtask capture-pandoc-recordings`; nothing triggers it. Review every
   changed file under `reference/` and every `pandoc-input.json` diff, with the
   capture `date` churn filtered out. Require each remaining change to trace to a
   line of `git log --oneline <old>..<new>` in the resources repository. Without
   that review, the replay compares a tree with its own output.
6. In the pull request description, list the commit range
   (`git log --oneline <old>..<new>`).

## Downgrade

Never `git revert` a subtree merge: the `git-subtree-split` trailers would still
point at the reverted squash. Pull an older release instead, then run the
printed chain and regenerate the golden and the recordings:

```bash
cargo xtask pull-pandoc-resources pull \
  --from https://github.com/quarto-dev/quarto-pandoc-resources --ref <older-v-tag>
```

A bad release is withdrawn by publishing a higher tag whose notes say not to
pull the bad one.

## Rebasing a branch that holds the subtree

A plain `git rebase` breaks a subtree, with or without `--rebase-merges`: it
replays the squash commits at the repository root, often without a conflict.

If the new base **already contains the subtree**, merge each pull again under its
prefix. Inside an epic, `epic-lanes.py rebase` does this. `re-add` does not work
in this case.

If the new base **doesn't contain the subtree** (a commit from before it was added),
use `re-add`, which drops the subtree commits, replays the rest onto `--onto`
(default `origin/main`), and adds the subtree again:

```bash
cargo xtask pull-pandoc-resources re-add
```

With `--from` and `--ref` it adds that source instead of the recorded one. It
refuses a merge in the range that is not a subtree merge. If the replay stops on
a conflict, resolve it, run `git rebase --continue`, and run `re-add` again with
the same options. A pull request that holds subtree commits merges as a merge
commit, not a squash, so that the trailers survive.

## Trust

The repository's Lua is as trusted as the q2 binary: the filters already call
`pandoc.pipe`, `os.execute` and write-mode `io.open`. Before pulled files run,
q2 checks the tag rule, the `manifest.json` tree and the integrity hash. None of
them judges what the Lua does, so reading the diff is the control.
