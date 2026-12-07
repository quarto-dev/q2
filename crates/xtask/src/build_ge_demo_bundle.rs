//! `cargo xtask build-ge-demo-bundle` — build the git-epochs demo bundle.
//!
//! Goes from a branch checkout to `ge-demo-<commit>-darwin-arm64.tar.gz`:
//! `bin/q2` (the release build with the editor embed), `repo/` (the tracked
//! files of `vscode-sync-experiment` plus its built `dist`, all of
//! `ts-packages`, and the one helper the demo imports from
//! `q2-preview-spa`), `run-demo.sh`, `README.md` and `MANIFEST.json`.
//! Plan 2.1 of `claude-notes/plans/2026-12-06-ge-demo-bundle-epic/`.

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use crate::util::nested_command;

const EXT_DIR: &str = "vscode-sync-experiment";
const EDITOR_HELPER: &str = "q2-preview-spa/e2e/helpers/editor.ts";
const RELEASE_NOTES_TEMPLATE: &str = "vscode-sync-experiment/demo/bundle/RELEASE-NOTES.template.md";
const RELEASE_NOTES_TEXT: &str =
    include_str!("../../../vscode-sync-experiment/demo/bundle/RELEASE-NOTES.template.md");
/// Root files staged as they are. The root `package.json` is generated from the
/// closure (`root_manifest`); the lockfile is the repository's, pruned in place.
const ROOT_FILES: [&str; 3] = [".nvmrc", ".npmrc", "package-lock.json"];
/// The demo package whose workspace closure the bundle holds.
const DEMO_PACKAGE: &str = "quarto-hub-vscode";
/// Closure roots the extension does not declare: `e2e/helpers/hub` and
/// `src/core/test-support.ts` import `@quarto/quarto-sync-client/testing`
/// (plan 2.2, D6). `quarto_specifiers_in_the_demo_resolve_to_the_closure` guards the list.
const EXTRA_ROOTS: &[&str] = &["@quarto/quarto-sync-client"];
/// Entry points of the relative-import walk, relative to `repo/`. The `.mjs`
/// launchers reach their `.ts` file through `join(here, 'src', ...)`, not an
/// import, so the `.ts` files are listed too.
const IMPORT_ENTRIES: [&str; 4] = [
    "vscode-sync-experiment/demo/src/cli.ts",
    "vscode-sync-experiment/demo/src/run-all.ts",
    "vscode-sync-experiment/demo/launch.mjs",
    "vscode-sync-experiment/demo/run-all.mjs",
];

pub struct Options {
    pub skip_build: bool,
    pub out: Option<PathBuf>,
    /// Optional minisign secret key for a demo signature.
    pub sign_key: Option<PathBuf>,
}

/// Everything the manifest records. The clock and the file list are injected.
pub struct ManifestInput {
    pub commit: String,
    pub dirty: bool,
    pub built_at: String,
    pub built: bool,
    pub vscode_version: String,
    pub node_major: u32,
    /// (path relative to the bundle root, sha256 hex)
    pub files: Vec<(String, String)>,
}

pub fn manifest(m: &ManifestInput) -> Value {
    let files: serde_json::Map<String, Value> = m
        .files
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    json!({
        "commit": m.commit,
        "dirty": m.dirty,
        "builtAt": m.built_at,
        "built": m.built,
        "vscodeVersion": m.vscode_version,
        "nodeMajor": m.node_major,
        "arch": "arm64",
        "files": files,
    })
}

/// The CPU architecture of a Linux image (plan 6.3). One value carries every name that depends on it: the Docker
/// platform, the answer `docker version` must give, the artifact suffix, the directory of the Linux `q2`, and the
/// registry tag suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    Arm64,
    X64,
}

impl Arch {
    /// The value of `--arch`.
    pub fn flag(self) -> &'static str {
        match self {
            Arch::Arm64 => "arm64",
            Arch::X64 => "x64",
        }
    }

    /// `docker build --platform`.
    pub fn docker_platform(self) -> &'static str {
        match self {
            Arch::Arm64 => "linux/arm64",
            Arch::X64 => "linux/amd64",
        }
    }

    /// What `docker version --format '{{.Server.Os}}/{{.Server.Arch}}'` prints on a native server.
    pub fn docker_server_answer(self) -> &'static str {
        self.docker_platform()
    }

    /// The artifact and manifest `platform` suffix.
    pub fn suffix(self) -> &'static str {
        match self {
            Arch::Arm64 => "linux-arm64",
            Arch::X64 => "linux-x64",
        }
    }

    /// Where `build-q2.sh --arch` writes the Linux `q2`, relative to the repository root.
    pub fn q2_dir(self) -> &'static str {
        match self {
            Arch::Arm64 => "target/linux-arm64",
            Arch::X64 => "target/linux-x64",
        }
    }

    /// The suffix of this architecture's registry tag (`<commit>-arm64`, `<commit>-amd64`): Docker's own names.
    pub fn registry_suffix(self) -> &'static str {
        match self {
            Arch::Arm64 => "arm64",
            Arch::X64 => "amd64",
        }
    }
}

impl std::str::FromStr for Arch {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        match s {
            "arm64" => Ok(Arch::Arm64),
            "x64" => Ok(Arch::X64),
            other => Err(format!(
                "`{other}` is not an architecture; use arm64 or x64"
            )),
        }
    }
}

/// The architecture to build: an explicit `--arch` always wins, and otherwise the host's, so an arm64 Mac still
/// builds arm64 and an x86_64 machine builds x64. `host` is `std::env::consts::ARCH`.
pub fn resolve_arch(explicit: Option<Arch>, host: &str) -> Result<Arch> {
    if let Some(arch) = explicit {
        return Ok(arch);
    }
    match host {
        "aarch64" => Ok(Arch::Arm64),
        "x86_64" => Ok(Arch::X64),
        other => {
            bail!("cannot pick an architecture for host `{other}`; pass --arch arm64 or --arch x64")
        }
    }
}

/// Which platform's demo tree is staged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Darwin,
    Linux(Arch),
}

impl Target {
    pub fn suffix(self) -> &'static str {
        match self {
            Target::Darwin => "darwin-arm64",
            Target::Linux(arch) => arch.suffix(),
        }
    }

    /// `node-pty` ships a darwin-arm64 prebuild the bundle must carry; on Linux it has none and is built inside the
    /// image by `npm ci`, so there is nothing to check at staging time.
    pub fn checks_node_pty_prebuild(self) -> bool {
        self == Target::Darwin
    }

    /// The Docker image's files (`demo/image/`) are for Linux only.
    fn stages_image_files(self) -> bool {
        matches!(self, Target::Linux(_))
    }
}

/// The manifest for a target. The `platform` key is emitted for Linux only, so the macOS manifest is unchanged;
/// on Linux `arch` follows the architecture too.
pub fn manifest_for(m: &ManifestInput, target: Target) -> Value {
    let mut v = manifest(m);
    if let Target::Linux(arch) = target {
        v["platform"] = Value::String(arch.suffix().into());
        v["arch"] = Value::String(arch.flag().into());
    }
    v
}

pub fn bundle_name_for(commit: &str, target: Target) -> String {
    let short: String = commit.chars().take(9).collect();
    format!("ge-demo-{short}-{}", target.suffix())
}

pub fn bundle_name(commit: &str) -> String {
    bundle_name_for(commit, Target::Darwin)
}

