# `q2 publish posit-connect` — rendered and source modes

**Strand:** bd-5zl6k87e
**Status:** assessment / plan draft. Not yet approved for execution.
**Builds on:** `claude-notes/plans/2026-05-03-publish-command-and-gh-pages.md` (bd-t3ny:
the provider trait and the gh-pages provider).

## Goal

Add a Posit Connect provider to `q2 publish` with two modes:

- **`rendered`** (Quarto 1 parity). Render locally and upload the output as a
  `static` bundle. Connect serves the files and never runs Quarto.
- **`source`** (rsconnect parity). Upload the sources plus a `manifest.json`
  (`appmode: quarto-static`, `quarto.{version,engines}`, dependency info,
  `environment.quarto.requires`). Connect renders the content itself, and can
  re-render it later on a schedule, with parameters, or on a git-backed refresh.
  A separate Connect change makes Connect pick a q2 binary from
  `environment.quarto.requires`.

```
q2 publish posit-connect [path] --mode rendered|source
           [--server URL] [--api-key KEY] [--id GUID] [--title T]
           [--no-render] [--no-prompt] [--no-browser] [--no-wait] [--dry-run] [--json]
```

---

## 1. What the three reference implementations do

### Quarto 1 (`quarto-cli/src/publish/rsconnect/`): rendered only

- **Auth.** Uses `CONNECT_SERVER` + `CONNECT_API_KEY` from the environment,
  or `--server`/`--token`. Otherwise it asks interactively for the server and
  the API key. It checks the key with `GET __api__/v1/user` and refuses
  `viewer` accounts.
- **Account storage.** Accounts live in
  `<quartoDataDir>/publish/accounts/connect/accounts.json`, a JSON array of
  `{username, server, key}` written with mode 0600.
- **API flow** (header `Authorization: Key <k>`):
  1. `POST v1/content {name: slug-<4hex>, title}`. On a 409 it retries with a
     new suffix.
  2. On a re-publish, `GET v1/content/{guid}` instead.
  3. `POST v1/content/{guid}/bundles`, with the raw tar.gz as the body.
  4. `POST v1/content/{guid}/deploy {bundle_id}`, which returns a `task_id`.
  5. Long-poll `GET v1/tasks/{id}?wait=1` until `finished`. A non-zero `code`
     is an error.
  6. Print `content_url` and open `dashboard_url` in the browser.
- **Manifest.** Hard-coded and identical every time: `appmode: "static"`,
  `primary_html: <rootFile>`, `content_category: "site"|null`, a fake
  `platform: "4.2.0"`, and a `files` map of md5 checksums. It has no
  `quarto`, `environment` or source section. Searching all of quarto-cli for
  `quarto-static` finds nothing.
- **Records.** `_publish.yml` gets an entry under the **`connect`** key:
  `- source: project|<file>` with `connect: [{id: <guid>, url: <content_url>}]`.
  This is skipped when `--id` is given. A side file,
  `<dataDir>/publish/records.json`, maps a source path to the account used.
- **Known bug.** `removeToken` deletes every account that matches the server
  *or* the username (`rsconnect.ts:96`). Don't copy it.

### rsconnect (R): source is the default

- There is no separate "source mode". Deploying `.qmd`/`.Rmd`/`.R` produces
  `appmode: quarto-static` (or `quarto-shiny` when the front matter says
  `server: shiny`). Deploying only HTML produces `static`.
  `deploySite(render = "server" | "local")` is exactly the source/rendered
  switch we want.
- **Manifest** (`R/bundle.R:197-434`):
  ```json
  {
    "version": 1, "locale": "en_US", "platform": "4.5.2",
    "metadata": {"appmode": "quarto-static", "primary_rmd": "index.qmd",
                 "primary_html": null, "content_category": "site",
                 "has_parameters": false},
    "quarto": {"version": "1.6.40", "engines": ["jupyter"]},
    "python": {"version": "3.12.4", "package_manager":
               {"name": "pip", "version": "24.0", "package_file": "requirements.txt"}},
    "environment": {"python": {"requires": "~=3.12"}},
    "packages": null,
    "files": {"index.qmd": {"checksum": "<md5>"}, "requirements.txt": {"checksum": "<md5>"}}
  }
  ```
- **Quarto info** comes from `quarto inspect <dir>`. Only `quarto.version` and
  `engines` are read.
- **R packages** are only included when `engines` contains `knitr`. They come
  from `renv.lock` (or a renv snapshot), and each package gets
  `{Source, Repository, description: <full DESCRIPTION>}`.
- **Python** is included when the engines contain `jupyter`. Dependencies come
  from `requirements.txt` (or `pip freeze`), and `requires` comes from
  `.python-version` or `pyproject.toml`.
- **Files.** The whole directory, minus an ignore list (`rsconnect/`,
  `manifest.json`, `renv/`, `packrat/`, `.git`, `.quarto`, `__pycache__`,
  virtualenvs, `*.Rproj`, `~` files, knitr `_cache`) and `.rscignore`.
  `_freeze/` is **included**, so frozen computations are reused on the
  server. Limits: 10 000 files and 5 GiB.
- **rsconnect never writes `environment.quarto`.**
- **Deployment records** are DCF files under `rsconnect/<server>/<account>/`.
  We don't need that format; `_publish.yml` covers it.

### Connect itself (`posit-dev/connect`)

- **Manifest parsing.** `src/connect/manifest/manifest.go` parses
  `Environment.Quarto.Requires` today. The syntax is **PEP 440**:
  comma-separated clauses and the operators `~= == != >= <= > < ===`.
  **Pre-releases are excluded.** `files` is not parsed, so checksums are
  informational.
- **Version matching** (`holdquarto.Match`). `quarto.version` **must be
  present even when `requires` is set**. With `requires`, Connect picks the
  newest matching installation. Without it, it applies a `nearest` match,
  which means a q2 bundle with no `requires` could land on a Quarto 1.x
  install.
- **Rendering.** Connect never calls `quarto` directly. It runs a Go wrapper
  (`src/quarto/main.go`) that:
  1. runs `quarto --version`;
  2. runs **`quarto inspect`** and reads `config.project.output-dir` and
     `config.project.render`;
  3. may rewrite `_quarto.yml` to force `project.output-dir: _output`;
  4. runs `quarto render [files]`;
  5. picks a default page and copies the output out.
- **Installation discovery.** Connect only finds binaries **named `quarto`**
  (or `bin/quarto`) in the scan directories.
