# Captured `tlmgr` output for the diagnostics tests

These files are copies of fixtures from the `tinytex` crate
(`posit-dev/tinytex-rs`, `tests/fixtures/tlmgr/`, copied at `198b171`). The
crate's README there gives the provenance: real output of `tlmgr`, captured in
a disposable copy of a TinyTeX tree, with local paths replaced by `<copy>`,
`<repo>`, `<tmp>`, and `<home>`. Each fixture here is `NAME.stderr` and
`NAME.status` (the exit status); the crate's copy also has `NAME.stdout`, which
these tests do not read.

q2's tests render diagnostics from this text, so that a test sees what a user
would see (robustness plan, Phase 7). Do not edit them by hand; to refresh
one, copy both files again from the crate.

| Name | What it shows |
|---|---|
| `install-readonly` | Exit 2: no permission to change the tree |
| `pathrepo-bad` | Exit 0: a container checksum differs, nothing installed |
| `local-good` | Exit 0: the package file is not found, nothing installed (a silent rejection) |
| `download-unreachable` | Exit 1: the repository cannot be reached |
| `repo-missing` | Exit 1: the repository path is not a directory |
| `install-tlmgr-outdated` | Exit 255: `tlmgr itself needs to be updated` |
| `search-older-remote` | Exit 1: the local TeX Live is older than the repository |
| `update-self-unreachable` | Exit 1: a failed `update --self` |
| `install-nosuch` | Exit 1: the package is not in the repository |