/// Read the default `VSCODE_VERSION` from the text of `e2e/helpers/launch.ts`.
/// Only the default after `??` counts, never an environment override.
pub fn read_vscode_version(launch_ts: &str) -> Result<String> {
    let re = Regex::new(r"\?\?\s*'(\d+\.\d+\.\d+)'").expect("static regex");
    launch_ts
        .lines()
        .filter(|l| l.contains("VSCODE_VERSION"))
        .find_map(|l| re.captures(l).map(|c| c[1].to_string()))
        .context("could not find the VSCODE_VERSION default in launch.ts (expected `?? 'x.y.z'`)")
}

fn is_junk(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._")
}

fn has_excluded_component(rel: &Path) -> bool {
    rel.components().any(|c| {
        let n = c.as_os_str().to_string_lossy();
        n == "node_modules" || n == ".vscode-test" || is_junk(&n)
    })
}

/// (source, destination relative to the bundle root) for every staged entry.
/// `tracked` is the `git ls-files` list, so untracked junk cannot be staged.
/// The gitignored extension `dist` is an explicit allowlist entry (a directory).
/// `closure_dirs` are the repo-relative directories of the closure packages;
/// a `ts-packages` file is staged only inside one of them.
#[cfg(test)]
pub fn stage_plan(
    repo_root: &Path,
    tracked: &[PathBuf],
    closure_dirs: &BTreeSet<String>,
) -> Vec<(PathBuf, PathBuf)> {
    stage_plan_for(repo_root, tracked, closure_dirs, Target::Darwin)
}

/// `stage_plan` for a target: `demo/image/` is staged for Linux and never for darwin.
pub fn stage_plan_for(
    repo_root: &Path,
    tracked: &[PathBuf],
    closure_dirs: &BTreeSet<String>,
    target: Target,
) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for rel in tracked {
        if has_excluded_component(rel) {
            continue;
        }
        let r = rel.to_string_lossy().replace('\\', "/");
        if r == RELEASE_NOTES_TEMPLATE {
            continue; // input to the xtask, not part of the bundle
        }
        if !target.stages_image_files() && r.starts_with(&format!("{EXT_DIR}/demo/image/")) {
            continue;
        }
        let keep = r.starts_with(&format!("{EXT_DIR}/"))
            || closure_dirs.iter().any(|d| r.starts_with(&format!("{d}/")))
            || ROOT_FILES.contains(&r.as_str())
            || r == EDITOR_HELPER;
        if keep {
            out.push((repo_root.join(rel), Path::new("repo").join(rel)));
        }
    }
    out.push((
        repo_root.join(EXT_DIR).join("dist"),
        Path::new("repo").join(EXT_DIR).join("dist"),
    ));
    out
}

/// Directories of the workspace packages named by the root `package.json`'s
/// `workspaces` (entries are `dir` or `dir/*`), as name -> repo-relative dir.
fn workspace_packages(root: &Path) -> Result<BTreeMap<String, String>> {
    let top: Value = serde_json::from_str(&std::fs::read_to_string(root.join("package.json"))?)?;
    let mut dirs = Vec::new();
    for w in top["workspaces"].as_array().into_iter().flatten() {
        let w = w.as_str().context("non-string workspace entry")?;
        if let Some(parent) = w.strip_suffix("/*") {
            let Ok(rd) = std::fs::read_dir(root.join(parent)) else {
                continue;
            };
            for e in rd {
                let e = e?;
                if e.path().join("package.json").is_file() {
                    dirs.push(format!("{parent}/{}", e.file_name().to_string_lossy()));
                }
            }
        } else {
            dirs.push(w.to_string());
        }
    }
    let mut out = BTreeMap::new();
    for d in dirs {
        let Ok(text) = std::fs::read_to_string(root.join(&d).join("package.json")) else {
            continue;
        };
        let v: Value = serde_json::from_str(&text).with_context(|| format!("{d}/package.json"))?;
        if let Some(name) = v["name"].as_str() {
            out.insert(name.to_string(), d);
        }
    }
    Ok(out)
}

/// The workspace packages `seed` needs, as name -> repo-relative directory:
/// `seed`, `extra_roots`, and everything they reach through `dependencies`,
/// `devDependencies` and `optionalDependencies` entries that name a workspace
/// package. Registry dependencies are ignored; cycles terminate.
pub fn workspace_closure(
    root: &Path,
    seed: &str,
    extra_roots: &[&str],
) -> Result<BTreeMap<String, String>> {
    let all = workspace_packages(root)?;
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut queue: Vec<String> = std::iter::once(seed)
        .chain(extra_roots.iter().copied())
        .map(String::from)
        .collect();
    while let Some(name) = queue.pop() {
        if out.contains_key(&name) {
            continue;
        }
        let dir = all
            .get(&name)
            .with_context(|| format!("`{name}` is not a workspace package"))?;
        let v: Value = serde_json::from_str(&std::fs::read_to_string(
            root.join(dir).join("package.json"),
        )?)?;
        for key in ["dependencies", "devDependencies", "optionalDependencies"] {
            for dep in v[key].as_object().into_iter().flat_map(|m| m.keys()) {
                if all.contains_key(dep) {
                    queue.push(dep.clone());
                }
            }
        }
        out.insert(name, dir.clone());
    }
    Ok(out)
}

