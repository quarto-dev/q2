//! `cargo xtask pull-pandoc-resources`: keeps the `quarto-pandoc-resources`
//! subtree at [`PREFIX`] in sync.
//!
//! A sibling of `pull-extension-subtree`, not a row in its table: this one has
//! its own source policies, an integrity manifest and a rebase mode. The
//! operator's guide is `dev-docs/pandoc-resources-pull.md`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::util::nested_command;

/// Where the subtree lives.
pub const PREFIX: &str = "resources/pandoc-resources";
/// The q2-owned file that records the subtree's commit and hash.
pub const PINS_REL: &str = "dev-docs/pandoc-resources-pins.toml";
const REGISTRY_REL: &str = "resources/vendored.toml";
const ASSET_ID: &str = "pandoc-resources";
/// The vendored tree that `add` replaces.
const OLD_TREE: &str = "resources/pandoc-filters";
const MANIFEST_SUBJECT: &str = "SUBTREE-DEV manifest";
const READD_REF: &str = "refs/pandoc-resources/readd";
/// The first release a consumer can pull.
const FIRST_RELEASE: (u64, u64, u64) = (0, 1, 0);

/// The `manifest.json` of a GitHub release. A trait so tests can stand in.
pub trait ReleaseManifests {
    /// The `root_tree` recorded for `tag` of the `owner/name` repository.
    fn root_tree(&self, repo: &str, tag: &str) -> Result<String>;
}

/// Runs the narrow tests of `pull-check`. A trait so tests can stand in.
pub trait NarrowTests {
    fn run(&self, root: &Path) -> Result<()>;
}

pub struct Ctx<'a> {
    pub root: PathBuf,
    pub manifests: &'a dyn ReleaseManifests,
    pub dry_run: bool,
}

/// The text printed after a pull, naming the commands to run next.
pub fn rebuild_chain(tree_changed: bool) -> String {
    let mut text = String::from(
        "The embedded filters changed with the subtree. Rebuild, in order:\n\
         \x20 (cd hub-client && npm run build:wasm)\n\
         \x20 cargo xtask build-q2-preview-spa\n\
         \x20 cargo xtask build-hub-mcp-bundle\n\
         \x20 cargo xtask build-agents-docs\n\
         \x20 cargo build --bin q2\n",
    );
    if tree_changed {
        text.push_str(
            "The share tree hash moved, so regenerate the request golden (only \
             share_tree_version and job_id should change):\n\
             \x20 TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run \
             -p quarto-core golden_file\n\
             Re-record the pandoc recordings only after the carried patches are gone.\n",
        );
    }
    text
}

