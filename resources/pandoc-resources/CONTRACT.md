# Contract

This document says what a host must provide to run these filters, and what the
filters promise in return. The machine-readable form is
[`filters/modules/profile_contract.lua`](filters/modules/profile_contract.lua).
`scripts/check-host-contract` fails when the two disagree.

Releases are described in [RELEASING.md](RELEASING.md).

A *host* is a program that runs `filters/main.lua` through pandoc. quarto-cli
is one host. It needs nothing from this document beyond the parameters and the
assets under "What the host supplies": with no profile, the filter list is
quarto-cli's own.

## The host profile

A host composes the filter list by putting a *profile*, a Lua file named
`quarto-host-profile.lua`, into the `modules/` directory beside `main.lua`. The
loader lists that directory. When the name is there (compared without case),
the loader runs the file. There is no parameter and no `require`, so nothing
outside the share tree can supply a profile. A file that is listed and cannot
be read, parsed or run is an error, never "no profile".

Every error from the loader starts with `quarto-host-profile:`. A profile raises
with `assert(false, message)`. **Do not use `error`:** these filters redefine it
to log and return, so a profile that calls it loads and renders.

A profile is a table with these keys. Any other key is an error, so a profile
written for a newer schema fails loudly on an older one.

### The profile

| Key | Value |
|---|---|
| `api_version` | The schema's `api_version`, a number. A different one is an error. |
| `register` | Optional. `function(host)`; see [Registering entries](#registering-entries). |
| `assembly` | `function(ctx)` that returns the names to run; see [Assembly](#assembly). |
| `excluded` | Optional. The entries the host leaves out, and why; see [Excluded rows](#excluded-rows). |
| `modes` | Optional. How shared code behaves; see [Modes](#modes). |
| `services` | Optional. Functions the host supplies; see [Services](#services). |

The host usually generates `excluded` into a companion file beside the profile,
`quarto-host-excluded.lua`, which the profile loads.

### Registering entries

`register` receives a table with two functions and nothing else:

- `add_entry(spec)` adds one entry to the `shim` segment.
- `add_segment("shim", specs)` adds a list of them. No other segment can be
  added.

A spec is `{ name, make | filter | filters, traverser?, flags? }`. It cannot be a
bundle, cannot replace an entry and cannot join a bundle. A name already in use
is an error. After `register` returns, the registry is sealed, and a call through
a function that the profile kept is an error.

### Assembly

`assembly(ctx)` returns a table keyed by segment name. Each value is a list of
registry names: an entry's name, or `<bundle>/<member>` for a member of a bundle.
A bundle's own name is an error. Members keep the bundle's order and stay
adjacent, so a profile can drop members but not reorder or split a bundle. An
absent segment is left out. Only what the assembly names runs: an entry that a
later release adds does not run until the host names it.

`ctx` holds `mode` (the validated modes), `format` (`_quarto.format`), `FORMAT`
and `param`.

#### Segments

| Segment | Holds |
|---|---|
| `init` | Quarto's setup filters |
| `shim` | What the profile registered. It runs after `init`, which sets the crossref options, and before `normalize`. |
| `normalize` | The AST normalization |
| `pre` | Quarto's pre filters |
| `crossref` | Cross-reference numbering |
| `layout` | Layout |
| `post` | Format rendering |
| `finalize` | Finalization |

The loader runs the segments in this order, with the entry points between them.
A profile cannot reorder segments, move a name to another segment or leave an
entry point out. Construction order differs from running order (`init`,
`normalize`, `pre`, `post`, `finalize`, `layout`, `crossref`), and a profile
constructs only the entries it names.

#### Entry points

| Marker | Position |
|---|---|
| `pre-ast` | first |
| `post-ast` | after `normalize` |
| `pre-quarto` | before `pre` |
| `post-quarto` | after `crossref`; also a filter that follows the book's file markers |
| `pre-render` | before `layout` |
| `post-render` | after `post` |
| `pre-finalize` | before `finalize` |
| `post-finalize` | last |

User filters (`filters:`, `_extensions`) are injected by file path at these
marker names and never enter the registry, so a user filter named like a registry
entry collides with nothing. The marker names (`pre-quarto`) and the segment
names (`pre`) are separate namespaces.

### Required entries

A profile names each of these exactly once, in this order. Nothing else is
required.

| Entry | Why |
|---|---|
| `init-quarto-meta-init` | Sets the active filters, the includes and the crossref options |
| `init-quarto-custom-meta-init` | Reads the metadata that conditional content tests |
| `normalize-capture-reader-state` | Removes the reader options from the metadata |
| `flags` | Fills the flags; without it every gated entry is skipped |

The schema's `ordering` table lists the other pairs where one entry must run
before another. A host should check its resolved lists against it. These filters
check it against their own list.

### Excluded rows

`excluded` maps a registry name to a row. The loader validates it and writes it
to the dump; it does not change what runs. A required entry cannot be excluded.

| Field | Value |
|---|---|
| `status` | `inert` (the entry would change nothing here) or `dropped` (the host does the work) |
| `reason` | Text |
| `gate` | What the entry gates itself on, such as `{ param = "llms-txt" }` |
| `when` | Excluded only when this parameter is truthy, such as `{ param = "single-file-book" }` |
| `formats` | Excluded only for these formats. A row has `formats` or `when`, not both. |
| `owner` | Who decides |
| `revisit` | When to look again |

### Modes

A mode is a small set of values that the host chooses and whose meaning lives in
shared code. Shared code reads one with `_quarto.host.mode(name)`, with a literal
name.

| Mode | Values |
|---|---|
| `crossref_numbering` | `internal` (Quarto's filters number), `external` (the host numbers), `off` |

Without a profile, or when the profile does not set it, it is `internal`, or
`off` when `enable-crossref` is false. The default crossref segment runs only
under `internal`.

### Services

A service is an operation that shared code cannot do, or that a host does
differently. Shared code calls `_quarto.host.service(name)`. Each has a default,
so no profile is needed to run.

| Service | Signature and default |
|---|---|
| `inline_css` | `inline_css(html) -> html`: moves the rules of `<style>` blocks onto the elements. The default runs `juice` through `quarto run juice.ts`. |

### Profile identity

A profile's `api_version`, its modes and the repository commit identify it. A
host that records its renders records them.

### The dump

When `QUARTO_HOST_DUMP` names a file, the loader writes the resolved list there as
JSON before it constructs any filter: `format`, `has_profile`, `modes`,
`required`, `excluded`, `registry` (every name, with its segment and whether it is
`default` or `profile`) and `list` (the list as it runs, entry points included).
A host's tests compare this with what they expect.

## What a host may rely on inside the filters

A host's own filters run inside the same Lua state and call into it. These are
the promises; `scripts/check-host-contract` fails when one of them breaks.

### Functions

| Function | Parameters |
|---|---|
| `refPrefix` | 2 |
| `refNumberOption` | 2 |
| `subrefNumber` | 1 |
| `refHyperlink` | 0 |
| `refDelim` | 0 |
| `crossrefOption` | 2 |
| `nbspString` | 0 |
| `renderEquation` | 4 |
| `indexAddEntry` | 5 |

### Names

| Name | Note |
|---|---|
| `crossref.categories.by_ref_type` | The crossref categories |
| `crossref.using_theorems` | Set it when a theorem-like node is made |
| `crossref.maxHeading` | Set from the document's headings |
| `_quarto.ast.add_handler` | Registers a custom node |
| `_quarto.format.isTypstOutput` | A format test |

The custom-node names and their slots are not promised here. A host that uses
them pins them in its own tests.

## What the host supplies

- **Parameters.** The `params` table in the schema lists every top-level key that
  the Lua reads with `param()`, with its default when every read passes the same
  literal one. A `*` marks a family built from a type name, such as
  `callout-*-title`. A host supplies the keys its formats need.
- **Metadata values.** Pandoc's YAML reader yields `Inlines` for a string, but a
  host that hands over JSON metadata sends a plain string (`MetaString`). The
  filters accept both only where they say so (`brand` in
  `quarto-post/typst-brand-yaml.lua`); a key that needs the same treatment gets
  it in the host, not in a test for `Inlines` here.
- **Template variables.** A template variable that a filter expects the host to
  set is the host's to set.
- **Docx icons.** The docx callouts use `formats/docx/*.png`, which are not in
  these trees.
- **Trees.** quarto-cli takes each tree into its own place. A host that embeds
  the filters needs `filters/`, `pandoc/` and `formats/`, plus its own additions.
- **Typst packages.** The templates import `@preview/fontawesome:0.5.0`,
  `@preview/marginalia:0.3.1` and `@preview/theorion:0.4.1`.

## Typst partials

quarto-cli copies a fixed list of Typst partials, and pandoc resolves every
partial a template names when it parses the template. So a partial that a
template references and quarto-cli's list does not have breaks every Typst
render there. **A new referenced partial is a change to quarto-cli:** add its name
to `scripts/ci/q1-declared-partials.txt` in the same change that adds the line to
quarto-cli's list, and do not merge it before quarto-cli has that line. CI fails
on a referenced partial that is in neither place.

## Contributing

Each recipe has a half in this repository and a half in the host that consumes
it. The host half below is quarto 2's; its `dev-docs/filter-host.md` says how
its profile and ledger work.

### Add a filter entry

Here:

1. Add the spec to `filters/modules/default_groups.lua`. Use `make`, never
   `filter`.
2. If another entry depends on it, or it depends on one, add a row to `ordering`
   in the schema. A gated entry needs a `flags` row.
3. If nothing may drop it, add it to `required` in the schema and to the table
   above.
4. Run `scripts/gen-host-lock`, then `scripts/run-luaunit` and
   `scripts/ci/identity.sh`. The bundle-name test fails on an unlisted member, the
   ordering test on a gated entry without a row, the identity job on a list that
   differs from quarto-cli's, and `scripts/check-host-contract` on a schema edit
   without a lock edit.

In quarto 2:

1. Append a row to `crates/quarto-core/filter-host/ledger.jsonl`. A new entry's
   row starts as `review-queue` with `reach` null, which means "not measured".
2. Run `cargo xtask gen-excluded`. The classification test fails when an entry
   of the default list is neither named by the profile nor excluded.

### Add a `param()` key

Here:

1. Run `scripts/gen-host-lock`, which rescans the table.
   `scripts/check-host-contract` fails until you do.
2. Recapture each parameter blob with
   `scripts/capture-q1-params <format> --q1-root <q1 checkout>`.
   `scripts/check-param-keys` fails and names a key that no blob has.

In quarto 2: supply the key in `crates/quarto-core/src/pandoc_filters/params.rs`,
or list it in `unsupplied_params` in `filter-host` with an owner and a reason.
The pull check fails and names a key that is neither.

### Add a format

In quarto 2:

1. Add the format to `FORMATS` in `capture_pandoc_recordings.rs`, or to a
   fixture's `formats` field.
2. Capture at least one recording set with
   `cargo xtask capture-pandoc-recordings --only <fixture>`.
3. Add the format's row to the per-format counts of the recording-manifest test,
   which fails for a format with no row.
4. For Typst, add its partials as above.

## Pulling a release into quarto-cli

quarto-cli takes the six trees as six subtrees, one per prefix. Follow these
rules, or the trees drift apart:

- Merge the pull request with a merge commit. Never rebase a branch that holds
  subtree pulls.
- Pull all six prefixes from the split tags of one release,
  `split/<release>/<tree>`.
- After the pull, run this repository's `scripts/verify-q1-subtrees <release>`
  in the quarto-cli checkout. It reads the release's `manifest.json` and checks
  each prefix's tree and recorded split.

### Rolling back

To back out a bad release, **roll forward**: publish a new release with the old
content, and pull it like any other. quarto-cli never moves back to an older
tag.

1. In this repository, revert the commits that caused the problem, and release
   the result as a new PATCH version, as [RELEASING.md](RELEASING.md)
   describes. This lists the candidates between the last good release and the
   bad one:

   ```bash
   git log --oneline vGOOD..vBAD -- filters pandoc/datadir formats tests/unit-lua
   git revert <commit>...
   ```

2. In quarto-cli, point all six rows at the new release's split tags,
   `refs/tags/split/<release>/<tree>`, commit that change, and pull each row:

   ```bash
   quarto dev-call pull-git-subtree <row>
   ```

3. Run `scripts/verify-q1-subtrees <release>` in the quarto-cli checkout, and
   merge the pull request with a merge commit.

Do not undo a release pull in either of these ways:

- **Do not revert the pull request that pulled a release.** The trees go back,
  but git still counts the reverted changes as merged. The next pull succeeds
  with no conflict and leaves them out, so the trees match no release. If such a
  revert has already been merged, revert the revert, then roll forward.
- **Do not pull an older release.** `pull-git-subtree` prints
  `No new commits to merge` and changes nothing. A plain `git subtree pull` of
  older tags does move the trees back, but `verify-q1-subtrees` rejects the
  result.

### Undoing the adoption

To take the six subtrees out of quarto-cli altogether, revert the merge commit
of the pull request that added them:

```bash
git revert -m 1 <merge-commit>
```

This restores quarto-cli's own copies of the trees and removes the six rows. To
adopt them again, revert that revert; do not add the subtrees a second time.
