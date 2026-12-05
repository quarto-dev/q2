# Windows Development Notes

## Running Tests on Windows

Use `cargo xtask test` to run the full workspace test suite:

```bash
cargo xtask test                                    # run all workspace crates
cargo xtask test -- -p quarto-doctemplate           # run a specific crate
cargo xtask test -- --no-fail-fast                  # don't stop on first failure
cargo xtask test --deny-warnings                    # match CI strictness
```

### Historical note: v8 rlib exclusions (resolved 2026-03-23)

The v8 crate previously did not produce rlib on Windows, requiring 12 crates to be
excluded from test compilation. This was resolved (likely by an upstream v8/deno_core
update) and all workspace crates now compile tests on Windows.

## pampa-fuzz

The `pampa-fuzz` crate is excluded from the workspace (`exclude` in root `Cargo.toml`).
`libfuzzer-sys` requires nightly Rust and only builds on Linux/macOS — it fails with
`LNK1561` on Windows. This does not affect any other crate; run fuzz targets from
`crates/pampa/` on a supported platform.

## Dev Drive

For faster builds and tests on Windows, use a Dev Drive (ReFS volume).
See `memory://main/docs/windows-dev-drive` for setup details.

Key benefit: Windows process creation is slower than Unix, and nextest spawns one
process per test. Dev Drive + antivirus exclusions can reduce build/test times
significantly.

## CI

Windows is not in the automatic CI matrix. `test-suite.yml` has a compile-only
`windows-clippy` job that runs on every PR. Every other leg is opt-in through a
shared `runners` input, so the platform is a separate axis from the suite:

| Workflow | Default runners | Extra inputs |
|---|---|---|
| `test-suite.yml` (Rust, nextest) | `ubuntu-latest`, `macos-latest` | `filter` (nextest `-E` expression) |
| `ts-test-suite.yml` (TS suites) | `ubuntu-latest`, `macos-latest` | |
| `hub-client-e2e.yml` (Playwright) | `ubuntu-latest` | `run-smoke-all`, ... |
| `q2-preview-spa-e2e.yml` (Playwright) | `ubuntu-latest` | |

Push, PR and scheduled runs always use the default. To add Windows, start a
manual run with `runners` set to a JSON array, like quarto-cli's `test-smokes.yml`:

```bash
gh workflow run test-suite.yml --ref <branch> \
  -f runners='["windows-latest"]' -f filter='package(pampa)'
gh workflow run q2-preview-spa-e2e.yml --ref <branch> -f runners='["windows-latest"]'
```

On Windows each job runs its `run:` steps under Git Bash, so the steps stay POSIX.

The pre-landing gate is still a cross-check, which works
from any OS because `cargo check`/`cargo clippy` do not link:

```bash
rustup target add x86_64-pc-windows-msvc   # once
cargo clippy -p <crate> --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

Run it for every crate you touch when your change uses `std::os::unix` /
`std::os::windows`, adds `#[cfg(...)]` gates, or touches test helpers. The full
rules and patterns are in `.claude/rules/cross-platform.md`; failure history:
bd-j0pgiips, bd-lhi82470, bd-5tdzaf3t.

### Jupyter kernel tests can hang on Windows (gs-28b)

On a full Windows `test-suite.yml` run, nextest reached all but a few of about 21,000 tests and then waited
for hours on Jupyter tests (`execute_env_cli_e2e::jupyter_cells_see_their_own_document`,
`jupyter_markdown_goldens::*`, `jupyter_inline_expressions::*`, `smoke_all`). What the runs showed:

- Alone, on the same runner, `jupyter_cells_see_their_own_document` passes in 3.5 s (run 47474011221).
- A Jupyter engine smoke render through the `q2` binary passes in about 2 s.
- With the filter `test(jupyter) | test(smoke_all)` (337 tests), the same tests were still running after
  more than 20 minutes (run 47479504884). Tests that start kernels one at a time finish in 5 to 7 s.
  So the hang needs several kernel tests in flight, and it is not a missing runtime.

The cause is **not established**. A run with process snapshots (run 47534633381) ruled out one candidate: during a hang the
test process and its kernel (the virtualenv `python.exe` launcher plus the real interpreter as its child) were both alive, so
the test was waiting on a live kernel that did not answer, and nothing was orphaned. The next step is tracing of the
kernel connect, reply, and heartbeat paths.

Until it is understood, `.config/nextest.toml` terminates these tests on Windows after 10 minutes, so
a hang becomes a failure and the run still finishes. A test killed by that cap is a real failure.
Cold Windows builds take 30 to 35 minutes, so a filtered run takes about 35 minutes before the first test starts.