/// The `@quarto/<pkg>` packages that `texts` import (bare specifiers, with or
/// without a subpath, static or dynamic) and `have` lacks, sorted.
pub fn missing_quarto_packages(texts: &[String], have: &BTreeSet<String>) -> Vec<String> {
    let re = Regex::new(r#"['"](@quarto/[^/'"]+)(?:/[^'"]*)?['"]"#).expect("static regex");
    let mut missing = BTreeSet::new();
    for t in texts {
        for c in re.captures_iter(t) {
            if !have.contains(&c[1]) {
                missing.insert(c[1].to_string());
            }
        }
    }
    missing.into_iter().collect()
}

/// The staged root `package.json`: exactly the closure as workspaces, and the
/// repository's `engines` (the staged `.npmrc` makes it binding).
pub fn root_manifest(closure: &BTreeMap<String, String>, engines: &Value) -> Value {
    let workspaces: BTreeSet<&String> = closure.values().collect();
    json!({
        "name": "ge-demo-bundle",
        "private": true,
        "workspaces": workspaces,
        "engines": engines,
    })
}

/// Packages of `pruned_lock` whose locked version differs from `root_lock`, or
/// that `root_lock` lacks (so pruning re-resolved something). Empty for a pure subset.
pub fn lock_diff(root_lock: &Value, pruned_lock: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let root_pkgs = &root_lock["packages"];
    for (path, entry) in pruned_lock["packages"].as_object().into_iter().flatten() {
        if path.is_empty() {
            continue;
        }
        match root_pkgs.get(path) {
            None => out.push(format!("{path}: not in the root lockfile")),
            Some(r) => {
                // Workspace links and link targets carry no version.
                if r["version"] != entry["version"] {
                    out.push(format!(
                        "{path}: root {} vs pruned {}",
                        r["version"], entry["version"]
                    ));
                }
            }
        }
    }
    out
}

fn copy_entry(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        for e in walkdir::WalkDir::new(src).sort_by_file_name() {
            let e = e?;
            let rel = e.path().strip_prefix(src)?;
            if has_excluded_component(rel) {
                continue;
            }
            let to = dst.join(rel);
            if e.file_type().is_dir() {
                std::fs::create_dir_all(&to)?;
            } else {
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(e.path(), &to)
                    .with_context(|| format!("copying {}", e.path().display()))?;
            }
        }
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(src, dst).with_context(|| format!("copying {}", src.display()))?;
    Ok(())
}

/// Copy every planned entry under `bundle_root`.
pub fn copy_stage(plan: &[(PathBuf, PathBuf)], bundle_root: &Path) -> Result<()> {
    for (src, dst) in plan {
        copy_entry(src, &bundle_root.join(dst))?;
    }
    Ok(())
}

/// Write `<bundle_root>` as a gzip tarball whose entries are sorted and carry a
/// `<prefix>/` path. `mode_of` gives each file's mode (so the result does not
/// depend on the host filesystem); AppleDouble entries are skipped.
pub fn write_tarball(
    bundle_root: &Path,
    prefix: &str,
    tgz: &Path,
    mode_of: &dyn Fn(&Path) -> u32,
) -> Result<()> {
    let file = std::fs::File::create(tgz)?;
    let gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut ar = tar::Builder::new(gz);
    ar.mode(tar::HeaderMode::Deterministic);
    for e in walkdir::WalkDir::new(bundle_root).sort_by_file_name() {
        let e = e?;
        let rel = e.path().strip_prefix(bundle_root)?;
        if rel.as_os_str().is_empty() || has_excluded_component_junk(rel) {
            continue;
        }
        let name = Path::new(prefix).join(rel);
        let mut h = tar::Header::new_gnu();
        h.set_mtime(0);
        if e.file_type().is_dir() {
            h.set_entry_type(tar::EntryType::Directory);
            h.set_mode(0o755);
            h.set_size(0);
            ar.append_data(&mut h, &name, std::io::empty())?;
        } else {
            let data = std::fs::read(e.path())?;
            h.set_entry_type(tar::EntryType::Regular);
            h.set_mode(mode_of(rel));
            h.set_size(data.len() as u64);
            ar.append_data(&mut h, &name, data.as_slice())?;
        }
    }
    ar.into_inner()?.finish()?;
    Ok(())
}

fn has_excluded_component_junk(rel: &Path) -> bool {
    rel.components()
        .any(|c| is_junk(&c.as_os_str().to_string_lossy()))
}

/// Normalize `base_dir/target` lexically; `None` if it escapes the root.
fn join_normalized(base_dir: &Path, target: &str) -> Option<PathBuf> {
    let mut parts: Vec<std::ffi::OsString> = base_dir
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_os_string()),
            _ => None,
        })
        .collect();
    for c in Path::new(target).components() {
        match c {
            Component::Normal(n) => parts.push(n.to_os_string()),
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => {}
        }
    }
    Some(parts.iter().collect())
}

/// Every file reachable from `entries` through relative imports, entries
/// included. Paths are relative to `repo/`; `read` returns a file's text or
/// `None` when it is not staged. Errors when a target is missing or a relative
/// import escapes `repo/`.
///
/// One regex over each file's text; each target is tried as the literal path,
/// then with `.ts`, `.tsx`, `.mjs` appended, as `/index.ts`, and with `.js`
/// replaced by `.ts` (ts-packages write `from './client.js'` for `client.ts`).
/// Limits: it does not follow non-literal dynamic imports, `require` or bare
/// specifiers (plan 2.2's specifier test covers `@quarto/*`), and it matches
/// inside comments and strings, which can cause a false "missing target" but
/// never a false pass.
pub fn reachable_imports(
    entries: &[&str],
    read: impl Fn(&Path) -> Option<String>,
) -> Result<BTreeSet<PathBuf>> {
    let re = Regex::new(r#"(?s)(?:from\s*|import\s*\(\s*|import\s+)['"](\.{1,2}/[^'"]+)['"]"#)
        .expect("static regex");
    let mut seen = BTreeSet::new();
    let mut queue: Vec<PathBuf> = Vec::new();
    for e in entries {
        let p = PathBuf::from(e);
        if read(&p).is_none() {
            bail!("import-walk entry point {e} is not staged");
        }
        queue.push(p);
    }
    while let Some(file) = queue.pop() {
        if !seen.insert(file.clone()) {
            continue;
        }
        let ext = file.extension().and_then(|x| x.to_str()).unwrap_or("");
        if !matches!(ext, "ts" | "tsx" | "mjs" | "js") {
            continue;
        }
        let Some(text) = read(&file) else { continue };
        let dir = file.parent().unwrap_or(Path::new(""));
        for cap in re.captures_iter(&text) {
            let target = &cap[1];
            let Some(base) = join_normalized(dir, target) else {
                bail!(
                    "{}: relative import '{target}' escapes repo/",
                    file.display()
                );
            };
            let b = base.to_string_lossy().replace('\\', "/");
            let mut candidates = vec![
                b.clone(),
                format!("{b}.ts"),
                format!("{b}.tsx"),
                format!("{b}.mjs"),
                format!("{b}/index.ts"),
            ];
            if let Some(stem) = b.strip_suffix(".js") {
                candidates.push(format!("{stem}.ts"));
            }
            match candidates
                .iter()
                .map(PathBuf::from)
                .find(|c| read(c).is_some())
            {
                Some(found) => queue.push(found),
                None => bail!(
                    "{}: import '{target}' resolves to nothing in the stage (tried {})",
                    file.display(),
                    candidates.join(", ")
                ),
            }
        }
    }
    Ok(seen)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The `<bundle>.tar.gz.sha256` content: `"{hex}  {file_name}\n"` (two spaces,
/// the text-mode form that `shasum -a 256 -c` accepts).
pub fn sha256_line(tarball_bytes: &[u8], file_name: &str) -> String {
    format!("{}  {file_name}\n", sha256_hex(tarball_bytes))
}

/// Fill the release-notes template from the manifest. The tag is the literal
/// text `<tag>`; the public key appears only when `key` is given.
pub fn release_notes(manifest: &Value, key: Option<&str>) -> String {
    let get = |k: &str| match &manifest[k] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let commit = get("commit");
    let dirty_note = if manifest["dirty"] == Value::Bool(true) {
        "The working tree had uncommitted changes when this bundle was built."
    } else {
        ""
    };
    let public_key = key.unwrap_or("<public key>");
    RELEASE_NOTES_TEXT
        .replace("{{bundle}}", &bundle_name(&commit))
        .replace("{{commit}}", &commit)
        .replace("{{built_at}}", &get("builtAt"))
        .replace("{{vscode_version}}", &get("vscodeVersion"))
        .replace("{{node_major}}", &get("nodeMajor"))
        .replace("{{dirty_note}}", dirty_note)
        .replace("{{public_key}}", public_key)
}

/// The signing invocation: `minisign -Sm <tarball> -s <key>`. The key is
/// always passed explicitly; minisign prompts for its password.
pub fn sign_command(key: &Path, tarball: &Path) -> (&'static str, Vec<String>) {
    (
        "minisign",
        vec![
            "-Sm".into(),
            tarball.to_string_lossy().into_owned(),
            "-s".into(),
            key.to_string_lossy().into_owned(),
        ],
    )
}

/// `<path>` with its suffix replaced by `.pub`.
pub fn public_key_path(secret_key: &Path) -> PathBuf {
    secret_key.with_extension("pub")
}

/// A minisign public-key file is a comment line, then the key.
pub fn parse_public_key(pubfile: &str) -> Result<String> {
    pubfile
        .lines()
        .nth(1)
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .context("the public key file has no key on its second line")
}

/// Sign with minisign when given a key; returns the public key. Without a key
/// it says why it skipped and returns `None`.
pub fn sign_tarball(key: Option<&Path>, tarball: &Path) -> Result<Option<String>> {
    let Some(key) = key else {
        println!("- not signed: pass --sign-key <demo.key> to sign with a demo minisign key");
        return Ok(None);
    };
    let (prog, args) = sign_command(key, tarball);
    let status = std::process::Command::new(prog)
        .args(&args)
        .status()
        .with_context(|| format!("running {prog} (is minisign installed?)"))?;
    if !status.success() {
        bail!("{prog} failed ({status})");
    }
    let pub_path = public_key_path(key);
    let public = parse_public_key(
        &std::fs::read_to_string(&pub_path)
            .with_context(|| format!("reading {}", pub_path.display()))?,
    )?;
    Ok(Some(public))
}

/// The commands the owner runs to publish, with the tag left as a placeholder.
pub fn publish_commands(name: &str, signed: bool) -> String {
    let sig = if signed {
        format!(" {name}.tar.gz.minisig")
    } else {
        String::new()
    };
    format!(
        "gh release create <tag> --prerelease --notes-file RELEASE-NOTES.md {name}.tar.gz {name}.tar.gz.sha256{sig} --repo quarto-dev/q2"
    )
}

pub fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = nested_command("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("failed to run git")?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn step(name: &str, f: impl FnOnce() -> Result<()>) -> Result<()> {
    println!("━━━ {name} ━━━");
    f().with_context(|| format!("build step `{name}` failed"))
}

pub fn run_cmd(root: &Path, program: &str, args: &[&str]) -> Result<()> {
    let status = nested_command(program)
        .args(args)
        .current_dir(root)
        .status()
        .with_context(|| format!("failed to spawn {program}"))?;
    if !status.success() {
        bail!("{program} {} failed", args.join(" "));
    }
    Ok(())
}

fn preflight(root: &Path) -> Result<()> {
    let advice = "run `npm install` from the repository root (Node 24, `.nvmrc`), then `cargo xtask dev-setup`";
    // A stale install can have `node_modules` yet lack a tool the build runs.
    for tool in ["cross-env", "vite", "tsc"] {
        if !root.join("node_modules/.bin").join(tool).exists() {
            bail!("node_modules is missing or stale (no `{tool}`): {advice}");
        }
    }
    let ok = nested_command("wasm-bindgen")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        bail!("wasm-bindgen is not runnable: {advice}");
    }
    Ok(())
}

/// The demo's terminal server looks for the `node-pty` prebuild (and its
/// `spawn-helper`) under `prebuilds/<platform>-<arch>/`. The root install the
/// build already has must carry the darwin-arm64 one.
fn check_node_pty_prebuild(root: &Path) -> Result<()> {
    let dir = root.join("node_modules/node-pty/prebuilds/darwin-arm64");
    for f in ["pty.node", "spawn-helper"] {
        if !dir.join(f).is_file() {
            bail!(
                "{} is missing (reinstall with `npm install`)",
                dir.join(f).display()
            );
        }
    }
    Ok(())
}

/// Write the closure-only root `package.json` into the staged `repo/`, then prune
/// the copied lockfile to it with `npm install --package-lock-only` (which keeps
/// the tested versions and ignores `~/.npmrc` through an explicit registry; needs
/// the network). Fails if pruning changed or added a locked package.
fn write_root_manifest_and_lock(
    root: &Path,
    stage_repo: &Path,
    closure: &BTreeMap<String, String>,
) -> Result<()> {
    let top: Value = serde_json::from_str(&std::fs::read_to_string(root.join("package.json"))?)?;
    let m = root_manifest(closure, &top["engines"]);
    std::fs::write(
        stage_repo.join("package.json"),
        serde_json::to_string_pretty(&m)? + "\n",
    )?;
    let root_lock: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("package-lock.json"))?)?;
    step(
        "npm install --package-lock-only (prune the lockfile)",
        || {
            run_cmd(
                stage_repo,
                "npm",
                &[
                    "install",
                    "--package-lock-only",
                    "--ignore-scripts",
                    "--registry=https://registry.npmjs.org/",
                ],
            )
        },
    )?;
    let pruned: Value = serde_json::from_str(&std::fs::read_to_string(
        stage_repo.join("package-lock.json"),
    )?)?;
    let diff = lock_diff(&root_lock, &pruned);
    if !diff.is_empty() {
        bail!(
            "pruning the lockfile changed locked packages:\n  {}",
            diff.join("\n  ")
        );
    }
    Ok(())
}