- **Profiles.** `QUARTO_PROFILE` is set only when the version is >= 1.2.0.
- **API.** `POST /__api__/v1/content`, `POST .../{guid}/bundles` (gzip body),
  `POST .../{guid}/deploy {bundle_id}` returning `{task_id}`, and
  `GET /__api__/v1/tasks/{id}?first=N&wait=1` (at most 20 s per wait). Auth is
  `Authorization: Key <k>`; `Bearer` is also accepted.

---

## 2. Coordination points with the Connect session

These need answers before the source mode can work end to end.

1. **Version number: resolved by moving q2 to 2.0.x** (decided 2026-12-01,
   strand **bd-krrknrip**). q2 reported `0.48.0`, so a Connect rule of
   "`requires` admits 2.x means use q2" would have rejected every q2 binary.
   Connect's matcher excludes pre-releases, so `2.0.0-dev` was no way out. q2
   now releases as **`2.0.49`** and continues the existing sequence in the
   patch slot. With that:
   - **Connect's rule works as planned.** The version number alone says
     "q2"; there is no need to inspect the `--version` banner, and no
     Quarto 0.9.x ambiguity.
   - **q2 always writes `environment.quarto.requires`.** Its value comes from
     the project's `quarto-required` marker (`^2`, see
     `crates/quarto-core/src/project/version_marker.rs`), translated from
     npm semver to PEP 440 for simple ranges (`^2` becomes `>=2,<3`,
     `>=2.0.49` stays `>=2.0.49`). When the project declares no marker, or
     the range can't be translated, it falls back to `>=2,<3`. Don't use
     `~=2.0.N`: in PEP 440 that means `>=2.0.N,<2.1`, which breaks on the next
     release, because releases bump the patch slot. The value lives in one
     function, `posit_connect::manifest::quarto_requires()`.
   - **`quarto.version`** is the running q2's own `cli_version()`. Connect
     requires the field even when `requires` is set.
   - **With 2.x, a missing `requires` is no longer dangerous.** Connect's
     "nearest" fallback would prefer a 2.x install for a 2.0.49 bundle.
     `requires` is still always written.
   - **`QUARTO_PROFILE` now reaches q2 renders.** Connect only sets it for
     versions >= 1.2.0, so q2 projects get the `connect` profile like
     Quarto 1 projects.
   - **The remaining effects of the switch fall outside Connect.** They
     include Quarto 1 extensions with `quarto-required: ">=1.x"` now loading,
     and Lua filters that compare `quarto.version` taking their Quarto 1
     paths. They are tracked in bd-krrknrip.
2. ~~**`quarto inspect`.**~~ **Resolved on the Connect side.** With
   `-quarto-family 2`, connect-quarto runs
   `q2 render [<target>] --output-dir _output`. It skips both `inspect` and the
   `_quarto.yml` rewrite. `q2 inspect` is no longer needed for Connect, so P5
   becomes optional (it would still help rsconnect and the IDEs).
3. ~~**Binary name.**~~ **Resolved.** Discovery now also finds `q2` in the
   version-scanning directories and on the PATH. The prober rejects q2 builds
   that report a version below 2.0.
4. ~~**`_quarto.yml` rewriting.**~~ **Resolved.** The rewrite doesn't happen
   for Quarto 2, and the user's `_quarto.yml` is left untouched.
5. ~~**`QUARTO_PROFILE`** is skipped for versions below 1.2.0.~~ Resolved by
   the move to 2.0.x (item 1).

### 2a. Connect's Quarto 2 implementation (branch `cscheid/quarto2-content`, reviewed 2026-12-01)

Commits `c3d19fe4`, `d260627f`, `d4f392c7` and `b7a36615` in
`~/repos/github/posit-dev/connect`.

- **Which Quarto renders a bundle.** Connect splits installations by
  version major into Quarto 1 and Quarto 2 families
  (`src/connect/quarto/family.go`), and never matches across them. The
  content's family comes from:
  1. the **major of `quarto.version`** when it is present;
  2. otherwise a `requires` lower bound of 2.0 or above;
  3. otherwise Quarto 1.

  `requires` now works without `quarto.version` too (`c3d19fe4`), so the
  earlier "`quarto.version` must be present" constraint no longer applies.
  q2 still writes both.
- **Render command:** `q2 render --output-dir _output`. Static Quarto
  renders pass **no target**, as with Quarto 1 (`reports/quarto.go`). The
  output is copied from `_output/` and the default page is recorded in
  `.index`.
- **Engines.** For knitr, `QUARTO_R` is set to the configured `Rscript`, and
  q2 honors it (`engine/knitr/subprocess.rs`). Shiny Quarto 2 documents are
  rejected.
- **Feature flag.** Quarto 2 support is gated by the internal setting
  `Quarto.Quarto2Enabled`, which is on in `config/development.gcfg` and off
  by default. End-to-end testing therefore needs a development-config
  Connect, which partly answers Q6.

### 2b. New q2-side items found while testing against that implementation

I ran Connect's exact command, `q2 render --output-dir _output` with q2 0.48.0:

1. **Single documents without `_quarto.yml` fail: accepted limitation for
   now** (decided 2026-12-01). Connect passes no target, and q2 then fails
   with "No input given and no `_quarto.yml` found". Quarto 1 never hit this,
   because connect-quarto *wrote* a `_quarto.yml` for it. q2 won't work
   around it in v1. Instead, source mode **refuses up front** to publish a
   single document that has no `_quarto.yml`. The error suggests adding a
   `_quarto.yml` (with `quarto-required: "^2"`) or using `--mode rendered`.
   This is better than uploading a bundle that is certain to fail on the
   server. Possible later fixes are q2 generating a `_quarto.yml` in the
   bundle, or Connect passing `metadata.primary_rmd` as the render target.
2. **`--output-dir` on a website splits the output.** Pages go to
   `_output/`, but `site_libs/` (and the other website post-render outputs)
   still go to the project's `output-dir` (`_site/`), so the pages Connect
   copies out have no CSS/JS. #1382 only fixed the per-page resource
   resolver. Filed as **bd-uwcb34dn** (P1 bug). It blocks source-mode
   websites; the rendered mode isn't affected.
3. **q2 versions below 2.x would be routed to Quarto 1.** Because
   `quarto.version` decides the family, a manifest written by q2 0.x would
   select Quarto 1. Source mode (and `--write-manifest`) must refuse to run
   when `cli_version()` is below 2. This is a hard guard, not a warning.