/// SHA-256 over the sorted `(path, bytes)` of every file under `dir`, the
/// same construction as `share_tree_version`.
pub fn tree_hash(dir: &Path) -> Result<String> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(dir) {
        let entry = entry.with_context(|| format!("walking {}", dir.display()))?;
        if entry.file_type().is_file() {
            let rel = entry
                .path()
                .strip_prefix(dir)
                .context("walked outside the tree")?
                .to_string_lossy()
                .replace('\\', "/");
            files.push((rel, entry.path().to_path_buf()));
        }
    }
    files.sort();
    let mut hasher = Sha256::new();
    for (rel, path) in files {
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        hasher.update((rel.len() as u64).to_le_bytes());
        hasher.update(rel.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn git_output(root: &Path, args: &[&str]) -> Result<std::process::Output> {
    nested_command("git")
        .current_dir(root)
        .args(args)
        .output()
        .with_context(|| format!("spawning `git {}`", args.join(" ")))
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = git_output(root, args)?;
    if !output.status.success() {
        bail!(
            "git {} failed (exit {:?}):\n{}",
            args.join(" "),
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn git_ok(root: &Path, args: &[&str]) -> Result<bool> {
    Ok(git_output(root, args)?.status.success())
}

fn require_clean(root: &Path) -> Result<()> {
    if !git(root, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        bail!("the working tree has uncommitted changes; commit them first");
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefKind<'a> {
    Sha,
    /// A `vMAJOR.MINOR.PATCH` tag, without `refs/tags/`.
    Tag(&'a str, (u64, u64, u64)),
    Other,
}

fn version_of(tag: &str) -> Option<(u64, u64, u64)> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

fn classify(git_ref: &str) -> RefKind<'_> {
    if (7..=40).contains(&git_ref.len()) && git_ref.bytes().all(|b| b.is_ascii_hexdigit()) {
        return RefKind::Sha;
    }
    let name = git_ref.strip_prefix("refs/tags/").unwrap_or(git_ref);
    match version_of(name) {
        Some(version) => RefKind::Tag(name, version),
        None => RefKind::Other,
    }
}

/// `--from` is local when it is a directory; anything else is a URL.
fn is_local(from: &str) -> bool {
    Path::new(from).is_dir()
}

/// `owner/name` of the repository whose releases describe tags from `from`.
fn release_repo(root: &Path, from: &str) -> Result<String> {
    let url = if is_local(from) {
        let text = std::fs::read_to_string(root.join(REGISTRY_REL))
            .with_context(|| format!("reading {REGISTRY_REL}"))?;
        asset_block(&text)?
            .lines()
            .find(|l| l.starts_with("upstream"))
            .and_then(|l| l.split("repo = \"").nth(1))
            .and_then(|l| l.split('"').next())
            .context("the registry asset names no upstream repo")?
            .to_string()
    } else {
        from.to_string()
    };
    let trimmed = url.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = trimmed.rsplit(['/', ':']);
    match (parts.next(), parts.next()) {
        (Some(name), Some(owner)) => Ok(format!("{owner}/{name}")),
        _ => bail!("cannot read an owner/name repository from {url}"),
    }
}

/// Fetch `what` from `from` and return its commit.
fn fetch(root: &Path, from: &str, what: &str) -> Result<String> {
    git(root, &["fetch", "--quiet", "--no-tags", from, what])?;
    git(root, &["rev-parse", "FETCH_HEAD^{commit}"])
}

/// A commit to bring in, and the version the registry records for it.
struct Source {
    commit: String,
    version: String,
}

/// The source policies: a commit id needs a local clone, a `v*` tag must be a
/// published release, and a branch name is allowed only when `branches` (the
/// first `add`, from a local clone).
fn resolve_source(ctx: &Ctx, from: &str, git_ref: &str, branches: bool) -> Result<Source> {
    let unpublished = || {
        anyhow::anyhow!(
            "ref {git_ref} is not a published release, or its tree id differs from \
             manifest.json; pass an existing v* tag (git ls-remote --tags {from} 'v*')"
        )
    };
    match classify(git_ref) {
        RefKind::Sha => {
            if !is_local(from) {
                bail!(
                    "a commit id selects the local policy, which needs --from to be a local \
                     clone; to pull a release, pass a v* tag"
                );
            }
            let full = git(
                Path::new(from),
                &["rev-parse", "--verify", &format!("{git_ref}^{{commit}}")],
            )?;
            let commit = fetch(&ctx.root, from, &full)?;
            Ok(Source {
                version: commit.clone(),
                commit,
            })
        }
        RefKind::Tag(tag, version) => {
            if version < FIRST_RELEASE {
                bail!("{tag} is older than the first release, v0.1.0");
            }
            let commit = fetch(&ctx.root, from, &format!("refs/tags/{tag}"))?;
            let tree = git(&ctx.root, &["rev-parse", &format!("{commit}^{{tree}}")])?;
            let repo = release_repo(&ctx.root, from)?;
            match ctx.manifests.root_tree(&repo, tag) {
                Ok(root_tree) if root_tree == tree => Ok(Source {
                    commit,
                    version: tag.to_string(),
                }),
                _ => Err(unpublished()),
            }
        }
        RefKind::Other if branches && is_local(from) => {
            let commit = fetch(&ctx.root, from, git_ref)?;
            Ok(Source {
                version: commit.clone(),
                commit,
            })
        }
        RefKind::Other => Err(unpublished()),
    }
}

fn subtree(root: &Path, verb: &str, commit: &str, message: &str) -> Result<()> {
    git(
        root,
        &[
            "subtree",
            verb,
            &format!("--prefix={PREFIX}"),
            "--squash",
            "-m",
            message,
            commit,
        ],
    )?;
    Ok(())
}

/// The lines of the registry asset, from its `id` to the next asset.
fn asset_block(registry: &str) -> Result<&str> {
    let start = registry
        .find(&format!("id = \"{ASSET_ID}\""))
        .with_context(|| format!("{REGISTRY_REL} has no `{ASSET_ID}` asset"))?;
    let rest = &registry[start..];
    Ok(&rest[..rest.find("[[").unwrap_or(rest.len())])
}

fn registry_version(registry: &str) -> Result<String> {
    asset_block(registry)?
        .lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|l| l.split('"').next())
        .map(str::to_string)
        .context("the registry asset has no version")
}

/// Replace the value of `key = "..."` on the first such line of `block`, which
/// is a slice of `text`. A trailing comment on the line is dropped.
fn replace_line(text: &str, block_start: usize, key: &str, value: &str) -> Result<String> {
    let needle = format!("\n{key} = \"");
    let at = text[block_start..]
        .find(&needle)
        .map(|i| block_start + i + 1)
        .with_context(|| format!("no `{key}` line to update"))?;
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    Ok(format!(
        "{}{key} = \"{value}\"{}",
        &text[..at],
        &text[end..]
    ))
}

const PINS_TEMPLATE: &str = "\
# Which commit of quarto-pandoc-resources the subtree at
# resources/pandoc-resources holds, and its hash.
# `cargo xtask pull-pandoc-resources` writes [subtree].

[subtree]
commit = \"\"
sha256 = \"\"
";

/// Write the integrity manifest and the registry version, and commit them.
fn record(ctx: &Ctx, commit: &str, version: &str) -> Result<()> {
    let root = &ctx.root;
    let pins_path = root.join(PINS_REL);
    let pins = std::fs::read_to_string(&pins_path).unwrap_or_else(|_| PINS_TEMPLATE.to_string());
    let section = pins
        .find("[subtree]")
        .with_context(|| format!("{PINS_REL} has no [subtree] table"))?;
    let pins = replace_line(&pins, section, "commit", commit)?;
    let pins = replace_line(&pins, section, "sha256", &tree_hash(&root.join(PREFIX))?)?;
    std::fs::create_dir_all(pins_path.parent().context("the pins file has no parent")?)?;
    std::fs::write(&pins_path, pins)?;

    let registry_path = root.join(REGISTRY_REL);
    let registry = std::fs::read_to_string(&registry_path)
        .with_context(|| format!("reading {REGISTRY_REL}"))?;
    let start = registry
        .find(&format!("id = \"{ASSET_ID}\""))
        .with_context(|| format!("{REGISTRY_REL} has no `{ASSET_ID}` asset"))?;
    std::fs::write(
        &registry_path,
        replace_line(&registry, start, "version", version)?,
    )?;

    git(root, &["add", PINS_REL, REGISTRY_REL])?;
    if !git_ok(root, &["diff", "--cached", "--quiet"])? {
        git(root, &["commit", "--quiet", "-m", MANIFEST_SUBJECT])?;
    }
    Ok(())
}

pub fn add(ctx: &Ctx, from: &str, git_ref: &str) -> Result<String> {
    if ctx.dry_run {
        return Ok(format!(
            "dry run: would `git rm` {OLD_TREE}, `git subtree add --squash` {git_ref} from {from} \
             at {PREFIX}, and commit {PINS_REL}"
        ));
    }
    let root = &ctx.root;
    require_clean(root)?;
    if root.join(PREFIX).exists() {
        bail!("{PREFIX} already exists; use `pull`");
    }
    let source = resolve_source(ctx, from, git_ref, true)?;
    if !git(root, &["ls-files", OLD_TREE])?.is_empty() {
        git(root, &["rm", "-r", "-q", OLD_TREE])?;
        git(
            root,
            &[
                "commit",
                "--quiet",
                "-m",
                "SUBTREE-DEV remove the vendored tree",
            ],
        )?;
    }
    subtree(
        root,
        "add",
        &source.commit,
        &format!("SUBTREE-DEV add {git_ref}"),
    )?;
    record(ctx, &source.commit, &source.version)?;
    Ok(format!(
        "added {} at {PREFIX}\n{}",
        source.commit,
        rebuild_chain(true)
    ))
}

/// Whether moving to `source` goes backwards.
fn is_downgrade(root: &Path, source: &Source) -> Result<bool> {
    let registry = std::fs::read_to_string(root.join(REGISTRY_REL))?;
    let current = registry_version(&registry)?;
    if let (Some(old), Some(new)) = (version_of(&current), version_of(&source.version)) {
        return Ok(new < old);
    }
    let pins = std::fs::read_to_string(root.join(PINS_REL))?;
    let Some(old) = pins
        .lines()
        .find_map(|l| l.strip_prefix("commit = \""))
        .map(|l| l.trim_end_matches('"'))
    else {
        return Ok(false);
    };
    Ok(
        old != source.commit
            && git_ok(root, &["merge-base", "--is-ancestor", &source.commit, old])?,
    )
}

pub fn pull(ctx: &Ctx, from: &str, git_ref: &str) -> Result<String> {
    if ctx.dry_run {
        return Ok(format!(
            "dry run: would `git subtree merge --squash` {git_ref} from {from} into {PREFIX} and \
             commit {PINS_REL}"
        ));
    }
    let root = &ctx.root;
    require_clean(root)?;
    if !root.join(PREFIX).is_dir() {
        bail!("{PREFIX} does not exist; use `add`");
    }
    let source = resolve_source(ctx, from, git_ref, false)?;
    let direction = if is_downgrade(root, &source)? {
        "downgrade"
    } else {
        "pull"
    };
    let before = tree_hash(&root.join(PREFIX))?;
    subtree(
        root,
        "merge",
        &source.commit,
        &format!("SUBTREE-DEV pull {git_ref}"),
    )?;
    let changed = before != tree_hash(&root.join(PREFIX))?;
    record(ctx, &source.commit, &source.version)?;
    Ok(format!(
        "{direction}: {PREFIX} is at {}\n{}",
        source.commit,
        rebuild_chain(changed)
    ))
}

/// The squash commit of the latest subtree merge reachable from `tip` by
/// first parents.
fn latest_squash(root: &Path, tip: &str) -> Result<Option<String>> {
    for merge in git(root, &["rev-list", "--first-parent", "--merges", tip])?.lines() {
        let second = git(root, &["rev-parse", &format!("{merge}^2")])?;
        if is_squash_commit(root, &second)? {
            return Ok(Some(second));
        }
    }
    Ok(None)
}

fn is_squash_commit(root: &Path, commit: &str) -> Result<bool> {
    let dir = format!("git-subtree-dir: {PREFIX}");
    Ok(git(root, &["log", "-1", "--format=%B", commit])?
        .lines()
        .any(|l| l.trim_end() == dir))
}

/// Replay the commits of `onto..HEAD` that are not the subtree's own onto
/// `onto`, leaving the branch without the subtree. Saves the old tip in
/// [`READD_REF`] first.
fn strip_and_replay(root: &Path, onto: &str) -> Result<()> {
    let onto = git(
        root,
        &["rev-parse", "--verify", &format!("{onto}^{{commit}}")],
    )?;
    let base = git(root, &["merge-base", "HEAD", &onto])?;
    let range = format!("{base}..HEAD");
    let mut keep = Vec::new();
    let mut found = false;
    for line in git(
        root,
        &[
            "rev-list",
            "--reverse",
            "--first-parent",
            "--parents",
            &range,
        ],
    )?
    .lines()
    {
        let mut ids = line.split(' ');
        let commit = ids.next().context("empty rev-list line")?;
        let parents: Vec<&str> = ids.collect();
        if parents.len() > 1 {
            if parents.len() == 2 && is_squash_commit(root, parents[1])? {
                found = true;
                continue;
            }
            bail!(
                "{commit} is a merge that is not a subtree merge of {PREFIX}; replaying would \
                 drop its conflict resolution, so squash or rebase it away first"
            );
        }
        if git(root, &["log", "-1", "--format=%s", commit])? == MANIFEST_SUBJECT {
            continue;
        }
        if !git(
            root,
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-r",
                commit,
                "--",
                PREFIX,
            ],
        )?
        .is_empty()
        {
            bail!("{commit} edits {PREFIX}; change quarto-pandoc-resources and pull instead");
        }
        keep.push(commit.to_string());
    }
    if !found {
        bail!("no subtree commits of {PREFIX} in {range}; nothing to re-add");
    }

    git(root, &["update-ref", READD_REF, "HEAD"])?;
    if keep.is_empty() {
        git(root, &["reset", "--quiet", "--hard", &onto])?;
        return Ok(());
    }
    let todo = root.join(git(
        root,
        &["rev-parse", "--git-path", "pandoc-resources-todo"],
    )?);
    let lines: String = keep.iter().map(|c| format!("pick {c}\n")).collect();
    std::fs::write(&todo, lines)?;
    // Git runs the editor through `sh`, which takes forward slashes on every
    // platform, and appends the todo file to overwrite.
    let editor = format!("cp '{}'", todo.to_string_lossy().replace('\\', "/"));
    let output = nested_command("git")
        .current_dir(root)
        .env("GIT_SEQUENCE_EDITOR", editor)
        .args([
            "-c",
            "rebase.updateRefs=false",
            "-c",
            "rebase.autoStash=false",
            "-c",
            "rebase.missingCommitsCheck=ignore",
            "rebase",
            "--quiet",
            "-i",
            "--onto",
            &onto,
            &base,
        ])
        .output()
        .context("spawning `git rebase`")?;
    if !output.status.success() {
        bail!(
            "the rebase stopped:\n{}\nresolve it, run `git rebase --continue`, then run \
             `re-add` again with the same options",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_file(&todo).ok();
    Ok(())
}

pub fn re_add(ctx: &Ctx, onto: &str, from: Option<&str>, git_ref: Option<&str>) -> Result<String> {
    let new = match (from, git_ref) {
        (Some(from), Some(git_ref)) => Some((from, git_ref)),
        (None, None) => None,
        (None, Some(_)) => bail!("--ref needs --from"),
        (Some(_), None) => bail!("--from needs --ref"),
    };
    if ctx.dry_run {
        return Ok(format!(
            "dry run: would drop the subtree commits since {onto}, replay the rest onto it, and \
             re-add {PREFIX} at {}",
            new.map_or("the recorded split", |(_, r)| r)
        ));
    }
    let root = &ctx.root;
    require_clean(root)?;
    for state in ["rebase-merge", "rebase-apply"] {
        if root
            .join(git(root, &["rev-parse", "--git-path", state])?)
            .exists()
        {
            bail!("a rebase is in progress; finish it with `git rebase --continue` first");
        }
    }
    // Check the new source before touching anything.
    let source = match new {
        Some((from, git_ref)) => Some(resolve_source(ctx, from, git_ref, false)?),
        None => None,
    };

    let stripped = git_ok(root, &["rev-parse", "--verify", "--quiet", READD_REF])?
        && !root.join(PREFIX).exists();
    if !stripped {
        strip_and_replay(root, onto)?;
    }

    match source {
        Some(source) => {
            subtree(root, "add", &source.commit, "SUBTREE-DEV re-add")?;
            record(ctx, &source.commit, &source.version)?;
        }
        None => re_add_recorded(ctx)?,
    }
    git(root, &["update-ref", "-d", READD_REF])?;
    Ok(format!(
        "re-added {PREFIX}; the commits now follow {onto}\n{}",
        rebuild_chain(false)
    ))
}

/// Re-add the tree the stripped squash commit held, with the same trailers. A
/// squash commit's tree is the subtree at its root, so this needs no object
/// from the source repository.
fn re_add_recorded(ctx: &Ctx) -> Result<()> {
    let root = &ctx.root;
    let squash = latest_squash(root, READD_REF)?.context("the saved tip has no subtree merge")?;
    let split = git(root, &["log", "-1", "--format=%B", &squash])?
        .lines()
        .find_map(|l| l.strip_prefix("git-subtree-split: "))
        .map(str::to_string)
        .context("the squash commit has no git-subtree-split trailer")?;
    let old_registry = git(root, &["show", &format!("{READD_REF}:{REGISTRY_REL}")])?;
    let version = registry_version(&old_registry)?;

    let tree = git(root, &["rev-parse", &format!("{squash}^{{tree}}")])?;
    let subject = format!("Squashed '{PREFIX}/' content from commit {split}");
    let trailers = format!("git-subtree-dir: {PREFIX}\ngit-subtree-split: {split}");
    let new_squash = git(
        root,
        &["commit-tree", &tree, "-m", &subject, "-m", &trailers],
    )?;
    git(
        root,
        &["read-tree", &format!("--prefix={PREFIX}/"), "-u", &tree],
    )?;
    let merged = git(root, &["write-tree"])?;
    let merge = git(
        root,
        &[
            "commit-tree",
            &merged,
            "-p",
            "HEAD",
            "-p",
            &new_squash,
            "-m",
            "SUBTREE-DEV re-add",
        ],
    )?;
    git(root, &["update-ref", "HEAD", &merge])?;
    record(ctx, &split, &version)
}

/// Pull any ref into a throwaway branch and run the narrow tests there. Writes
/// no manifest and leaves the checkout as it found it.
pub fn pull_check(ctx: &Ctx, from: &str, git_ref: &str, tests: &dyn NarrowTests) -> Result<String> {
    if ctx.dry_run {
        return Ok(format!(
            "dry run: would pull {git_ref} from {from} into a throwaway branch and run the narrow \
             tests"
        ));
    }
    let root = &ctx.root;
    require_clean(root)?;
    let original = if git_ok(root, &["symbolic-ref", "--quiet", "HEAD"])? {
        git(root, &["symbolic-ref", "--short", "HEAD"])?
    } else {
        git(root, &["rev-parse", "HEAD"])?
    };
    let commit = fetch(root, from, git_ref)?;
    let branch = format!("pull-check/{}", std::process::id());
    git(root, &["switch", "--quiet", "-c", &branch])?;

    let verb = if root.join(PREFIX).is_dir() {
        "merge"
    } else {
        "add"
    };
    let result = subtree(root, verb, &commit, "SUBTREE-DEV pull-check")
        .context("the pull did not merge cleanly")
        .and_then(|()| tests.run(root));

    if git_ok(root, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])? {
        git(root, &["merge", "--abort"])?;
    }
    git(root, &["reset", "--quiet", "--hard"])?;
    git(root, &["switch", "--quiet", &original])?;
    git(root, &["branch", "--quiet", "-D", &branch])?;
    result?;
    Ok(format!("{commit} pulls cleanly and the narrow tests pass"))
}

/// The release manifest, downloaded with `gh`.
struct GhManifests;

impl ReleaseManifests for GhManifests {
    fn root_tree(&self, repo: &str, tag: &str) -> Result<String> {
        let output = std::process::Command::new("gh")
            .args(["release", "download", tag, "--repo", repo])
            .args(["--pattern", "manifest.json", "--output", "-"])
            .output()
            .context("spawning `gh release download`")?;
        if !output.status.success() {
            bail!(
                "gh release download {tag} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let manifest: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        manifest["root_tree"]
            .as_str()
            .map(str::to_string)
            .context("manifest.json has no root_tree")
    }
}

/// The narrow tests of the pull-day guide.
const NARROW_TESTS: &str = "binary(integration) & (test(pandoc_filters) | test(pandoc_shim) | \
                            test(pandoc_goldens) | test(tex_goldens) | test(pandoc_replay_identity))";

struct CargoTests;

impl NarrowTests for CargoTests {
    fn run(&self, root: &Path) -> Result<()> {
        let status = nested_command("cargo")
            .current_dir(root)
            .args(["nextest", "run", "-p", "quarto-core", "-E", NARROW_TESTS])
            .status()
            .context("spawning `cargo nextest`")?;
        if !status.success() {
            bail!("the narrow tests failed");
        }
        Ok(())
    }
}

#[derive(clap::Subcommand)]
pub enum Mode {
    /// Replace the vendored tree with the subtree. A branch or commit id needs
    /// a local --from; a v* tag must be a published release.
    Add {
        #[arg(long)]
        from: String,
        #[arg(long = "ref")]
        git_ref: String,
    },
    /// Pull a commit id from a local clone, or a released v* tag (an older one
    /// downgrades).
    Pull {
        #[arg(long)]
        from: String,
        #[arg(long = "ref")]
        git_ref: String,
    },
    /// Drop the subtree commits, replay the rest onto --onto, and add the
    /// subtree again at the recorded split, or at --from and --ref.
    ReAdd {
        #[arg(long, default_value = "origin/main")]
        onto: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long = "ref")]
        git_ref: Option<String>,
    },
    /// Pull any ref into a throwaway branch and run the narrow tests.
    PullCheck {
        #[arg(long)]
        from: String,
        #[arg(long = "ref")]
        git_ref: String,
    },
}

pub fn run(mode: Mode, dry_run: bool) -> Result<()> {
    let ctx = Ctx {
        root: crate::pull_extension_subtree::subtree_root()?,
        manifests: &GhManifests,
        dry_run,
    };
    let message = match &mode {
        Mode::Add { from, git_ref } => add(&ctx, from, git_ref),
        Mode::Pull { from, git_ref } => pull(&ctx, from, git_ref),
        Mode::ReAdd {
            onto,
            from,
            git_ref,
        } => re_add(&ctx, onto, from.as_deref(), git_ref.as_deref()),
        Mode::PullCheck { from, git_ref } => pull_check(&ctx, from, git_ref, &CargoTests),
    }?;
    println!("{message}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use tempfile::TempDir;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = nested_command("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init(dir: &Path) {
        git(dir, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.email", "xtask-test@example.com"),
            ("user.name", "xtask test"),
            ("core.autocrlf", "false"),
            ("protocol.file.allow", "always"),
        ] {
            git(dir, &["config", k, v]);
        }
    }

    fn write(dir: &Path, rel: &str, content: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn commit(dir: &Path, message: &str) -> String {
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", message]);
        git(dir, &["rev-parse", "HEAD"])
    }

    struct Fixture {
        upstream: TempDir,
        consumer: TempDir,
        v009: String,
        v010: String,
        v020: String,
    }

    const REGISTRY: &str = r#"[[asset]]
id = "pandoc-resources"
title = "t"
paths = ["resources/pandoc-resources"]
version = "none"
upstream = { kind = "git", repo = "https://github.com/quarto-dev/quarto-pandoc-resources", track = "tags", tag_prefix = "v" }

[[asset]]
id = "other"
version = "v1"
"#;

    impl Fixture {
        fn new() -> Self {
            let upstream = TempDir::new().unwrap();
            init(upstream.path());
            write(upstream.path(), "filters/main.lua", "return 1\n");
            write(upstream.path(), "README.md", "repo\n");
            commit(upstream.path(), "one");
            git(upstream.path(), &["tag", "v0.0.9"]);
            let v009 = git(upstream.path(), &["rev-parse", "HEAD"]);
            write(upstream.path(), "filters/main.lua", "return 2\n");
            let v010 = commit(upstream.path(), "two");
            git(upstream.path(), &["tag", "-a", "v0.1.0", "-m", "v0.1.0"]);
            write(upstream.path(), "filters/extra.lua", "return 3\n");
            let v020 = commit(upstream.path(), "three");
            git(upstream.path(), &["tag", "-a", "v0.2.0", "-m", "v0.2.0"]);

            let consumer = TempDir::new().unwrap();
            init(consumer.path());
            write(
                consumer.path(),
                "resources/pandoc-filters/main.lua",
                "old\n",
            );
            write(consumer.path(), "resources/vendored.toml", REGISTRY);
            write(consumer.path(), "src.txt", "one\n");
            commit(consumer.path(), "initial");
            Fixture {
                upstream,
                consumer,
                v009,
                v010,
                v020,
            }
        }

        fn from(&self) -> String {
            self.upstream.path().to_string_lossy().into_owned()
        }

        fn root(&self) -> &Path {
            self.consumer.path()
        }

        fn tree(&self, commit: &str) -> String {
            git(
                self.upstream.path(),
                &["rev-parse", &format!("{commit}^{{tree}}")],
            )
        }

        fn manifests(&self) -> FakeManifests {
            let trees = [
                ("v0.0.9", &self.v009),
                ("v0.1.0", &self.v010),
                ("v0.2.0", &self.v020),
            ]
            .into_iter()
            .map(|(tag, c)| (tag.to_string(), self.tree(c)))
            .collect();
            FakeManifests {
                trees,
                asked: RefCell::new(Vec::new()),
            }
        }

        fn pins(&self) -> String {
            std::fs::read_to_string(self.root().join(PINS_REL)).unwrap()
        }

        fn assert_manifest_verifies(&self) {
            let recorded = self
                .pins()
                .lines()
                .find_map(|l| l.strip_prefix("sha256 = \""))
                .unwrap()
                .trim_end_matches('"')
                .to_string();
            assert_eq!(recorded, tree_hash(&self.root().join(PREFIX)).unwrap());
        }

        fn assert_clean(&self) {
            assert_eq!(git(self.root(), &["status", "--porcelain"]), "");
        }
    }

    struct FakeManifests {
        trees: HashMap<String, String>,
        asked: RefCell<Vec<String>>,
    }

    impl ReleaseManifests for FakeManifests {
        fn root_tree(&self, repo: &str, tag: &str) -> Result<String> {
            self.asked.borrow_mut().push(format!("{repo} {tag}"));
            self.trees
                .get(tag)
                .cloned()
                .context("release has no manifest.json")
        }
    }

    fn ctx<'a>(f: &Fixture, m: &'a FakeManifests) -> Ctx<'a> {
        Ctx {
            root: f.root().to_path_buf(),
            manifests: m,
            dry_run: false,
        }
    }

    fn read(f: &Fixture, rel: &str) -> String {
        std::fs::read_to_string(f.root().join(rel)).unwrap()
    }

    #[test]
    fn add_replaces_the_vendored_tree_and_writes_the_manifest() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), "main").unwrap();
        assert!(!f.root().join("resources/pandoc-filters").exists());
        assert_eq!(
            read(&f, &format!("{PREFIX}/filters/main.lua")),
            "return 2\n"
        );
        assert!(f.pins().contains(&format!("commit = \"{}\"", f.v020)));
        assert!(read(&f, "resources/vendored.toml").contains(&format!("version = \"{}\"", f.v020)));
        assert!(read(&f, "resources/vendored.toml").contains("version = \"v1\""));
        f.assert_manifest_verifies();
        f.assert_clean();
        assert!(
            m.asked.borrow().is_empty(),
            "a branch add reads no manifest"
        );
    }

    #[test]
    fn a_hand_edit_changes_the_tree_hash() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), "main").unwrap();
        let before = tree_hash(&f.root().join(PREFIX)).unwrap();
        write(f.root(), &format!("{PREFIX}/filters/main.lua"), "edited\n");
        assert_ne!(before, tree_hash(&f.root().join(PREFIX)).unwrap());
    }

    #[test]
    fn a_local_sha_pulls_without_reading_a_manifest() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        pull(&ctx(&f, &m), &f.from(), &f.v020[..10]).unwrap();
        assert!(f.root().join(PREFIX).join("filters/extra.lua").is_file());
        f.assert_manifest_verifies();
        f.assert_clean();
        assert!(m.asked.borrow().is_empty());
    }

    #[test]
    fn a_remote_sha_is_refused() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        let err = pull(&ctx(&f, &m), "https://example.invalid/o/r", &f.v020)
            .unwrap_err()
            .to_string();
        assert!(err.contains("local clone"), "{err}");
    }

    #[test]
    fn a_tag_below_the_first_release_is_refused() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        let err = pull(&ctx(&f, &m), &f.from(), "v0.0.9")
            .unwrap_err()
            .to_string();
        assert!(err.contains("v0.1.0"), "{err}");
    }

    #[test]
    fn an_older_tag_downgrades_and_leaves_a_verifying_manifest() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), "v0.2.0").unwrap();
        let out = pull(&ctx(&f, &m), &f.from(), "refs/tags/v0.1.0").unwrap();
        assert!(out.contains("downgrade"), "{out}");
        assert!(!f.root().join(PREFIX).join("filters/extra.lua").exists());
        assert!(read(&f, "resources/vendored.toml").contains("version = \"v0.1.0\""));
        f.assert_manifest_verifies();
        f.assert_clean();
        assert_eq!(
            m.asked.borrow().last().unwrap(),
            "quarto-dev/quarto-pandoc-resources v0.1.0"
        );
    }

    #[test]
    fn a_tag_whose_tree_differs_from_the_manifest_is_refused() {
        let f = Fixture::new();
        let mut m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        m.trees.insert("v0.2.0".into(), "0".repeat(40));
        let err = pull(&ctx(&f, &m), &f.from(), "v0.2.0")
            .unwrap_err()
            .to_string();
        assert_eq!(
            err,
            format!(
                "ref v0.2.0 is not a published release, or its tree id differs from \
                 manifest.json; pass an existing v* tag (git ls-remote --tags {} 'v*')",
                f.from()
            )
        );
        assert!(!f.root().join(PREFIX).join("filters/extra.lua").exists());
        f.assert_clean();
    }

    #[test]
    fn a_tag_whose_tree_matches_pulls() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        pull(&ctx(&f, &m), &f.from(), "v0.2.0").unwrap();
        assert!(f.root().join(PREFIX).join("filters/extra.lua").is_file());
        assert!(read(&f, "resources/vendored.toml").contains("version = \"v0.2.0\""));
    }

    #[test]
    fn a_branch_name_is_refused_by_pull() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        let err = pull(&ctx(&f, &m), &f.from(), "main")
            .unwrap_err()
            .to_string();
        assert!(err.contains("is not a published release"), "{err}");
    }

    #[test]
    fn a_dry_run_changes_nothing() {
        let f = Fixture::new();
        let m = f.manifests();
        let head = git(f.root(), &["rev-parse", "HEAD"]);
        let dry = Ctx {
            dry_run: true,
            ..ctx(&f, &m)
        };
        for out in [
            add(&dry, &f.from(), "main").unwrap(),
            pull(&dry, &f.from(), "v0.1.0").unwrap(),
            re_add(&dry, "main", None, None).unwrap(),
            pull_check(&dry, &f.from(), "main", &NoTests).unwrap(),
        ] {
            assert!(out.contains("dry run"), "{out}");
        }
        assert_eq!(head, git(f.root(), &["rev-parse", "HEAD"]));
        f.assert_clean();
    }

    #[test]
    fn the_rebuild_chain_names_every_command_in_order() {
        let text = rebuild_chain(true);
        let mut at = 0;
        for command in [
            "npm run build:wasm",
            "cargo xtask build-q2-preview-spa",
            "cargo xtask build-hub-mcp-bundle",
            "cargo xtask build-agents-docs",
            "cargo build --bin q2",
            "TINYTEX_DIR=/nonexistent Q2_REGENERATE_GOLDEN=1 cargo nextest run -p quarto-core golden_file",
        ] {
            let found = text[at..]
                .find(command)
                .unwrap_or_else(|| panic!("{command}"));
            at += found + command.len();
        }
        assert!(!rebuild_chain(false).contains("Q2_REGENERATE_GOLDEN"));
    }

    /// Branch `dev`: add, a pull, an ordinary commit, another pull. Then
    /// `main` advances with one file.
    fn development_branch(f: &Fixture, m: &FakeManifests) {
        git(f.root(), &["switch", "-q", "-c", "dev"]);
        add(&ctx(f, m), &f.from(), &f.v009).unwrap();
        pull(&ctx(f, m), &f.from(), &f.v010).unwrap();
        write(f.root(), "ordinary.txt", "work\n");
        commit(f.root(), "ordinary work");
        pull(&ctx(f, m), &f.from(), &f.v020).unwrap();
        git(f.root(), &["switch", "-q", "main"]);
        write(f.root(), "src.txt", "advanced\n");
        commit(f.root(), "advance main");
        git(f.root(), &["switch", "-q", "dev"]);
    }

    fn assert_only_advanced_files_differ(f: &Fixture, before: &str) {
        let diff = git(f.root(), &["diff", "--name-only", before, "HEAD"]);
        assert_eq!(diff, "src.txt");
        f.assert_manifest_verifies();
        f.assert_clean();
    }

    #[test]
    fn re_add_keeps_the_tree_across_a_rebase() {
        let f = Fixture::new();
        let m = f.manifests();
        development_branch(&f, &m);
        let before = git(f.root(), &["rev-parse", "HEAD"]);
        re_add(&ctx(&f, &m), "main", None, None).unwrap();
        assert_only_advanced_files_differ(&f, &before);
        assert_eq!(
            git(f.root(), &["log", "--oneline", "--merges", "main..HEAD"])
                .lines()
                .count(),
            1,
            "one subtree merge remains"
        );
        assert!(git(f.root(), &["log", "--format=%s", "main..HEAD"]).contains("ordinary work"));
        // A later pull works on the result.
        write(f.upstream.path(), "filters/more.lua", "return 4\n");
        let v030 = commit(f.upstream.path(), "four");
        pull(&ctx(&f, &m), &f.from(), &v030).unwrap();
        assert!(f.root().join(PREFIX).join("filters/more.lua").is_file());
        f.assert_manifest_verifies();
    }

    #[test]
    fn re_add_takes_the_release_policy_from_a_tag() {
        let f = Fixture::new();
        let m = f.manifests();
        development_branch(&f, &m);
        re_add(&ctx(&f, &m), "main", Some(&f.from()), Some("v0.1.0")).unwrap();
        assert!(!f.root().join(PREFIX).join("filters/extra.lua").exists());
        assert!(read(&f, "resources/vendored.toml").contains("version = \"v0.1.0\""));
        assert!(!m.asked.borrow().is_empty());
        f.assert_manifest_verifies();
    }

    #[test]
    fn re_add_refuses_a_remote_sha_and_a_ref_without_a_source() {
        let f = Fixture::new();
        let m = f.manifests();
        development_branch(&f, &m);
        let head = git(f.root(), &["rev-parse", "HEAD"]);
        let remote = re_add(
            &ctx(&f, &m),
            "main",
            Some("https://example.invalid/o/r"),
            Some(&f.v020),
        );
        assert!(remote.unwrap_err().to_string().contains("local clone"));
        let no_from = re_add(&ctx(&f, &m), "main", None, Some(&f.v020));
        assert!(no_from.unwrap_err().to_string().contains("--from"));
        assert_eq!(head, git(f.root(), &["rev-parse", "HEAD"]));
    }

    #[test]
    fn re_add_refuses_an_ordinary_merge_in_the_range() {
        let f = Fixture::new();
        let m = f.manifests();
        development_branch(&f, &m);
        git(f.root(), &["merge", "-q", "--no-ff", "--no-edit", "main"]);
        let head = git(f.root(), &["rev-parse", "HEAD"]);
        let err = re_add(&ctx(&f, &m), "main", None, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not a subtree merge"), "{err}");
        assert_eq!(head, git(f.root(), &["rev-parse", "HEAD"]));
    }

    struct NoTests;
    impl NarrowTests for NoTests {
        fn run(&self, _root: &Path) -> Result<()> {
            Ok(())
        }
    }

    struct Expect(&'static str, bool);
    impl NarrowTests for Expect {
        fn run(&self, root: &Path) -> Result<()> {
            assert!(root.join(PREFIX).join(self.0).is_file());
            if self.1 {
                bail!("a narrow test failed");
            }
            Ok(())
        }
    }

    #[test]
    fn pull_check_runs_tests_in_a_throwaway_branch_and_changes_nothing() {
        for fails in [false, true] {
            let f = Fixture::new();
            let m = f.manifests();
            add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
            let head = git(f.root(), &["rev-parse", "HEAD"]);
            let pins = f.pins();
            let branches = git(f.root(), &["branch", "--list"]);
            let result = pull_check(
                &ctx(&f, &m),
                &f.from(),
                "main",
                &Expect("filters/extra.lua", fails),
            );
            assert_eq!(result.is_err(), fails);
            assert_eq!(head, git(f.root(), &["rev-parse", "HEAD"]));
            assert_eq!(branches, git(f.root(), &["branch", "--list"]));
            assert_eq!(pins, f.pins());
            f.assert_clean();
            assert!(m.asked.borrow().is_empty());
        }
    }

    #[test]
    fn pull_check_takes_a_remote_sha() {
        let f = Fixture::new();
        let m = f.manifests();
        add(&ctx(&f, &m), &f.from(), &f.v010).unwrap();
        // `file://` is a URL, so it is remote by the source policy.
        let url = format!(
            "file:///{}",
            f.from().replace('\\', "/").trim_start_matches('/')
        );
        pull_check(
            &ctx(&f, &m),
            &url,
            &f.v020,
            &Expect("filters/extra.lua", false),
        )
        .unwrap();
    }
}
