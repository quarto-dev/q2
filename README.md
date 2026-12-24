# quarto-pandoc-resources

The Pandoc side of Quarto: the Lua filters, the Pandoc data directory, the
Typst, LaTeX and Beamer template partials, and the Lua unit tests. Two hosts use
them: [Quarto 1](https://github.com/quarto-dev/quarto-cli), where the filters
run the whole pipeline, and [Quarto 2](https://github.com/quarto-dev/q2), where
they are the back end that writes the output.

## Layout

The six trees sit at quarto-cli's own paths, so each can be a subtree there:

| Here | In quarto-cli |
|---|---|
| `filters/` | `src/resources/filters/` |
| `pandoc/datadir/` | `src/resources/pandoc/datadir/` |
| `formats/typst/pandoc/quarto/` | `src/resources/formats/typst/pandoc/quarto/` |
| `formats/pdf/pandoc/` | `src/resources/formats/pdf/pandoc/` |
| `formats/beamer/pandoc/` | `src/resources/formats/beamer/pandoc/` |
| `tests/unit-lua/` | `tests/unit-lua/` |

Quarto 2 takes the whole repository as one subtree. Quarto 1 takes one subtree
per tree, from the branches that `scripts/split-trees` builds. Per-tree subtrees
do not carry `LICENSE` or `NOTICE`; see [NOTICE](NOTICE) for the files with
their own terms. `formats/pdf/pandoc/` and `formats/beamer/pandoc/` include
`latex.template`, `latex.common` and `beamer.template`, which no host renders
with: they are the pristine pandoc copies to compare against at a pandoc bump.

What a host must provide is described in [CONTRACT.md](CONTRACT.md).

## Pins

[PINS.toml](PINS.toml) records the quarto-cli commit whose changes are all
imported, and the pandoc versions the hosts target.

## Importing changes from quarto-cli

Until quarto-cli takes its copy from here, it can keep changing the six trees.
`scripts/import-from-q1` imports those changes as patches, path-renamed
(`src/resources/` removed), and moves the pin in `PINS.toml`. It never copies
directories: this repository has files that quarto-cli lacks, and copying would
delete them. The steps are in [RELEASING.md](RELEASING.md).

## Regenerating the pandoc-derived files

At a pandoc bump, run `scripts/regenerate-templates <version>`, which refreshes
the copies in `formats/pdf/pandoc/` and `formats/beamer/pandoc/`, compare the
tweaked `common.latex` with the new `latex.common` by hand, and compare the
Typst partials in `formats/typst/pandoc/quarto/` with the new pandoc's
templates. Update `pandoc.targets` in `PINS.toml` and the attribution in
`NOTICE` together with the files. A copy that must differ at one pandoc version
is listed in `scripts/ci/pandoc-skew.txt`.

## History

The history is quarto-cli's, restricted to the six trees and rewritten so that
nothing in it links into an issue tracker or mentions a person: a bare `#N`
became `quarto-cli#N`, a qualified `owner/repo#N` became `repo#N`, issue and
pull request URLs lost their scheme, and `@handle` lost its `@`. Every rewritten
commit ends with a `Quarto-CLI-Commit:` trailer naming the original, which is
where to look for blame before a file moved: `git log --follow` and `git blame`
stop where a file entered one of the six trees. quarto-cli's tags are not
carried over; the tag `q1/base` marks the last rewritten commit.
`scripts/ci/commit-map` maps original commit ids to rewritten ones.

The history was built once, with `git-filter-repo==2.47.0`
(`git filter-repo --version` prints `a40bce548d2c`), from a full clone of
quarto-cli. Every commit id derives from this command, so it must not be changed
or rerun with another build:

```bash
git clone --bare --no-tags https://github.com/quarto-dev/quarto-cli q1full.git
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
git reflog expire --expire=now --all; git gc --prune=now
```

Here `replace-message.txt` is `scripts/replace-message.txt`.

## Scripts and tests

- `scripts/check-history` checks everything up to `q1/base`, and with
  `--imports` the commits after it. It needs a quarto-cli clone at `.cache/q1`,
  or `--q1 <path>`:
  `git clone --bare --filter=blob:none https://github.com/quarto-dev/quarto-cli .cache/q1`
- `scripts/split-trees --out <dir>` builds the six `split/<tree>` branches, and
  `scripts/publish-splits` pushes them.
- `scripts/import-from-q1` imports quarto-cli's changes.
- `scripts/verify-q1-subtrees` checks a quarto-cli checkout after a pull.
- `scripts/run-luaunit` runs `tests/unit-lua`.
- `python3 -m unittest discover -s scripts/tests` runs the script tests. It
  needs the pinned `git-filter-repo`, `pandoc` and `luac` on `PATH`.

[RELEASING.md](RELEASING.md) says how to cut a release.

## License

MIT, see [LICENSE](LICENSE) and [NOTICE](NOTICE).
