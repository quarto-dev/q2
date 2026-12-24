# pandoc-recordings

Recordings of real native pandoc runs (pandoc.wasm epic, phase R0). R1, R4, R5,
H0, H1 and H3 all read `recordings/`; do not fork it.

## Regenerate

```bash
cargo xtask capture-pandoc-recordings   # Unix only; needs the pinned native pandoc on PATH
```

Capture is a dev-only step, never run by `cargo xtask verify` or CI, and Unix-only by
design: it goes through a POSIX shell wrapper, and replay uses a fixed `/tmp` path that is
baked into the reference bytes. Tests that read the recordings run on every platform; on
Windows, regenerate them from macOS or Linux (the command exits with an error there).

It builds `q2`, renders every fixture in `crates/xtask/src/capture_pandoc_recordings.rs`
(`FIXTURES`, then the hand-edited `SYNTHETIC` recordings) to each fixture's formats (docx,
pptx, epub, typst, latex, beamer, gfm, odt) with `QUARTO_PANDOC=scripts/pandoc-capture.sh`
and `SOURCE_DATE_EPOCH=1700000000`, then normalizes each capture with
`crates/quarto-pandoc-recording`. Review the diff: a pandoc, filter or fixture change
shows up here.

`recordings/corpus-manifest.json` lists every recording with its fixture, format, class
(`q2-reachable` or `synthetic`) and share tree; its hash is the `corpus_id`
(`quarto_pandoc_recording::corpus`). Per-format floors are in the xtask's tests. The
identity driver (`pandoc_replay_identity`) replays the whole set, and
`pandoc_replay_mutations` checks that removing a filter is noticed
(`QPR_MUTATION_REPORT=1` prints what each removal reaches).

`cargo xtask capture-pandoc-recordings --smoke <quarto-cli>/tests/docs/smoke-all
--out-dir <cache>` builds a breadth set from Quarto 1's engine-free documents. It stays
out of git.

## Layout (`recordings/`)

| Path | Contents |
|---|---|
| `share/<tree-id>/`, `share/<tree-id>.manifest.json` | the share tree (`/__q2_share__`), stored once per distinct content |
| `<fixture>-<format>/argv.json` | argv including argv[0] (`pandoc`); replayed as-is pandoc would take `json` for an input file, so drop element 0 when spawning |
| `.../env.json` | env (`QUARTO_SHARE_PATH`, `QUARTO_FILTER_PARAMS`, `QUARTO_FILTER_DEPENDENCY_FILE`, `SOURCE_DATE_EPOCH`, locale) |
| `.../fs/__q2_tmp__/` | pipeline temp files: input JSON, empty dependency file, epub `pandoc-formats/`, typst template partials |
| `.../fs/__q2_doc__/` | the document directory (qmd and resources) |
| `.../meta.json` | share tree id, exit status, the `-o` path, `reference`, `capture_output` |
| `.../reference/<out>` | the byte-comparison reference: native pandoc's output at the canonical replay dir |
| `.../capture/<out>` | the output of the original capture run (paths are the capture machine's) |
| `.../manifest.json` | every file with size and sha256 (a browser cannot list directories) |

## Placeholders

Real roots are rewritten to `/__q2_tmp__`, `/__q2_share__` (the `share_root` in
`resources/pandoc-wasm.json`), `/__q2_doc__` and `/__q2_out__` in argv, env, the
decoded `QUARTO_FILTER_PARAMS` blob and every text file, and the rewrite fails if any real
root survives. The only intentionally dropped input is the pipeline's `typst-packages/`
cache (fonts, unread by pandoc).

## Replaying and comparing

`replay` also takes `--share-dir DIR` (swap the recorded share tree), `--template-dir NAME=DIR` (swap a staged template directory under `/__q2_tmp__`), `--param NAME=VALUE` and `--stderr-out FILE`. `crates/quarto-core/tests/integration/pandoc_replay_identity.rs` uses them to replay every recording against the live tree.

`pandoc-recording replay recordings <name>` materializes a recording under
`/tmp/q2-pandoc-replay/<name>` (a fixed path: outputs embed the path pandoc ran at,
for example docx image descriptions) and checks the output against `reference/`.
docx, pptx and typst replays are byte-equal under `SOURCE_DATE_EPOCH`. An epub gets a
random `urn:uuid:` and its Lua-built xhtml attributes come out in random order, so epubs
are equal only after `quarto-output-extract compare` (see `crates/quarto-output-extract/src/epub.rs`
for exactly what it normalizes). The capture and replay tests are in
`crates/quarto-pandoc-recording/tests/integration/recordings.rs`.