4. **Jupyter on Connect: working assumption** (agreed 2026-12-01; the
   details are being settled with the Connect developers). Connect points
   Quarto at the content's Python with `QUARTO_PYTHON`/`RETICULATE_PYTHON`,
   but q2's Jupyter engine finds kernels through `jupyter --paths` on the
   PATH, and doesn't read `QUARTO_PYTHON` (only `render_scripts.rs` does).
   **For now we assume the Connect environment has `jupyter` installed and
   on the PATH of the render process**, and the q2 side makes no
   Connect-specific accommodation. **This assumption may change.** If Connect
   expects q2 to use the content's restored Python environment through
   `QUARTO_PYTHON` instead, q2's kernel discovery has to honor it. That is a
   q2 engine change, not a publish change, and it would get its own strand.
   P3 records the assumption in the user docs and in the error messages.

---

## 3. q2 today: what exists and what's missing

`crates/quarto-publish` (~4.3k lines) and `crates/quarto/src/commands/publish.rs`.

**Can be reused as-is:**

- **`PublishProvider`.** Its `publish_record → authorize_token/account_tokens →
  prepare → commit → verify` split is already right for Connect:
  - `prepare` builds the bundle (and is where `--dry-run` stops);
  - `commit` does create/upload/deploy;
  - `verify` polls the task (skipped by `--no-wait`).
- **`AccountToken`** already has `Environment{name, server}` and
  `Authorized{name, server, token}` variants, and the token is excluded from
  serialization.
- **`PublishRecord { id, url, code }`** has the same shape as Quarto 1's
  `_publish.yml` entries, and the reader keeps unknown providers when it
  reads the file.
- **`quarto_util::data_dir::quarto_data_dir()`** resolves the same directory
  as Quarto 1 (with `QUARTO_DATA_DIR` as an override). **q2 can therefore
  share `publish/accounts/connect/accounts.json` with Quarto 1**, so a user
  who logged in once with either tool is logged in for both.
- **`config::resolve_bool`** already gives CLI > `_quarto.yml publish.<provider>.*`
  > default precedence.
- **Workspace dependencies:** `tar` and `flate2` are already available. Only
  `md-5` is new.
- **Pass 1 of the render pipeline** (`ProjectPipeline::with_dry_run`, used by
  `q2 render --dry-run`) profiles every input without executing anything. It
  lists inputs and their formats, and engine detection is in
  `engine/detection.rs` + `engine/resolution.rs`. That is the basis for the
  source-mode inventory.

**Missing (structural):**

1. **Provider-specific options.** The CLI only has the generic flags
   (`--no-render/--no-prompt/--no-browser/--no-wait/--dry-run/--json/--profile`).
   There is no `--server`, `--token` or `--id`, although the 2026-05-03 plan
   specified them. `requires_server()` is defined but nothing reads it.
   Providers can't receive options.
2. **The HTTP surface is GET-only.** `PublishHost::http_get(url)` has no
   method, headers or body, and reads at most 32 KiB of the response. Connect
   needs authenticated GET/POST with JSON and binary bodies.
3. **No `_publish.yml` writer.** Only the reader exists.
4. **Site only.** `publish.rs` hard-codes `PublishKind::Site` and an HTML
   project render. Quarto 1 can publish a single document to Connect, so we
   should too.
5. **No prompting on `PublishHost`.** Asking for a server or API key needs
   `prompt_text` / `prompt_secret`. They can be deferred: the first version
   can require environment variables, flags or saved accounts.
6. **Rendering is the only way to get files.** `PublishRenderer::render` is
   the only file-producing seam. Source mode needs "enumerate the sources +
   engines" without rendering.
7. **Async trait style.** The publish traits use `#[async_trait]` (`Send`)
   with `Send + Sync` supertraits, but the project rule
   (`.claude/rules/wasm.md`) asks for `#[async_trait(?Send)]`. This is
   existing debt. New code will keep the existing traits' style so as not to
   widen the change. Changing the bound is a separate decision for you; I
   won't touch it unless asked.

---

## 4. Design

### 4.1 Provider options: per-provider clap subcommands, flattened shared args

There are three ways providers could get their own options:

- **A. Generic flags plus a key=value escape hatch** (`-P mode=source`). This
  works with a dynamic registry, but you get no `--help` per provider and no
  typos caught at parse time.
- **B. One clap subcommand per built-in provider.**
  `q2 publish posit-connect --help` shows only Connect's flags. clap's
  `allow_external_subcommands` can catch unknown names and send them to the
  dynamic registry, which leaves room for future extension providers (they
  would get their options in the A style).
- **C. A global superset of flags** (`--mode`, `--server`, …) that every
  provider sees. This is Quarto 1's grab-bag, which the 2026-05-03 plan
  explicitly wanted to avoid.

**Recommendation: B.**

```rust
Publish {
    #[command(subcommand)]
    provider: Option<PublishTarget>,   // None → error listing providers (as today)
}
enum PublishTarget {
    GhPages(GhPagesArgs),
    #[command(name = "posit-connect", alias = "connect")]
    PositConnect(PositConnectArgs),
    #[command(external_subcommand)]
    External(Vec<String>),
}
struct PositConnectArgs {
    #[command(flatten)] common: CommonPublishArgs, // path, --no-render, --dry-run, --json, --profile, ...
    #[arg(long, value_enum)] mode: Option<ConnectMode>,    // rendered | source
    #[arg(long, env = "CONNECT_SERVER")] server: Option<String>,
    #[arg(long = "api-key", alias = "token")] api_key: Option<String>,  // also CONNECT_API_KEY
    #[arg(long)] id: Option<String>,
    #[arg(long)] title: Option<String>,
    #[arg(long = "write-manifest")] write_manifest: bool,   // see 4.6
}
```

Moving `[path]` after the provider changes the surface for gh-pages
(`q2 publish gh-pages [path]` stays valid). Quarto 1's "swap the two if the
provider looks like a path" behavior goes away, which is a simplification.

**Passing options into the provider without losing dyn-compatibility.** Add
`PublishInput::provider_options: serde_json::Value`, built by the CLI layer
from the subcommand args (CLI) and the `publish.posit-connect.*` keys in
`_quarto.yml` (YAML), merged with CLI winning. Each provider deserializes it
into its own typed struct inside `prepare`. The trait stays dyn-compatible
and serde-friendly, which also keeps the WASM/JS bridge plan possible. The
registry gains `aliases()` so that `connect` resolves to the same provider.

**`_publish.yml` key.** Records are read from and written to **`connect`**, the
key Quarto 1 uses, so a project published by Quarto 1 re-publishes to the
same content GUID from q2, and vice versa. The provider's display name is
`posit-connect`, and the record key comes from a new
`fn record_key(&self) -> &'static str` (default: `name()`).

### 4.2 `PublishHost` HTTP

Replace or extend `http_get` with:

