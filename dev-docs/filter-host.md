# q2's host side of the pandoc filters

q2 runs the filters of `resources/pandoc-resources/`, a subtree of
[quarto-pandoc-resources](https://github.com/quarto-dev/quarto-pandoc-resources),
and adds its own files from `crates/quarto-core/filter-host/`. That repository's
`CONTRACT.md` says what a host must provide. This page says what q2 provides and
how to change it.

## The files

| File under `filter-host/` | What it holds |
|---|---|
| `filters/quarto2-shim.lua` | Decodes q2's wire-format custom nodes into Quarto 1 nodes |
| `filters/quarto2-shim-probe.lua` | A test-only observer filter |
| `filters/modules/quarto-host-profile.lua` | q2's profile: the entries q2 runs, its modes, the shim registration |
| `filters/modules/quarto-host-excluded.lua` | The profile's `excluded` table. Generated: do not edit |
| `ledger.jsonl` | The pruning ledger that the table is generated from |
| `tex-markers.json` | Which entries emit each marker that `tex_fixup` resolves |
| `unsupplied-params.json` | Filter parameters q2 does not set, each with an `owner` and a `reason` |

Only `filters/` is embedded in the binary. Every file here has a line in the
`[filter-host]` table of `dev-docs/pandoc-resources-pins.toml`.

q2's request construction fails with `Q-0-1` when the embedded tree has no
profile, because the filters run without one and change the output silently.

## The profile

The profile names every entry it runs, by segment. An entry that a later release
of the resources repository adds does not run until the profile names it, and
the classification test fails until someone does. An entry excluded for every
render is removed from the profile's lists. An entry excluded only for some
`formats`, or under a `when` parameter, stays in the lists, and the profile
leaves it out at run time.

`crossref_numbering` is `external` when the `crossref-numbering` parameter says
so, and the profile then omits the crossref segment. It fails for LaTeX and
Typst output in that mode.

The profile also supplies the `inline_css` service: the HTML of a raw table
goes through `q2 call inline-css`, because the shared default runs Quarto 1's
`juice` script.

## The ledger

`ledger.jsonl` is append-only, one JSON object per line. The last row of a name
wins.

| Column | Type | Nullable | Written by | Feeds |
|---|---|---|---|---|
| `entry` | text | no | bootstrap, loop | The registry name: an entry, `<bundle>/<member>`, or a parent name with `members_removed` |
| `verdict` | `kept`, `removed`, `review-queue`, `excluded-pending` | no | bootstrap (`kept`), loop | Only `removed` reaches the table |
| `reason` | text | no | loop, person | `excluded[name].reason` |
| `evidence` | text | yes; a `dropped` row needs it | loop | Stays in the ledger; names a Rust test or transform path and a fixture |
| `run_id` | text | yes | loop | Stays in the ledger |
| `corpus_id` | text | no | loop; `bootstrap` for bootstrap rows | The latest-corpus rule |
| `baseline_share_tree_id` | text | no | loop | Stays in the ledger |
| `tier` | `1` or `2` | yes | person | Stays in the ledger |
| `needs_rust` | boolean | yes | person | Stays in the ledger |
| `side` | `rust`, `lua`, `undecided`, `rust-relies-on-lua` | yes | person | Selects `dropped` (`rust`) or `inert` |
| `reach` | `q2`, `synthetic`, `none` | yes; null means unmeasured | loop driver | Stays in the ledger |
| `fixture` | recording or corpus fixture name | required on `excluded-pending` | person, loop | Checked against `census.jsonl` |
| `gate` | `{"param": "..."}` or `{"flag": "..."}` | required for `inert` | person, loop | `excluded[name].gate` |
| `owner` | text | required to exclude | person | `excluded[name].owner` |
| `revisit` | text | required to exclude | person | `excluded[name].revisit` |
| `formats` | list of format names | yes | person, loop | `excluded[name].formats` |
| `when` | `{"param": "..."}` | yes; not together with `formats` | person, loop | `excluded[name].when` |
| `members_removed` | list of member names | yes; parent rows only | loop | Expands to one row per member |

The status of an excluded name is `dropped` when `side` is `rust` and `inert`
otherwise. The latest corpus is the `corpus_id` of the last row that is not
`bootstrap`. A row that would exclude a name, but was judged on an older corpus,
emits nothing, so the name is in neither the list nor the table and the
classification test fails until it is judged again. An `excluded-pending` name
stays in the list. A required entry of the resources repository can't be
excluded.

A whole bundle is removed with one `removed` row on the bundle name with
`members_removed`. A member row from the same or a later corpus than that row is
an error.

## Changing the ledger

1. Append a row to `crates/quarto-core/filter-host/ledger.jsonl`.
2. Run `cargo xtask gen-excluded`. `cargo xtask gen-excluded --check` only
   compares.
3. If the row excludes a name for every render, delete the name from the
   profile's lists.
4. Run `cargo nextest run -p quarto-core -E 'binary(integration) &
   test(pandoc_host_profile::)'` and `cargo nextest run -p xtask gen_excluded`.

A new entry's row starts as `review-queue` with `reach` null.

## The tests and their messages

- **Classification**: `entry '<name>' is in the repo's default list but neither
  classified in the ledger nor excluded; append a row for '<name>' to
  crates/quarto-core/filter-host/ledger.jsonl and run cargo xtask gen-excluded,
  or exclude it with its required fields; see CONTRACT.md, Contributing`
- **A name the repository no longer defines**: `profile drops member '<m>' of
  '<bundle>' that the repo no longer defines; update
  crates/quarto-core/filter-host/filters/modules/quarto-host-profile.lua or the
  ledger`
- **A missing field**: `row '<name>' lacks <field>; an excluded entry needs
  owner and revisit, and a gate when it is inert; add the field or keep the
  entry in the list`
- **Drift**: `generated quarto-host-excluded.lua is out of date; run cargo xtask
  gen-excluded`
- **Arity pin**: `QUARTO_CLI_PIN changed: update
  ROUTE_N_ARITY_RECORDED_AGAINST_PIN and re-check the nine arity rows; see
  dev-docs/pandoc-resources-pull.md`
- **Parameters**: a new filter parameter that q2 neither sets nor lists in
  `unsupplied-params.json` fails with its name.

An `inert` entry gated on a parameter fails a test if q2 starts to set that
parameter. An entry gated on a flag needs its own render test before it can be
excluded.

## Looking at the resolved list

`QUARTO_HOST_DUMP=<file>` makes the filters write the resolved list as JSON.
q2's native renders remove the variable, so set it only when you run `pandoc`
yourself, or in the test harness (`run_main_lua_in_share`).