#[cfg(unix)]
fn make_executable(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_p: &Path) -> Result<()> {
    Ok(())
}

fn mode_of(rel: &Path) -> u32 {
    let r = rel.to_string_lossy().replace('\\', "/");
    if r == "bin/q2" || r == "run-demo.sh" {
        0o755
    } else {
        0o644
    }
}

/// What staging found out about the tree, for the manifest.
pub struct Staged {
    pub bundle_root: PathBuf,
    pub commit: String,
    pub dirty: bool,
    pub vscode_version: String,
    pub node_major: u32,
}

/// The build step of the macOS bundle: the editor embed, the release `q2` and the extension `dist`.
fn build_darwin(root: &Path) -> Result<()> {
    preflight(root)?;
    step("build-hub-client-embed", crate::build_hub_client_embed::run)?;
    step("build-q2-preview-spa", crate::build_q2_preview_spa::run)?;
    step("cargo build --release --bin q2", || {
        run_cmd(root, "cargo", &["build", "--release", "--bin", "q2"])
    })?;
    build_extension(root)
}

/// Build the extension's `dist` (shared by the macOS bundle and the image).
pub fn build_extension(root: &Path) -> Result<()> {
    step("npm run build -w quarto-hub-vscode", || {
        run_cmd(root, "npm", &["run", "build", "-w", "quarto-hub-vscode"])
    })
}

/// The stage step, shared by the macOS bundle and the Linux image: the pruned tree under `repo/`, the root manifest and
/// lockfile, `bin/q2`, and the check that every import the demo can reach is staged. The caller adds what is specific to
/// its target and then writes the manifest (`write_manifest`).
pub fn stage(root: &Path, out_dir: &Path, target: Target, q2: &Path) -> Result<Staged> {
    let commit = git(root, &["rev-parse", "HEAD"])?.trim().to_string();
    let dirty = !git(root, &["status", "--porcelain", "--untracked-files=no"])?
        .trim()
        .is_empty();
    let launch_ts = std::fs::read_to_string(root.join(EXT_DIR).join("e2e/helpers/launch.ts"))?;
    let vscode_version = read_vscode_version(&launch_ts)?;
    let node_major: u32 = std::fs::read_to_string(root.join(".nvmrc"))?
        .trim()
        .trim_start_matches('v')
        .split('.')
        .next()
        .unwrap_or("")
        .parse()
        .context("could not read the Node major from .nvmrc")?;

    let tracked_raw = git(
        root,
        &[
            "ls-files",
            "-z",
            "--",
            EXT_DIR,
            "ts-packages",
            EDITOR_HELPER,
            ".nvmrc",
            ".npmrc",
            "package-lock.json",
        ],
    )?;
    let tracked: Vec<PathBuf> = tracked_raw
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();

    let name = bundle_name_for(&commit, target);
    let bundle_root = out_dir.join(&name);
    if bundle_root.exists() {
        std::fs::remove_dir_all(&bundle_root)?;
    }
    std::fs::create_dir_all(bundle_root.join("bin"))?;

    let closure = workspace_closure(root, DEMO_PACKAGE, EXTRA_ROOTS)?;
    let closure_dirs: BTreeSet<String> = closure.values().cloned().collect();
    copy_stage(
        &stage_plan_for(root, &tracked, &closure_dirs, target),
        &bundle_root,
    )?;
    if target.checks_node_pty_prebuild() {
        check_node_pty_prebuild(root)?;
    }
    write_root_manifest_and_lock(root, &bundle_root.join("repo"), &closure)?;
    std::fs::copy(q2, bundle_root.join("bin/q2"))
        .with_context(|| format!("copying {}", q2.display()))?;
    make_executable(&bundle_root.join("bin/q2"))?;

    // Every relative import the demo can reach must be staged.
    let repo_dir = bundle_root.join("repo");
    let reached = reachable_imports(&IMPORT_ENTRIES, |p| {
        std::fs::read_to_string(repo_dir.join(p)).ok()
    })
    .context("the staged tree is missing a file the demo imports")?;
    let texts: Vec<String> = reached
        .iter()
        .filter_map(|p| std::fs::read_to_string(repo_dir.join(p)).ok())
        .collect();
    let have: BTreeSet<String> = closure.keys().cloned().collect();
    let missing = missing_quarto_packages(&texts, &have);
    if !missing.is_empty() {
        bail!(
            "the demo imports workspace packages outside the closure: {}",
            missing.join(", ")
        );
    }
    Ok(Staged {
        bundle_root,
        commit,
        dirty,
        vscode_version,
        node_major,
    })
}