```rust
async fn http(&self, req: HttpRequest) -> Result<HttpResponse, anyhow::Error>;
pub struct HttpRequest { method: Method, url: String, headers: Vec<(String, String)>,
                         body: HttpBody /* None | Json(Value) | Bytes(Vec<u8>) | File(PathBuf) */,
                         max_response_bytes: usize }
```

- **Implementation:** native uses ureq, which is already a dependency.
- **Bundles stream from a file**, so a 1 GB bundle is never held in memory.
- **Secrets stay out of logs.** Headers are never logged. A `Debug` impl
  redacts `Authorization`.
- **Tests** implement the trait with a recorder that returns canned responses,
  so the whole Connect flow is unit-tested without a server.
- **`http_get`** stays as a thin wrapper for gh-pages.

### 4.3 Credentials

The order of precedence (same as Quarto 1):

1. `--server` + `--api-key`, used for this run only and never saved;
2. `CONNECT_SERVER` + `CONNECT_API_KEY`;
3. saved accounts in `<quarto_data_dir>/publish/accounts/connect/accounts.json`
   (the Quarto 1 file, read *and* written in Quarto 1's format, mode 0600 on
   unix), filtered by the target server from `_publish.yml`.

- **Every key is validated** with `GET __api__/v1/user`. `viewer` accounts are
  rejected because they cannot publish.
- **Interactive login** (asking for the server and key, then saving the
  account) needs `PublishHost::prompt_*`. It is deferred to P4, so P1 errors
  out with a message that names the environment variables and flags.
- **`--json`** implies no prompting.
- **`q2 publish accounts`** (list and remove) is deferred too.

### 4.4 Shared Connect client (`quarto-publish/src/posit_connect/`)

```
posit_connect/
  mod.rs        provider impl (prepare/commit/verify), mode dispatch
  client.rs     typed API: whoami, get_content, create_content, upload_bundle, deploy, poll_task
  accounts.rs   Q1-compatible accounts.json
  bundle.rs     tar.gz writer + md5 file map (shared by both modes)
  manifest.rs   Manifest struct (serde, skip_serializing_if none) + per-mode builders
  source.rs     source inventory: file walk + ignore rules, engines, deps
```

- **Create.** `name` = slug + `-` + 4 hex characters (as in Quarto 1), with a
  retry on 409, and `title` from `--title`, the site title, or the document
  title.
- **Re-publish** to an existing GUID:
  - The GUID comes from `_publish.yml` or `--id`.
  - A 404 on `GET content/{guid}` is an error that suggests dropping the
    record. With prompting on, it offers to create new content instead.
  - Unlike Quarto 1, a changed `--title` is pushed with
    `PATCH v1/content/{guid}`.
- **Poll** `tasks/{id}?first=N&wait=1` and print each new `output` line as a
  `PublishEvent::Note`. This is what makes source-mode server-side render
  logs visible locally, which is the main debugging aid for a server-side
  render failure.
  - A non-zero `code` returns `UnableToPublish` together with the tail of the
    output.
  - `--no-wait` returns once the deploy has been *started*, then prints the
    task id and the dashboard URL.
- **Outcome:**
  - `url` = `content_url`, `admin_url` = `dashboard_url`;
  - `summary.deploy_id` = bundle id;
  - the record `{id: guid, url}` is written to `_publish.yml` unless `--id`
    was given (Quarto 1 parity).
  - The browser opens `dashboard_url` (Quarto 1 parity).

### 4.5 Mode `rendered` (Quarto 1 parity)

- **Render** with the existing `ProjectPublishRenderer` and use
  `PublishFiles` (`base_dir` = output dir).
- **Single document:**
  - The files are the HTML output, its `_files/` support directory and its
    resources.
  - `root_file` is the HTML output (Connect's `primary_html` handles a
    non-`index` name, so no copy to `index.html` is needed).
  - PDF and other non-HTML outputs fall back to the first output file, as in
    Quarto 1.
- **Manifest:** `appmode: "static"`, `primary_html: root_file`,
  `content_category: "site"` for websites and books, otherwise null, and the
  md5 `files` map. Drop Quarto 1's fake `platform: "4.2.0"`. Connect doesn't
  read `platform` for static content, and I'll confirm that against a real
  server.
- **`--no-render`** publishes the existing output directory as-is: the
  provider says `requires_render() == false` in this mode. Quarto 1 allows it
  too.

### 4.6 Mode `source` (rsconnect parity, rendered by Connect with q2)

**Inventory** (`PublishRenderer` grows a second method, or a sibling trait
`PublishSourceInspector::inventory() -> SourceInventory`, so the
renderer/inspector seam stays WASM-portable):

- **Project:** every file under `project.dir` minus the ignore rules below.
  The project's own **output dir is excluded**; Connect renders it.
  `_freeze/` is **included**, so frozen chunks don't run on the server.
- **Ignore rules:** rsconnect's list plus `.quarto/`, `_extensions` is *kept*,
  `.rscignore` (exact names, per directory, like rsconnect) and a q2-native
  `publish.posit-connect.exclude:` glob list in `_quarto.yml`. The 10 000-file
  and 5 GiB limits are hard errors with clear messages.
- **Single document:** the parent directory's single-file project is
  inventoried with the same rules, so the whole directory is shipped (as in
  rsconnect's shiny path). The safer alternative, doc + declared and
  auto-discovered resources + dependency files, needs a render pass to find
  linked resources. See open question Q4.
- **Engines:** run Pass 1 over the inputs without executing anything and take
  the union of the resolved engines (`markdown`, `jupyter`, `knitr`, and
  TS/other engines by name).
- **Primary document:** `index.qmd`, `index.md` or `index.ipynb` if present,
  otherwise the first render-list input. For a single document, the document
  itself.

**Manifest:**

```json
{
  "version": 1,
  "locale": "en_US",
  "metadata": {"appmode": "quarto-static", "primary_rmd": "index.qmd",
               "primary_html": null, "content_category": "site",
               "has_parameters": false},
  "quarto": {"version": "2.0.49", "engines": ["markdown"]},
  "environment": {"quarto": {"requires": ">=2,<3"}},
  "files": {"...": {"checksum": "<md5>"}}
}
```

**Per engine:**

- **`markdown` only:** no language sections. This is the first target. It is
  fully deterministic and needs nothing installed beyond q2 on the server.
- **`jupyter`:**
  - Requires a `requirements.txt` in the project. If it is missing, fail with
    a fix-it message, and don't run `pip freeze` implicitly: freezing the
    user's whole global environment is a footgun.
  - `python.version` comes from the interpreter q2's jupyter engine would
    use, and `package_manager` = pip.
  - `environment.python.requires` comes from `.python-version` or
    `pyproject.toml [project] requires-python`.
  - `uv.lock`/`pyproject.toml` package managers are deferred until the
    Connect version we target supports them.
- **`knitr`: easier than first estimated (revised 2026-12-01).**
  - **Detection is free.** Engine resolution already reports `knitr`, as for
    any other engine.
  - **R is found on the server.** Connect sets `QUARTO_R`, and q2 honors it.
  - **Dependencies can be built from `renv.lock` in Rust, without running R.**
    Connect turns the manifest's `packages` into a `packrat.lock`
    (`src/connect/manifest/convert.go`, `buildPackratPackage` /
    `buildRepos`), and per package it only reads:
    - `Source` and `Repository`;
    - `Description.{Package, Version}`;
    - `Description.{Depends, Imports, LinkingTo}`, used only to work out
      dependency edges between packages in the manifest;
    - the `Remote*`/`Github*` fields for SCM packages.

    An `renv.lock` has all of these:
    - `Packages.<name>.{Package, Version, Source, Repository, Requirements,
      Remote*}`;
    - `R.Repositories` (name → URL), used to turn a `Repository` name into
      a URL;
    - `R.Version`, which becomes `platform` and
      `environment.r.requires: "~=X.Y.0"` (rsconnect's rule).

    `Requirements` maps to `Description.Imports`. Newer renv lockfiles carry
    fuller DESCRIPTION fields; copy those through unchanged when present.
  - **The rule:** when the engines contain `knitr`, `renv.lock` is
    **required** (shipped in the bundle; `renv/` excluded, as in rsconnect),
    and it must contain the packages q2's own knitr scripts load (`knitr`,
    `rmarkdown`, `xfun`, `jsonlite`, `rlang`, `htmltools`; see
    `engine/knitr/resources/rmd/*.R`). A missing lockfile or missing packages
    are errors with fix-it messages (`renv::snapshot()`). q2 never snapshots
    the user's library implicitly.
  - **What's still unknown** is how Connect handles packages without a
    repository (archived or local installs) and Bioconductor URLs. Unit tests
    against fixtures derived from Connect's `convert.go` tests cover the
    conversion; the real check is end to end.
  - **knitr is no longer the last phase.** It can come right after P2,
    alongside or before Jupyter, since it doesn't depend on the Jupyter
    assumption above.
- **`server: shiny`** (`quarto-shiny`) is out of scope, because q2's
  `serve` story is separate. If detected, fail clearly.

**Rendering is not needed.** Source mode doesn't render by default. An
optional `--render` pre-flight (a local render that is then thrown away)
catches errors before upload. Whether that should be the default is open
question Q3.

**`--write-manifest`.** Write `manifest.json` into the project and stop,
without uploading. This is rsconnect's `writeManifest()`. It enables
**git-backed deployment** on Connect, which requires a committed
`manifest.json`. It's cheap once the manifest builder exists.

**`--dry-run`** builds the bundle in a temp directory, emits the plan (file
count, bytes, engines, the manifest under `--json`) and makes no network
calls apart from the read-only `whoami`/`get_content`.

---

## 5. Testing

- **Unit.**
  - The manifest builders get insta snapshot tests per mode, per engine set,
    and for site vs. document.
  - The ignore-rule walker runs against temp-dir fixtures.
  - `accounts.json` round-trips, including a file Quarto 1 wrote.
- **Client flow.** A recording `PublishHost` with canned Connect responses
  checks the exact request sequence, the auth header, the 409 retry, a 404 on
  a re-publish, task-poll pagination and a non-zero task code.
- **`_publish.yml` writer.** Round-trips the file, keeps other providers'
  entries, and replaces a record with the same id.
- **Integration** (`crates/quarto-publish/tests/integration/…`). Follow the
  integration-test rule: the existing top-level `tests/gh_pages_e2e.rs`
  predates it and should move into `tests/integration/` while we're there.
  The tests use `--dry-run --json` plus `--write-manifest` against fixture
  projects.
- **End to end** against a real Connect. Is a dev Connect available (the
  connect repo's docker setup, or a staging server)? Source mode also needs
  the Connect-side q2 change. The verification log gets recorded in this
  file.
- **Cross-platform:** `cargo clippy --target x86_64-pc-windows-msvc` for
  `quarto-publish` and `quarto`. Bundle paths must use forward slashes on
  Windows (tar entries and manifest keys are wire format), via
  `quarto_util::to_forward_slashes`.

---

## 6. Proposed phases (each a sub-strand under bd-5zl6k87e)

| Phase | Scope | Depends on |
|---|---|---|
| **P0** | Structural: per-provider clap subcommands + `provider_options`, registry aliases, `record_key`, `PublishHost::http`, `_publish.yml` writer, `PublishKind::Document` plumbing; move `gh_pages_e2e.rs` into `tests/integration/` | – |
| **P1** | Connect client + accounts (env/flags/saved file, no prompts) + bundle/manifest writer + **`--mode rendered`** for sites and documents. Q1 parity reached. | P0 |
| **P2** | **`--mode source`**, markdown engine only: inventory, ignore rules, `quarto`/`environment.quarto.requires`, the version guard (§2b.3), refusing single documents without `_quarto.yml` (§2b.1), task-log streaming, `--write-manifest` | P1, bd-krrknrip (2.0.x release); websites also need bd-uwcb34dn |
| **P3** | Source mode + jupyter (`requirements.txt`, `python` section) and an end-to-end check of kernel discovery on Connect (§2b.4) | P2 |
| **P4** | *(Moved out of this epic on 2026-12-02: follow-up strand bd-uww8gfzs, plan `2026-12-02-connect-interactive-login.md`, blocked on product decisions.)* Interactive login, `q2 publish accounts` | – |
| **P5** | *(Optional, no longer needed for Connect)* `q2 inspect`, a Quarto 1-compatible subset for rsconnect and the IDEs | – |
| **P6** | Source mode + knitr from `renv.lock` (`packages`, `platform`, `environment.r.requires`; §4.6). Can run in parallel with P3. | P2 |
| **P7** | Docs: `docs/` publishing page for posit-connect (both modes) | P2 |

---

## 7. Open questions for you

- **Q1 — Default mode.** Default `rendered`, which matches Quarto 1 and works
  on every existing Connect, or default `source`, which is the better product
  but fails on any Connect without q2 support?
  *Recommendation:* default `rendered`, settable per project with
  `publish.posit-connect.mode: source`. Revisit once Connect ships q2
  support.
- ~~**Q2 — The version signal.**~~ Resolved 2026-12-01: q2 moves to 2.0.x
  (bd-krrknrip), and `requires` comes from `quarto-required` (§2.1).
- **Q3 — Local render before a source upload.** Should source mode render
  locally first as a pre-flight? It's slower but catches errors early.
  *Recommendation:* off by default, available as `--render`.
- ~~**Q4 — Single-document source bundle.**~~ Moot for v1: source mode
  refuses a single document that has no `_quarto.yml` (§2b.1), and with a
  `_quarto.yml` it is a project, inventoried by the project rules.
- ~~**Q5 — Async trait style.**~~ Resolved 2026-12-01: keep `#[async_trait]`
  (`Send`) on the publish traits for now. The `?Send` rule exists for code
  in the WASM bundle, and `q2 publish` is not expected to ship there, so the
  choice is locally inconsequential. It can be switched later if that
  changes.
- **Q6 — A Connect instance for end-to-end verification.** Is one available?

---

## Progress log

### 2026-12-01 — P0 (bd-08e80qm1) done

Branch `braid/bd-08e80qm1-posit-connect-p0-publish`, merged `--no-ff` into
the local integration branch `feature/q2-publish-connect`.

- **CLI.** `q2 publish <provider> [path] [flags]`. `gh-pages` is a clap
  subcommand with `CommonPublishArgs` flattened in. Unknown names fall
  through to the registry through `external_subcommand`, and take the
  common flags plus `-P key=value` (values are YAML scalars). Provider
  flags become `PublishInput.provider_options`, merged over
  `publish.<provider>` in `_quarto.yml` (`config::merge_provider_options`).
  P1 adds `PositConnect(PositConnectArgs)` next to `GhPages`.
- **`PublishInput`** gained `source` (the `_publish.yml` key path) and
  `provider_options` (plus `provider_options_as::<T>()`).
- **Site vs. document.** A directory with `_quarto.yml` is a site.
  Otherwise the given file, or the only document in a directory, is a
  document; several documents with no `_quarto.yml` is an error.
  Documents get `root_file` = their HTML output, and the dir-walk covers
  only their `<stem>_files/`. gh-pages rejects documents explicitly.
  - *Found and fixed:* a bare directory used to be published as a site
    whose output dir was the working tree. It swept up `.git/` and
    failed in 0.48.0.
- **`_publish.yml`** now has a writer. *Found and fixed:* the reader keyed
  projects by the directory name, but Q1 uses `source: project`, so q2
  never found Q1's project records.
- **`PublishHost::http`** (method, headers, JSON/bytes/file body, a size
  cap, credential headers redacted in `Debug`). The default
  implementation refuses.
  - *Found and fixed:* ureq 3 reported every 4xx/5xx as `Err`, so the
    gh-pages probe treated a 5xx as transient. The host now uses
    `http_status_as_error(false)`.
- **Registry** `aliases()` / `record_key()`.
- **Tests.** `tests/gh_pages_e2e.rs` moved into `tests/integration/`.
- **Verification:**
  - `cargo nextest run -p quarto -p quarto-publish`: 1095 passed, 2 skipped.
  - Host clippy `-D warnings`: clean.
  - The Windows cross-clippy can't run from macOS because `ring`,
    `aws-lc-sys` and `wasmtime` compile C. The new code uses no
    platform-specific API.
- **Q5:** the publish traits keep `#[async_trait]` (resolved; see §7).

### 2026-12-01 — P1 (bd-9bx1od3e) done: `--mode rendered`

The code is in `crates/quarto-publish/src/posit_connect/`:

| File | Contents |
|---|---|
| `accounts.rs` | Credential resolution, as a pure function over `CredentialSources`; Q1's `accounts.json` |
| `client.rs` | Typed `/__api__/v1` calls over `PublishHost::http` |
| `manifest.rs` | The `static` manifest |
| `bundle.rs` | MD5 checksums and the `.tar.gz` writer |
| `mod.rs` | The provider |

The CLI is `PositConnectArgs` (`--mode/--server/--api-key|--token/--id/--title`),
aliased as `connect`.

**Deviations and decisions:**
- **No `platform`.** The manifest omits `platform` (Q1 wrote a fake
  `"4.2.0"`). It still needs checking against a real Connect (see below).
- **Retitling.** Unlike Q1, an explicit `--title` on existing content is
  pushed with `PATCH content/{guid}`.
- **When the record is written.** `_publish.yml` is written right after
  the deploy starts, before waiting. A failed or interrupted deploy
  therefore still re-publishes to the same content next time.
- **Saved accounts are read-only** until P4 (interactive login).
- **`--no-render` is still refused** (`requires_render`), as in P0.
  Publishing an existing output directory as-is is a possible follow-up.
- **Browser opening.** `execute()` now opens `admin_url` or `url` after a
  publish. Previously no provider opened a browser, although `--browser`
  is the default.
- **Document titles** come from the front matter's `title:`.

**Verification:**
- **Unit and integration tests:**
  - 31 Connect tests, including 13 end-to-end flows in
    `tests/integration/posit_connect_flow.rs` against a fake-Connect
    `PublishHost`. They cover create, republish, retitle, `--id`, the 409
    retry, a stale record, a failed task, `--no-wait`, a dry run, viewers,
    a bad key, source mode refused, and the browser.
  - `cargo nextest run -p quarto -p quarto-publish`: 1130 passed, 2
    skipped. Clippy `-D warnings` is clean.
- **Real binary against a loopback mock Connect** (a Python
  `http.server`; script kept outside the repo):
  - **Website:** a 21-file render was sent as a 488 KB
    `application/gzip` bundle with the expected `static` manifest. The
    task log was streamed, and `_publish.yml` got
    `source: project` / `connect: [{id, url}]`.
  - **Re-publish** issued `GET content/g-123` and no create.
  - **Single document:** only `report.html` and `report_files/**` were
    bundled, `primary_html: report.html` with no `content_category`, and
    `source: report.qmd`.
- **Not yet verified against a real Posit Connect.** That is still needed
  for the manifest without `platform` and the exact response shapes.

### 2026-12-01 — P2 (bd-um0i0hy0) done: `--mode source`, `--write-manifest`

New modules: `posit_connect/source.rs` (the file walk, the guards and the
`SourcePlan`) and `posit_connect/requires.rs` (npm to PEP 440). Also:

- `manifest::source_manifest`.
- `PublishRenderer::inventory()` and `SourceInventory`. The CLI
  implements it with a Pass-1 dry run.
- `DryRunFile.engines: Option<Vec<String>>` in quarto-core. `Some([])`
  means the document has no executable code. `None` means Pass 1 could
  not tell without loading an engine.

**Decisions:**
- **`requires`** comes from the project's `quarto-required`
  (bd-gw8fmaz3's classifier, `quarto_util::quarto_required`). The simple
  forms are translated. Ranges that admit both majors, invalid ranges, or
  no declaration give `>=2,<3`. A range that admits no 2.x is refused.
- **Engines.** An undecidable engine is refused rather than assumed to be
  markdown: guessing would under-declare what Connect must install.
  Documents without code become `engines: ["markdown"]`, as rsconnect's
  `quarto inspect` reports them.
- **Excluded files.** On top of rsconnect's list, the root
  `_publish.yml`/`_publish.yaml`, `.env` and `.quarto/` are excluded.
  `.rscignore` is honoured. The `publish.posit-connect.exclude` glob list
  from §4.6 is **not** done (follow-up if needed).
- **`--write-manifest`** is handled in the CLI, bypassing `execute()`, so
  it needs no credentials. It implies `--mode source`, and is an error
  together with `--mode rendered`.
- **`--no-render`.** The provider now says `requires_render() = false`.
  Rendered mode refuses `--no-render` itself; source mode ignores it.
- **Version guard** (§2b.3): refuse when the `cli_version()` major is
  below 2. Since 2.0.49 this only catches unusual builds.
- **Not done:** detecting `server: shiny`. Connect itself rejects Shiny
  content that requires Quarto 2.

**Verification:**
- **Tests:**
  - Unit tests: the walk and ignore rules, the guards, npm to PEP 440,
    and the manifest shape.
  - Integration, fake Connect: source upload with no render, offline
    `--write-manifest`, `--no-render`.
  - CLI integration (`publish_connect_manifest_cli.rs`): a real Pass 1 on
    a markdown website; Python and R projects refused with their engine
    named; Quarto 1 projects and bare documents refused.
- **The full Connect loop by hand.** A source publish went to the
  loopback mock Connect. The bundle it received was unpacked, and
  connect-quarto's exact command was run on it (`q2 render --output-dir
  _output`, no target): 2 pages, with `site_libs/` in `_output/` and no
  `_site/`. That confirms bd-uwcb34dn's fix (#1438) from Connect's side.
- **Suites and lints:**
  - `cargo nextest run -p quarto -p quarto-publish -p quarto-core`:
    10054 passed, 38 skipped.
  - Clippy `-D warnings`: clean.
- **Still to do:** an end-to-end run on a real Connect with
  `Quarto.Quarto2Enabled` and a q2 2.0.49 install.

### 2026-12-01 — End-to-end on a real Posit Connect (dev build): all passed

**Setup:**
- **Connect:** `~/repos/github/posit-dev/connect` at `cscheid/quarto2-content`
  (`b7a36615501a`). Rebuilt with `just build`, and started with
  `CONTAINER_DOCKER_ARGS="-v ~/.cache/q2-connect-e2e/2.0.49:/opt/quarto/2.0.49:ro" just start`.
  The dev config has `Quarto.Quarto2Enabled = true` and scans `/opt/quarto`.
- **q2 on the server:** the `q2-2.0.49-linux_arm64.tar.gz` release asset
  (sha256 checked), laid out as `2.0.49/bin/q2`. The dev image is Ubuntu
  22.04 aarch64, and the binary is static, so it runs there unchanged.
  Connect logged `Detected Quarto version 2.0.49 at /opt/quarto/2.0.49/bin/q2`
  next to 1.8.26.
- **Publisher:** this branch's macOS debug `q2` on the host, with
  `CONNECT_SERVER=http://localhost:3939` and `CONNECT_API_KEY=md5("admin")`
  (the dev config's `InsecureDefaultUserAPIKey`).

| Run | What | Result |
|---|---|---|
| 1 | Website, `--mode rendered` | `app_mode: static`, `content_category: site`. `/`, `about.html` and `site_libs/**` served. **The manifest without `platform` is accepted.** |
| 2 | Website, `--mode source` | Connect chose `/opt/quarto/2.0.49/bin/q2`. connect-quarto (`-quarto-family 2`) ran `q2 render --output-dir _output`: "Rendered 2 of 2 files". Content `app_mode: quarto-static`, `quarto_version: 2.0.49`. Served pages carry `generator: quarto-rust-2.0.49`, and `site_libs/` is present. |
| 3 | Single document, rendered | `primary_html: report.html`. `/` redirects (307) to `report.html`. Title "A q2 report" from front matter. Recorded as `source: report.qmd`. |
| 4 | Re-publish of the source site after an edit | `GET content/{guid}` and no create. The new bundle was rendered on the server and served "About page, v2". Still a single `_publish.yml` record. |
| 5 | Server-side re-render (`POST /v1/content/{guid}/render`, no new bundle) | Task code 0, again with q2 2.0.49. Three successful `build_report` jobs in total. |

**Finding:** Connect sets `QUARTO_PROFILE=connect` for every Quarto render
(the gate is versions >= 1.2.0, which q2 2.x now passes). q2 therefore
warns **Q-5-19** ("profile `connect` matches nothing") in every deploy log
of a project without that profile. Quarto 1 ignores such profiles
silently. Filed as **bd-slbs16ce**. Rendering is unaffected.

**Leftovers on the machine:**
- `~/.cache/q2-connect-e2e/`: the q2 Linux binary and the test projects.
- Content items in the dev data dir: `q2-site-rendered-*`, `q2-site-source-*`
  and "A q2 report".
- The container `connect-worktree-cscheid-quarto2-content` (stop it with
  `just stop` in the Connect checkout).

### 2026-12-01 — P3 (bd-09ua2ew2) done: source mode + Jupyter (Python)

**What Connect does on its side** (read from the source, then observed):
- For `quarto-static` content with `quarto.engines ∋ jupyter`, Connect's
  Python builder (`python/build_environment.py:248-260`):
  - installs the bundle's `requirements.txt` into a venv **and adds
    `jupyter` itself**;
  - writes the venv's kernelspec (`jupyter_environment.py`).
- connect-quarto then puts `<venv>/bin` first on `PATH` and sets
  `JUPYTER_PATH` and `QUARTO_PYTHON`.
- A manifest `python` section with a `version` is what turns all this
  on (`HasPython()`).

**Publisher side:**
- **New module** `posit_connect/python.rs`.
- **Source plan.** `SourcePlan.python` holds the version, the pip
  version, `package_file` and `requires`. `manifest::PythonSection` and
  `Environment.python` carry them into the manifest.
- **Inventory.** `SourceInput.languages` and
  `SourceInventory.python: Option<PythonEnvironment>`.
- **quarto-core.** `DryRunFile.engine_languages`, the language→engine
  ownership from Pass 1.
- **The local Python**, in the CLI renderer's `local_jupyter_python()`:
  - the interpreter (`argv[0]`) of the Python kernelspec q2 would pick:
    one under `$VIRTUAL_ENV`, else the first;
  - its `platform.python_version()` and `pip --version`.
  - Kernelspec discovery gets a dedicated current-thread tokio runtime,
    because runtimelib shells out to `jupyter --paths` via
    `tokio::process` and the publish command runs under `pollster`.
  - A doc-level explicit `jupyter: <kernel>` is not consulted. The only
    use is choosing which Python version Connect provisions.
- **`environment.python.requires`** follows rsconnect:
  - `.python-version` is adapted (`3.12` → `~=3.12.0`, `3` → `~=3.0`,
    `3.12.*` → `==3.12.*`, operators kept);
  - then `pyproject.toml` `requires-python`;
  - then `setup.cfg` `python_requires`;
  - unusable values (`pypy@…`, prereleases) are skipped.
- **Refused, with fixes suggested:**
  - no `requirements.txt` (q2 does not `pip freeze` for the user);
  - no local Python kernel;
  - Jupyter kernels in a language other than Python.

**Verification:**
- **Unit tests:** `python.rs` (requires detection and its order, output
  parsing), `source.rs` (plan and guards), and `manifest.rs` (the
  `python` and `environment` sections).
- **CLI integration:**
  - an R project is refused with "knitr";
  - a Python project without `requirements.txt` gets the Jupyter
    message.
  - The kernel-dependent half is not asserted in CI, because CI may not
    have Jupyter.
- `cargo nextest run -p quarto -p quarto-publish -p quarto-core`: 10061
  passed, 38 skipped. Clippy is clean.
- **Real Connect** (same dev setup as the E2E above), with a throwaway
  local venv (`~/.cache/q2-connect-e2e/venv`, Python 3.15.2 + jupyter):
  - **Without `.python-version`:** the deploy fails with Connect's own
    clear message, "no compatible environment … Python version 3.15.2
    (available versions: 3.10.20 … 3.14.3)", passed through to the user.
    This is correct behaviour and is rsconnect's too; worth documenting
    in P7.
  - **With `.python-version` = `3.12`** (giving `requires: ~=3.12.0`):
    - Connect picked Python 3.12.13 and built the venv from
      `requirements.txt` (`ipykernel`, with `jupyter` added).
    - It created the kernelspec, and q2 2.0.49 rendered both pages.
    - The served page shows the cell ran on Connect:
      `python 3.12.13 at /connect/mnt/python-environments/uv/3.12.13/…`.
    - **The §2b.4 working assumption holds as-is.**
  - A server-side re-render (`POST /v1/content/{guid}/render`) also
    succeeded (code 0).

### 2026-12-01 — P6 (bd-k8wqffyw) done: source mode + knitr, from `renv.lock`

**What Connect reads** (`manifest/convert.go`, `buildPackratPackage`,
`buildRepos`). It converts `packages` into `packrat.lock`, and per
package it reads only:
- `Source`: the repository *name*, or `github`/`gitlab`/`bitbucket`;
- `Repository`: the URL, which may be empty;
- `description.{Package, Version, Depends, Imports, LinkingTo}`;
- the git `Remote*` fields.

`platform` and `environment.r.requires` pick the R version.

**New module** `posit_connect/renv.rs`, mirroring rsconnect's
`standardizeRenvPackage` without network or R:
- **`Source: Repository`** packages get `Source` = the lockfile's
  repository name, and `Repository` = that name's URL from
  `R.Repositories`.
- **Git hosts** become a lowercase source with their `Remote*` fields.
- **`RemoteType: standard`** drops its `Remote*` fields.
- **DESCRIPTION fields.** The lockfile's string and array fields
  become `description`, minus Hash/Source/Repository/Requirements.
  `Requirements` becomes `Imports` when the lockfile has no
  `Depends`/`Imports`/`LinkingTo`.
- **`environment.r.requires`** is `~=X.Y.0`, from `R.Version`.
- **Refused:**
  - `Local`, unknown and Bioconductor packages;
  - a lockfile without `knitr`, `rmarkdown` and `jsonlite` (what q2's
    knitr engine loads; see `engine/knitr/*_tests.rs`);
  - Python chunks owned by knitr (reticulate);
  - no `renv.lock`.
- **`.Rprofile`.** A root `.Rprofile` that sources `renv/activate.R` or
  `packrat/init.R` ships with those lines commented out. That uses the
  new `bundle::Overrides` (bundle-only bytes, which feed both the
  checksum and the tar entry). The user's file is untouched.
- **No local R needed.** Publishing knitr content needs no R on the
  publisher's machine, because Pass 1 resolves engines without running
  code. A CLI test covers this.

**Verification:**
- Unit tests in `renv.rs`, `source.rs` and `bundle.rs`, plus 2 new CLI
  tests.
- `cargo nextest run -p quarto -p quarto-publish -p quarto-core`: 10068
  passed. Clippy is clean.
- **Real Connect.** The lockfile was a real `renv::snapshot()` of
  knitr, rmarkdown and jsonlite from this Mac's library: 25 CRAN
  packages, R 4.6.2. `renv` was installed into a temporary library under
  `~/.cache/q2-connect-e2e/`.
  - **Run A, R 4.6.2 as locked:** Connect refused with "no compatible
    environment … R version ~=4.6.0 (available versions: 4.5.2)", passed
    through to the user. This is the R twin of the Python finding.
  - **Run B, `R.Version` edited to 4.5.2** (simulating a project locked
    under 4.5):
    - Connect did the "manifest.json to packrat transformation" and
      installed all 25 packages (jsonlite 2.0.0, knitr 1.52,
      rmarkdown 2.32, …).
    - connect-quarto set `QUARTO_R=/opt/R/4.5.2/bin/Rscript`, and q2
      2.0.49 rendered both pages.
    - The served page shows `R 4.5.2 knitr 1.52 lib
      /connect/mnt/app/packrat/lib/…/4.5.2`.
  - **Run C, a typical renv project:** an `.Rprofile` with
    `source("renv/activate.R")` plus an option, and an `renv/activate.R`
    that calls `stop()`. The rest of the `.Rprofile` ran on Connect (the
    page shows `rprofile-ran`), and the activation line did not.
  - A server-side re-render passed (code 0).

### 2026-12-02 — Scope for merging #1451

P4 (interactive login) moved out to a standalone follow-up strand,
**bd-uww8gfzs**, so #1451 can merge and ship. Its design notes and open
questions are in `claude-notes/plans/2026-12-02-connect-interactive-login.md`.
What #1451 ships: P0, P1, P2, P3 and P6. Credentials are
non-interactive: flags, environment variables, or accounts already saved
by Quarto 1. Still open under the epic: P7 (user docs) and the optional
P5 (`q2 inspect`).