/// Hash every staged file, write `MANIFEST.json` and return it.
pub fn write_manifest(staged: &Staged, built: bool, target: Target) -> Result<Value> {
    let mut files = Vec::new();
    for e in walkdir::WalkDir::new(&staged.bundle_root).sort_by_file_name() {
        let e = e?;
        if e.file_type().is_file() {
            let rel = e.path().strip_prefix(&staged.bundle_root)?;
            files.push((
                rel.to_string_lossy().replace('\\', "/"),
                sha256_hex(&std::fs::read(e.path())?),
            ));
        }
    }
    let built_at =
        time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?;
    let m = manifest_for(
        &ManifestInput {
            commit: staged.commit.clone(),
            dirty: staged.dirty,
            built_at,
            built,
            vscode_version: staged.vscode_version.clone(),
            node_major: staged.node_major,
            files,
        },
        target,
    );
    std::fs::write(
        staged.bundle_root.join("MANIFEST.json"),
        serde_json::to_string_pretty(&m)? + "\n",
    )?;
    Ok(m)
}

pub fn run(opts: Options) -> Result<()> {
    let root = crate::verify::find_project_root()?;
    let ext_dist = root.join(EXT_DIR).join("dist");
    let q2 = root.join("target/release/q2");

    if opts.skip_build {
        if !q2.is_file() {
            bail!("--skip-build: {} is missing", q2.display());
        }
        if !ext_dist.is_dir() {
            bail!("--skip-build: {} is missing", ext_dist.display());
        }
    } else {
        build_darwin(&root)?;
    }

    let out_dir = opts
        .out
        .unwrap_or_else(|| root.join("target/ge-demo-bundle"));
    let staged = stage(&root, &out_dir, Target::Darwin, &q2)?;
    let bundle_root = staged.bundle_root.clone();
    let name = bundle_name_for(&staged.commit, Target::Darwin);
    let bundle_src = root.join(EXT_DIR).join("demo/bundle");
    for f in ["run-demo.sh", "README.md"] {
        std::fs::copy(bundle_src.join(f), bundle_root.join(f))
            .with_context(|| format!("copying demo/bundle/{f}"))?;
    }
    make_executable(&bundle_root.join("run-demo.sh"))?;
    let m = write_manifest(&staged, !opts.skip_build, Target::Darwin)?;

    let tgz = out_dir.join(format!("{name}.tar.gz"));
    write_tarball(&bundle_root, &name, &tgz, &mode_of)?;
    println!("✓ {}", tgz.display());

    let tgz_name = format!("{name}.tar.gz");
    let sha = out_dir.join(format!("{tgz_name}.sha256"));
    std::fs::write(&sha, sha256_line(&std::fs::read(&tgz)?, &tgz_name))?;
    println!("✓ {}", sha.display());

    let public_key = sign_tarball(opts.sign_key.as_deref(), &tgz)?;
    if public_key.is_some() {
        println!("✓ {}.minisig", tgz.display());
    }

    let notes = out_dir.join("RELEASE-NOTES.md");
    std::fs::write(&notes, release_notes(&m, public_key.as_deref()))?;
    println!("✓ {}", notes.display());

    println!(
        "\nTo publish (owner step; run from {}):\n  {}",
        out_dir.display(),
        publish_commands(&name, public_key.is_some())
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn sample_manifest() -> Value {
        manifest(&ManifestInput {
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            dirty: false,
            built_at: "2026-12-06T10:00:00Z".into(),
            built: true,
            vscode_version: "1.101.2".into(),
            node_major: 24,
            files: vec![],
        })
    }

    #[test]
    fn sha256_line_is_the_text_mode_form() {
        // sha256("abc")
        assert_eq!(
            sha256_line(b"abc", "x.tar.gz"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  x.tar.gz\n"
        );
    }

    #[test]
    fn release_notes_fill_every_placeholder() {
        let m = sample_manifest();
        for key in [None, Some("RWQexamplepublickey")] {
            let n = release_notes(&m, key);
            assert!(!n.contains("{{"), "unfilled placeholder: {n}");
            assert!(n.contains("0123456789abcdef0123456789abcdef01234567"));
            assert!(n.contains("2026-12-06T10:00:00Z"));
            assert!(n.contains("Apple Silicon"));
            assert!(n.contains("shasum -a 256 -c"));
            assert!(n.contains("xattr -dr com.apple.quarantine"));
            assert!(n.contains("minisign -G"));
            assert!(n.contains("minisign -Vm"));
            assert!(n.contains("<tag>"), "the tag stays a literal placeholder");
        }
    }

    #[test]
    fn release_notes_carry_the_public_key_only_when_given() {
        let m = sample_manifest();
        let with = release_notes(&m, Some("RWQexamplepublickey"));
        assert!(with.contains("-P RWQexamplepublickey"));
        let without = release_notes(&m, None);
        assert!(!without.contains("RWQ"));
        assert!(without.contains("-P <public key>"));
    }

    #[test]
    fn sign_command_uses_the_explicit_key() {
        let (prog, args) = sign_command(Path::new("/k/demo.key"), Path::new("/o/b.tar.gz"));
        assert_eq!(prog, "minisign");
        assert_eq!(args, ["-Sm", "/o/b.tar.gz", "-s", "/k/demo.key"]);
    }

    #[test]
    fn public_key_path_swaps_the_suffix() {
        assert_eq!(
            public_key_path(Path::new("/k/demo.key")),
            PathBuf::from("/k/demo.pub")
        );
    }

    #[test]
    fn parse_public_key_reads_the_second_line() {
        let pubfile = "untrusted comment: minisign public key 1234\nRWQabc123\n";
        assert_eq!(parse_public_key(pubfile).unwrap(), "RWQabc123");
        assert!(parse_public_key("only one line\n").is_err());
    }

    #[test]
    fn omitting_the_sign_key_skips_signing_without_failing() {
        let outcome = sign_tarball(None, Path::new("/o/b.tar.gz")).unwrap();
        assert!(outcome.is_none());
    }

    #[test]
    fn publish_commands_leave_the_tag_as_a_placeholder() {
        let c = publish_commands("b", true);
        assert!(c.contains("gh release create <tag> --prerelease"));
        assert!(c.contains("--notes-file RELEASE-NOTES.md"));
        assert!(c.contains("b.tar.gz.sha256"));
        assert!(c.contains("b.tar.gz.minisig"));
        assert!(!publish_commands("b", false).contains("minisig"));
    }

    #[test]
    fn the_release_notes_template_is_never_staged() {
        let tracked = vec![
            p("vscode-sync-experiment/demo/bundle/RELEASE-NOTES.template.md"),
            p("vscode-sync-experiment/demo/bundle/README.md"),
        ];
        let d = dests(&stage_plan(
            Path::new("/repo"),
            &tracked,
            &closure_dirs(&[]),
        ));
        assert!(!d.iter().any(|x| x.contains("RELEASE-NOTES")), "{d:?}");
        assert!(d.iter().any(|x| x.ends_with("demo/bundle/README.md")));
    }

    fn dests(plan: &[(PathBuf, PathBuf)]) -> Vec<String> {
        plan.iter()
            .map(|(_, d)| {
                let d = d.to_string_lossy().replace('\\', "/");
                d.strip_prefix("repo/")
                    .unwrap_or_else(|| panic!("{d} is not under repo/"))
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn stage_plan_selects_tracked_files_and_the_allowlist() {
        let root = Path::new("/repo");
        let tracked = vec![
            p("vscode-sync-experiment/demo/src/cli.ts"),
            p("vscode-sync-experiment/src/extension.ts"),
            p("vscode-sync-experiment/demo/.DS_Store"),
            p("vscode-sync-experiment/demo/journal/._micrograph.R"),
            p("ts-packages/quarto-sync-client/src/client.ts"),
            p(".nvmrc"),
            p(".npmrc"),
            p("package.json"),
            p("package-lock.json"),
            p("rust-toolchain.toml"),
            p("q2-preview-spa/e2e/helpers/editor.ts"),
            p("q2-preview-spa/e2e/helpers/gitRepo.ts"),
            p("q2-preview-spa/package.json"),
            p("target/release/q2"),
            p("crates/pampa/src/lib.rs"),
        ];
        let d = dests(&stage_plan(
            root,
            &tracked,
            &closure_dirs(&["ts-packages/quarto-sync-client"]),
        ));
        for want in [
            "vscode-sync-experiment/demo/src/cli.ts",
            "vscode-sync-experiment/src/extension.ts",
            "ts-packages/quarto-sync-client/src/client.ts",
            ".nvmrc",
            ".npmrc",
            "package-lock.json",
            "q2-preview-spa/e2e/helpers/editor.ts",
            "vscode-sync-experiment/dist",
        ] {
            assert!(d.iter().any(|x| x == want), "missing {want}: {d:?}");
        }
        for banned in [
            "rust-toolchain.toml",
            "package.json", // generated from the closure, never staged
            "q2-preview-spa/package.json",
            "q2-preview-spa/e2e/helpers/gitRepo.ts",
            "crates/pampa/src/lib.rs",
        ] {
            assert!(!d.iter().any(|x| x == banned), "staged {banned}");
        }
        assert!(!d.iter().any(|x| x.starts_with("target")));
        assert!(!d.iter().any(|x| x.contains(".DS_Store")));
        assert!(!d.iter().any(|x| x.contains("/._")));
    }

    #[test]
    fn stage_plan_excludes_node_modules_and_vscode_test() {
        let tracked = vec![
            p("vscode-sync-experiment/node_modules/x/index.js"),
            p("vscode-sync-experiment/.vscode-test/y"),
            p("ts-packages/a/node_modules/z.js"),
            p("ts-packages/a/src/a.ts"),
        ];
        let d = dests(&stage_plan(
            Path::new("/repo"),
            &tracked,
            &closure_dirs(&["ts-packages/a"]),
        ));
        assert!(!d.iter().any(|x| x.contains("node_modules")));
        assert!(!d.iter().any(|x| x.contains(".vscode-test")));
        assert!(d.iter().any(|x| x == "ts-packages/a/src/a.ts"));
    }

    fn input(dirty: bool, built: bool) -> ManifestInput {
        ManifestInput {
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            dirty,
            built_at: "2026-12-06T12:00:00Z".into(),
            built,
            vscode_version: "1.101.2".into(),
            node_major: 24,
            files: vec![("bin/q2".into(), "ab".repeat(32))],
        }
    }

    #[test]
    fn manifest_has_the_documented_keys() {
        let v = manifest(&input(true, false));
        assert_eq!(v["commit"], "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(v["dirty"], true);
        assert_eq!(v["builtAt"], "2026-12-06T12:00:00Z");
        assert_eq!(v["built"], false);
        assert_eq!(v["vscodeVersion"], "1.101.2");
        assert_eq!(v["nodeMajor"], 24);
        assert_eq!(v["arch"], "arm64");
        assert_eq!(v["files"]["bin/q2"], "ab".repeat(32));
        assert!(v["vscodeVersion"].is_string());
        assert!(v["nodeMajor"].is_number());
    }

    #[test]
    fn bundle_name_uses_nine_characters() {
        assert_eq!(
            bundle_name("0123456789abcdef0123456789abcdef01234567"),
            "ge-demo-012345678-darwin-arm64"
        );
    }

    // ---- plan 6.3: the Linux architecture ----

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn arch_names_the_docker_platform_the_server_answer_the_suffix_and_the_q2_dir() {
        assert_eq!(Arch::Arm64.docker_platform(), "linux/arm64");
        assert_eq!(Arch::X64.docker_platform(), "linux/amd64");
        assert_eq!(Arch::Arm64.docker_server_answer(), "linux/arm64");
        assert_eq!(Arch::X64.docker_server_answer(), "linux/amd64");
        assert_eq!(Arch::Arm64.suffix(), "linux-arm64");
        assert_eq!(Arch::X64.suffix(), "linux-x64");
        assert_eq!(Arch::Arm64.q2_dir(), "target/linux-arm64");
        assert_eq!(Arch::X64.q2_dir(), "target/linux-x64");
        assert_eq!(Arch::Arm64.registry_suffix(), "arm64");
        assert_eq!(Arch::X64.registry_suffix(), "amd64");
        assert_eq!(Arch::Arm64.flag(), "arm64");
        assert_eq!(Arch::X64.flag(), "x64");
    }

    #[test]
    fn arch_parses_the_two_flag_values_and_rejects_others_naming_both() {
        assert_eq!("arm64".parse::<Arch>().unwrap(), Arch::Arm64);
        assert_eq!("x64".parse::<Arch>().unwrap(), Arch::X64);
        let e = "amd64".parse::<Arch>().unwrap_err();
        assert!(e.contains("arm64") && e.contains("x64"), "{e}");
    }

    #[test]
    fn the_default_arch_is_the_hosts_and_an_explicit_one_wins() {
        assert_eq!(resolve_arch(None, "aarch64").unwrap(), Arch::Arm64);
        assert_eq!(resolve_arch(None, "x86_64").unwrap(), Arch::X64);
        assert_eq!(
            resolve_arch(Some(Arch::Arm64), "x86_64").unwrap(),
            Arch::Arm64
        );
        assert_eq!(resolve_arch(Some(Arch::X64), "aarch64").unwrap(), Arch::X64);
        let e = resolve_arch(None, "riscv64").unwrap_err().to_string();
        assert!(e.contains("--arch") && e.contains("riscv64"), "{e}");
    }

    #[test]
    fn the_linux_target_carries_its_arch_and_the_arm64_names_are_unchanged() {
        assert_eq!(Target::Linux(Arch::Arm64).suffix(), "linux-arm64");
        assert_eq!(Target::Linux(Arch::X64).suffix(), "linux-x64");
        assert_eq!(
            bundle_name_for(COMMIT, Target::Linux(Arch::Arm64)),
            "ge-demo-012345678-linux-arm64"
        );
        assert_eq!(
            bundle_name_for(COMMIT, Target::Linux(Arch::X64)),
            "ge-demo-012345678-linux-x64"
        );
        assert!(Target::Linux(Arch::X64).stages_image_files());
        assert!(!Target::Linux(Arch::X64).checks_node_pty_prebuild());
        assert!(!Target::Darwin.stages_image_files());
    }

    #[test]
    fn the_linux_manifest_platform_and_arch_follow_the_arch() {
        let arm = manifest_for(&input(false, true), Target::Linux(Arch::Arm64));
        assert_eq!(arm["platform"], "linux-arm64");
        assert_eq!(arm["arch"], "arm64");
        let x64 = manifest_for(&input(false, true), Target::Linux(Arch::X64));
        assert_eq!(x64["platform"], "linux-x64");
        assert_eq!(x64["arch"], "x64");
        // The macOS manifest is untouched.
        let darwin = manifest_for(&input(false, true), Target::Darwin);
        assert!(darwin.get("platform").is_none(), "{darwin}");
        assert_eq!(darwin["arch"], "arm64");
    }

    #[test]
    fn read_vscode_version_reads_the_default() {
        let line =
            "export const VSCODE_VERSION = process.env.QUARTO_HUB_E2E_VSCODE_VERSION ?? '1.101.2';";
        assert_eq!(read_vscode_version(line).unwrap(), "1.101.2");
        assert!(read_vscode_version("export const VSCODE_VERSION = 'latest';").is_err());
    }

    #[test]
    fn staging_a_fake_repository_produces_the_tree_and_records_dirty() {
        let repo = tempfile::tempdir().unwrap();
        let w = |rel: &str, body: &str| {
            let f = repo.path().join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, body).unwrap();
        };
        w("vscode-sync-experiment/demo/src/cli.ts", "x");
        w("vscode-sync-experiment/dist/extension.js", "y");
        w(".nvmrc", "24\n");
        let tracked = vec![p("vscode-sync-experiment/demo/src/cli.ts"), p(".nvmrc")];
        let out = tempfile::tempdir().unwrap();
        let plan = stage_plan(repo.path(), &tracked, &closure_dirs(&[]));
        copy_stage(&plan, out.path()).unwrap();
        assert!(
            out.path()
                .join("repo/vscode-sync-experiment/demo/src/cli.ts")
                .is_file()
        );
        assert!(
            out.path()
                .join("repo/vscode-sync-experiment/dist/extension.js")
                .is_file()
        );
        assert_eq!(
            std::fs::read_to_string(out.path().join("repo/.nvmrc")).unwrap(),
            "24\n"
        );
        assert_eq!(manifest(&input(true, true))["dirty"], true);
    }

    #[test]
    fn tarball_is_sorted_prefixed_modes_explicit_and_has_no_appledouble() {
        let src = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(src.path().join("bin")).unwrap();
        std::fs::write(src.path().join("bin/q2"), "q").unwrap();
        std::fs::write(src.path().join("README.md"), "r").unwrap();
        std::fs::write(src.path().join("._junk"), "j").unwrap();
        let out = tempfile::tempdir().unwrap();
        let tgz = out.path().join("b.tar.gz");
        write_tarball(src.path(), "bundle-x", &tgz, &|rel: &Path| {
            if rel == Path::new("bin/q2") {
                0o755
            } else {
                0o644
            }
        })
        .unwrap();
        let f = std::fs::File::open(&tgz).unwrap();
        let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(f));
        let mut names = vec![];
        let mut modes = std::collections::BTreeMap::new();
        for e in ar.entries().unwrap() {
            let e = e.unwrap();
            let n = e.path().unwrap().to_string_lossy().into_owned();
            modes.insert(n.clone(), e.header().mode().unwrap());
            names.push(n);
        }
        assert!(
            names.iter().all(|n| n.starts_with("bundle-x/")),
            "{names:?}"
        );
        assert!(!names.iter().any(|n| n.contains("._")), "{names:?}");
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert_eq!(modes["bundle-x/bin/q2"] & 0o777, 0o755);
        assert_eq!(modes["bundle-x/README.md"] & 0o777, 0o644);
    }

    fn reader(files: &'static [(&'static str, &'static str)]) -> impl Fn(&Path) -> Option<String> {
        move |path: &Path| {
            let s = path.to_string_lossy().replace('\\', "/");
            files
                .iter()
                .find(|(k, _)| *k == s)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn reachable_imports_resolves_targets_inside_the_stage() {
        static FILES: &[(&str, &str)] = &[
            (
                "vscode-sync-experiment/demo/src/cli.ts",
                "import { a } from './a.js';\nconst e = await import('../stories/hub');",
            ),
            (
                "vscode-sync-experiment/demo/src/a.ts",
                "export const a = 1;",
            ),
            (
                "vscode-sync-experiment/demo/stories/hub.ts",
                "import { g } from '../../../q2-preview-spa/e2e/helpers/editor';",
            ),
            (
                "q2-preview-spa/e2e/helpers/editor.ts",
                "export const g = 1;",
            ),
        ];
        let got =
            reachable_imports(&["vscode-sync-experiment/demo/src/cli.ts"], reader(FILES)).unwrap();
        let want: BTreeSet<PathBuf> = [
            "vscode-sync-experiment/demo/src/cli.ts",
            "vscode-sync-experiment/demo/src/a.ts",
            "vscode-sync-experiment/demo/stories/hub.ts",
            "q2-preview-spa/e2e/helpers/editor.ts",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn reachable_imports_fails_on_a_missing_target() {
        static FILES: &[(&str, &str)] = &[(
            "vscode-sync-experiment/demo/stories/hub.ts",
            "import { g } from '../../../q2-preview-spa/e2e/helpers/editor';",
        )];
        // editor.ts is unstaged: the walk must fail.
        assert!(
            reachable_imports(
                &["vscode-sync-experiment/demo/stories/hub.ts"],
                reader(FILES)
            )
            .is_err()
        );
    }

    #[test]
    fn reachable_imports_fails_on_escape() {
        static FILES: &[(&str, &str)] = &[("a.ts", "import x from '../../outside';")];
        assert!(reachable_imports(&["a.ts"], reader(FILES)).is_err());
    }
    fn closure_dirs(dirs: &[&str]) -> BTreeSet<String> {
        dirs.iter().map(|s| s.to_string()).collect()
    }

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// A fake workspace: (dir, package.json body).
    fn fake_workspace(pkgs: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let dirs: Vec<String> = pkgs.iter().map(|(d, _)| format!("\"{d}\"")).collect();
        std::fs::write(
            t.path().join("package.json"),
            format!(
                r#"{{"name":"root","workspaces":[{}],"engines":{{"node":"^24.0.0"}}}}"#,
                dirs.join(",")
            ),
        )
        .unwrap();
        for (d, body) in pkgs {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
            std::fs::write(t.path().join(d).join("package.json"), body).unwrap();
        }
        t
    }

    #[test]
    fn workspace_closure_follows_workspace_dependencies_transitively() {
        let t = fake_workspace(&[
            (
                "ext",
                r#"{"name":"ext","dependencies":{"@q/a":"*","left-pad":"1"},"devDependencies":{"@q/dev":"*"},"optionalDependencies":{"@q/opt":"*"}}"#,
            ),
            ("pkgs/a", r#"{"name":"@q/a","dependencies":{"@q/b":"*"}}"#),
            ("pkgs/b", r#"{"name":"@q/b"}"#),
            ("pkgs/dev", r#"{"name":"@q/dev"}"#),
            ("pkgs/opt", r#"{"name":"@q/opt"}"#),
            (
                "pkgs/extra",
                r#"{"name":"@q/extra","dependencies":{"@q/b":"*"}}"#,
            ),
            ("pkgs/other", r#"{"name":"@q/other"}"#),
        ]);
        let got = workspace_closure(t.path(), "ext", &["@q/extra"]).unwrap();
        let names: Vec<&str> = got.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["@q/a", "@q/b", "@q/dev", "@q/extra", "@q/opt", "ext"]
        );
        assert_eq!(got["@q/a"], "pkgs/a");
        assert!(!got.contains_key("@q/other"));
        assert!(!got.contains_key("left-pad"));
    }

    #[test]
    fn workspace_closure_survives_a_cycle() {
        let t = fake_workspace(&[
            ("a", r#"{"name":"a","dependencies":{"b":"*"}}"#),
            ("b", r#"{"name":"b","dependencies":{"a":"*"}}"#),
        ]);
        let got = workspace_closure(t.path(), "a", &[]).unwrap();
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn workspace_closure_fails_on_an_unknown_seed() {
        let t = fake_workspace(&[("a", r#"{"name":"a"}"#)]);
        assert!(workspace_closure(t.path(), "nope", &[]).is_err());
    }

    #[test]
    fn workspace_closure_of_the_real_repo_has_the_demo_packages() {
        let got = workspace_closure(&repo_root(), "quarto-hub-vscode", EXTRA_ROOTS).unwrap();
        let names: BTreeSet<&str> = got.keys().map(String::as_str).collect();
        let want: BTreeSet<&str> = [
            "quarto-hub-vscode",
            "@quarto/quarto-automerge-schema",
            "@quarto/quarto-git-epochs",
            "@quarto/share-url",
            "@quarto/quarto-sync-client",
        ]
        .into_iter()
        .collect();
        assert_eq!(names, want);
    }

    #[test]
    fn quarto_specifiers_in_the_demo_resolve_to_the_closure() {
        // Every @quarto/* specifier in the files reachable from the demo entry
        // points must be a closure package. The extension does not declare
        // @quarto/quarto-sync-client, so the closure from its declared
        // dependencies alone must fail this check.
        let root = repo_root();
        let read = |p: &Path| std::fs::read_to_string(root.join(p)).ok();
        let reached = reachable_imports(&IMPORT_ENTRIES, read).unwrap();
        let texts: Vec<String> = reached
            .iter()
            .filter_map(|p| std::fs::read_to_string(root.join(p)).ok())
            .collect();
        let full = workspace_closure(&root, "quarto-hub-vscode", EXTRA_ROOTS).unwrap();
        assert_eq!(
            missing_quarto_packages(&texts, &full.keys().cloned().collect()),
            Vec::<String>::new()
        );
        let declared_only = workspace_closure(&root, "quarto-hub-vscode", &[]).unwrap();
        let missing = missing_quarto_packages(&texts, &declared_only.keys().cloned().collect());
        assert_eq!(missing, vec!["@quarto/quarto-sync-client".to_string()]);
    }

    #[test]
    fn missing_quarto_packages_reads_subpaths_and_dynamic_imports() {
        let texts = vec![
            "import a from '@quarto/x/probe';\nawait import('@quarto/y');\nimport z from 'zod';"
                .to_string(),
        ];
        let have: BTreeSet<String> = ["@quarto/x".to_string()].into();
        assert_eq!(
            missing_quarto_packages(&texts, &have),
            vec!["@quarto/y".to_string()]
        );
    }

    #[test]
    fn root_manifest_lists_exactly_the_closure_and_keeps_engines() {
        let closure: BTreeMap<String, String> = [
            (
                "quarto-hub-vscode".to_string(),
                "vscode-sync-experiment".to_string(),
            ),
            (
                "@quarto/share-url".to_string(),
                "ts-packages/quarto-share-url".to_string(),
            ),
        ]
        .into();
        let engines = json!({"node": "^24.0.0"});
        let v = root_manifest(&closure, &engines);
        assert_eq!(
            v["workspaces"],
            json!(["ts-packages/quarto-share-url", "vscode-sync-experiment"])
        );
        assert_eq!(v["engines"]["node"], "^24.0.0");
        assert!(v.get("dependencies").is_none());
        assert!(!v.to_string().contains("hub-client"));
        assert!(!v.to_string().contains("quarto-hub-mcp"));
    }

    #[test]
    fn the_real_npmrc_and_extension_manifest_support_the_staged_root() {
        let root = repo_root();
        let npmrc = std::fs::read_to_string(root.join(".npmrc")).unwrap();
        assert!(npmrc.contains("engine-strict=true"));
        let ext: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("vscode-sync-experiment/package.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(ext["name"], "quarto-hub-vscode");
        assert!(ext["scripts"]["demo"].is_string());
        assert!(ext["scripts"]["demo:all"].is_string());
    }

    #[test]
    fn stage_plan_stages_only_the_closure_packages() {
        let tracked = vec![
            p("ts-packages/quarto-sync-client/src/client.ts"),
            p("ts-packages/quarto-hub-mcp/src/index.ts"),
            p("ts-packages/README.md"),
            p("vscode-sync-experiment/demo/bundle/fetch-vscode.mjs"),
        ];
        let d = dests(&stage_plan(
            Path::new("/repo"),
            &tracked,
            &closure_dirs(&["ts-packages/quarto-sync-client"]),
        ));
        assert!(
            d.iter()
                .any(|x| x == "ts-packages/quarto-sync-client/src/client.ts")
        );
        assert!(!d.iter().any(|x| x.contains("quarto-hub-mcp")));
        assert!(!d.iter().any(|x| x == "ts-packages/README.md"));
        assert!(
            d.iter()
                .any(|x| x == "vscode-sync-experiment/demo/bundle/fetch-vscode.mjs")
        );
    }

    #[test]
    fn the_fetch_vscode_helper_exists_and_uses_vscode_executable() {
        let f = repo_root().join("vscode-sync-experiment/demo/bundle/fetch-vscode.mjs");
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains("vscodeExecutable"));
        assert!(text.contains("e2e/helpers/launch.ts"));
        assert!(text.contains("--conditions=source"));
    }

    #[test]
    fn lock_diff_lists_changed_and_new_packages_and_is_empty_for_a_subset() {
        let root = json!({"packages": {
            "": {"name": "root"},
            "node_modules/a": {"version": "1.0.0"},
            "node_modules/b": {"version": "2.0.0"},
            "node_modules/c": {"version": "3.0.0"},
        }});
        let subset = json!({"packages": {
            "": {"name": "pruned"},
            "node_modules/a": {"version": "1.0.0"},
            "node_modules/c": {"version": "3.0.0"},
        }});
        assert!(lock_diff(&root, &subset).is_empty());
        let drifted = json!({"packages": {
            "node_modules/a": {"version": "1.0.1"},
            "node_modules/d": {"version": "9.0.0"},
            "node_modules/c": {"version": "3.0.0"},
        }});
        let d = lock_diff(&root, &drifted);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d.iter().any(|x| x.contains("node_modules/a")));
        assert!(d.iter().any(|x| x.contains("node_modules/d")));
    }
}
