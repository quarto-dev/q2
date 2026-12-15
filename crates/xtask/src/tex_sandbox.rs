//! `cargo xtask tex-sandbox`: disposable copies of a TeX tree, so the tests that
//! install or remove packages never touch a developer's own TinyTeX.
//!
//! Two forms:
//!
//! * `cargo xtask tex-sandbox` creates a copy and prints two lines to export,
//!   `TINYTEX_DIR=<copy>` and `TINYTEX_SANDBOX_NONCE=<nonce>`. CI appends them
//!   to `$GITHUB_ENV` for its test step. Stale copies (a crash, or a copy that a
//!   run never deleted) go with `--clean`.
//! * `cargo xtask tex-sandbox -- <nextest args>` creates a copy, runs
//!   `cargo nextest run <args>` against it with `QUARTO_REQUIRE_SANDBOX=1`, and
//!   deletes it. `--keep` leaves the copy after a failing run.
//!
//! The destination is never a path the caller names: a copy is a direct child of
//! `$RUNNER_TEMP` (or the temporary directory) with the prefix
//! [`PREFIX`] and a random name. Two files mark it, and the gate in
//! `quarto-test` (`tex_sandbox`) refuses a tree without them: `DISPOSABLE_TINYTEX`,
//! written first (the copy's canonical path, then the nonce), and `COMPLETE`,
//! written last. A crash between the two leaves a sentinel and no marker, which
//! `--clean` recognizes. The `tinytex-rs` crate has the same helper as
//! `scripts/tex-sandbox.sh`, with the same sentinel.
//!
//! The copy reads and re-creates symlinks and never follows them. It never
//! hard-links (an in-place rewrite would reach the original), refuses a source
//! with an absolute symlink or a relative one that leaves the tree (such a copy
//! would pass `kpsewhich` while `tlmgr` operated on the original), and strips
//! `texmf-var/fonts/conf` and `texmf-var/luatex-cache`, which name the original's
//! font directories. It cannot reflink the way `cp -c` does, and a TinyTeX tree
//! is about 600 MB, so creating one takes a few seconds.

use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

pub(crate) const PREFIX: &str = "tinytex-sandbox.";
pub(crate) const SENTINEL: &str = "DISPOSABLE_TINYTEX";
pub(crate) const COMPLETE: &str = "COMPLETE";

pub(crate) struct Args {
    pub keep: bool,
    pub clean: bool,
    pub nextest_args: Vec<String>,
}

/// A copy this run created.
#[derive(Debug)]
pub(crate) struct Sandbox {
    pub root: PathBuf,
    pub nonce: String,
}

impl Sandbox {
    fn home(&self) -> PathBuf {
        home_of(&self.root)
    }
}

fn home_of(root: &Path) -> PathBuf {
    PathBuf::from(format!("{}.home", root.display()))
}

/// The directory copies live in, canonical: `$RUNNER_TEMP`, else the
/// temporary directory (the two bases the gate accepts).
pub(crate) fn base_dir() -> Result<PathBuf> {
    let b = std::env::var_os("RUNNER_TEMP")
        .filter(|v| !v.is_empty())
        .map_or_else(std::env::temp_dir, PathBuf::from);
    b.canonicalize()
        .with_context(|| format!("cannot resolve the temporary directory {}", b.display()))
}

/// The tree to copy: `TINYTEX_DIR`, else a TinyTeX in its default directory.
fn find_source() -> Result<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::var_os("TINYTEX_DIR").filter(|v| !v.is_empty()) {
        candidates.push(PathBuf::from(d));
    }
    if let Some(home) = std::env::home_dir() {
        candidates.push(home.join(".TinyTeX"));
        candidates.push(home.join("Library").join("TinyTeX"));
    }
    candidates
        .into_iter()
        .find(|c| c.join("bin").is_dir())
        .context(
            "no TeX tree to copy: set TINYTEX_DIR, or install TinyTeX in its default directory",
        )
}

/// Collapses `.` and `..` lexically.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Refuses an absolute symlink and a relative one that leaves `src`, before
/// anything is created.
fn check_symlinks(src: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(src).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_symlink() {
            continue;
        }
        let link = entry.path();
        let target = std::fs::read_link(link)?;
        if target.is_absolute() {
            bail!(
                "absolute symlink in the source: {} -> {}",
                link.display(),
                target.display()
            );
        }
        let resolved = normalize(&link.parent().unwrap_or(src).join(&target));
        if !resolved.starts_with(src) {
            bail!(
                "symlink escapes the source tree: {} -> {}",
                link.display(),
                target.display()
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
fn make_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn make_symlink(_target: &Path, link: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!(
            "cannot copy the symlink {} on this platform",
            link.display()
        ),
    ))
}

/// Copies `src` into the existing directory `dest`, re-creating symlinks.
fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(src).follow_links(false).min_depth(1) {
        let entry = entry?;
        let to = dest.join(entry.path().strip_prefix(src)?);
        let ft = entry.file_type();
        if ft.is_symlink() {
            make_symlink(&std::fs::read_link(entry.path())?, &to)?;
        } else if ft.is_dir() {
            std::fs::create_dir_all(&to)?;
        } else {
            // `fs::copy` keeps the permission bits.
            std::fs::copy(entry.path(), &to)
                .with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn random_nonce() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    (0..4)
        .map(|_| format!("{:016x}", RandomState::new().build_hasher().finish()))
        .collect()
}

/// Builds a copy of `source` under `base`.
pub(crate) fn create(source: &Path, base: &Path) -> Result<Sandbox> {
    if !source.join("bin").is_dir() {
        bail!(
            "{} does not look like a TeX tree (no bin directory)",
            source.display()
        );
    }
    let src = source.canonicalize()?;
    if src.join(SENTINEL).exists() {
        bail!("{} is itself a sandbox", src.display());
    }
    check_symlinks(&src)?;

    let root = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(6)
        .tempdir_in(base)?
        .keep()
        .canonicalize()?;
    let nonce = random_nonce();
    // The sentinel goes first, so a crash leaves a tree `--clean` recognizes.
    std::fs::write(
        root.join(SENTINEL),
        format!("{}\n{nonce}\n", root.display()),
    )?;
    copy_tree(&src, &root)?;
    for stripped in ["texmf-var/fonts/conf", "texmf-var/luatex-cache"] {
        let p = root.join(stripped);
        if p.exists() {
            std::fs::remove_dir_all(&p)?;
        }
    }
    std::fs::create_dir(home_of(&root))?;
    std::fs::write(root.join(COMPLETE), "")?;
    Ok(Sandbox { root, nonce })
}

/// Deletes `dir` (and `dir.home`) when it is a real directory directly under
/// `base`, carries [`PREFIX`], and has a sentinel. With `nonce`, the sentinel
/// must hold it. A sentinel proves a tree is a sandbox's, not that this run
/// made it, so each of these must hold.
pub(crate) fn delete(dir: &Path, nonce: Option<&str>, base: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(dir).with_context(|| format!("{}", dir.display()))?;
    // `symlink_metadata` does not follow a link, so a symlink is not a directory
    // here, even when it points at one.
    if !meta.is_dir() {
        bail!(
            "not a real directory (a symlink or a file?): {}",
            dir.display()
        );
    }
    let canon = dir.canonicalize()?;
    // `Path::parent` and equality compare components, never a string prefix.
    if canon.parent() != Some(base) {
        bail!(
            "{} is not a direct child of {}",
            canon.display(),
            base.display()
        );
    }
    let name = canon
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !name.starts_with(PREFIX) {
        bail!("{} does not carry the {PREFIX} prefix", canon.display());
    }
    let sentinel = std::fs::read_to_string(canon.join(SENTINEL))
        .with_context(|| format!("{} has no sentinel", canon.display()))?;
    if let Some(want) = nonce
        && sentinel.lines().nth(1) != Some(want)
    {
        bail!("{} holds another run's nonce", canon.display());
    }
    std::fs::remove_dir_all(&canon)?;
    let home = home_of(&canon);
    if home.exists() {
        std::fs::remove_dir_all(&home)?;
    }
    Ok(())
}

/// Deletes every stale copy under `base` (a prefixed, sentineled, non-symlink
/// directory), which includes a half-copied one. Returns what it removed.
pub(crate) fn clean(base: &Path) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for entry in std::fs::read_dir(base)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.starts_with(PREFIX) || name.ends_with(".home") {
            continue;
        }
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() || !meta.is_dir() || !path.join(SENTINEL).is_file() {
            continue;
        }
        delete(&path, None, base)?;
        removed.push(path);
    }
    Ok(removed)
}

pub(crate) fn run(args: Args) -> Result<()> {
    let base = base_dir()?;
    if args.clean {
        let removed = clean(&base)?;
        println!(
            "removed {} stale sandbox(es) from {}",
            removed.len(),
            base.display()
        );
        for r in removed {
            println!("  {}", r.display());
        }
        return Ok(());
    }

    let source = find_source()?;
    eprintln!("copying {} (this takes a few seconds)", source.display());
    let sb = create(&source, &base)?;

    if args.nextest_args.is_empty() {
        println!("TINYTEX_DIR={}", sb.root.display());
        println!("TINYTEX_SANDBOX_NONCE={}", sb.nonce);
        eprintln!("remove it later with `cargo xtask tex-sandbox --clean`");
        return Ok(());
    }

    eprintln!("running against {}", sb.root.display());
    let status = Command::new("cargo")
        .args(["nextest", "run"])
        .args(&args.nextest_args)
        .env("TINYTEX_DIR", &sb.root)
        .env("TINYTEX_SANDBOX_NONCE", &sb.nonce)
        .env("QUARTO_REQUIRE_SANDBOX", "1")
        .status()
        .context("running cargo nextest")?;
    if !status.success() && args.keep {
        eprintln!(
            "--keep: leaving {} and {}",
            sb.root.display(),
            sb.home().display()
        );
    } else {
        delete(&sb.root, Some(&sb.nonce), &base)?;
    }
    if !status.success() {
        bail!("cargo nextest run failed ({status})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// A small tree shaped like TinyTeX: `bin/arch/tlmgr` is a relative symlink
    /// into `texmf-dist`, and the two directories that get stripped exist.
    #[cfg(unix)]
    fn source() -> TempDir {
        use std::os::unix::fs::symlink;
        let src = tempfile::tempdir().unwrap();
        let r = src.path();
        std::fs::create_dir_all(r.join("bin/arch")).unwrap();
        std::fs::create_dir_all(r.join("texmf-dist/scripts")).unwrap();
        std::fs::write(r.join("texmf-dist/scripts/tlmgr.pl"), "#!/bin/sh\n").unwrap();
        symlink(
            "../../texmf-dist/scripts/tlmgr.pl",
            r.join("bin/arch/tlmgr"),
        )
        .unwrap();
        std::fs::create_dir_all(r.join("texmf-var/fonts/conf")).unwrap();
        std::fs::write(r.join("texmf-var/fonts/conf/leak.conf"), "/original/fonts").unwrap();
        std::fs::create_dir_all(r.join("texmf-var/luatex-cache")).unwrap();
        std::fs::write(r.join("texmf-var/keep.txt"), "kept").unwrap();
        src
    }

    fn base() -> (TempDir, PathBuf) {
        let b = tempfile::tempdir().unwrap();
        let canon = b.path().canonicalize().unwrap();
        (b, canon)
    }

    #[test]
    fn normalize_collapses_dot_and_dotdot() {
        assert_eq!(
            normalize(Path::new("/a/b/../c/./d")),
            PathBuf::from("/a/c/d")
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_copies_the_tree_and_writes_the_sentinel_then_the_marker() {
        let (_b, base) = base();
        let src = source();
        let sb = create(src.path(), &base).unwrap();

        assert_eq!(sb.root.parent(), Some(base.as_path()));
        assert!(
            sb.root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(PREFIX)
        );
        let sentinel = std::fs::read_to_string(sb.root.join(SENTINEL)).unwrap();
        assert_eq!(sentinel, format!("{}\n{}\n", sb.root.display(), sb.nonce));
        assert!(sb.root.join(COMPLETE).exists());
        assert_eq!(
            std::fs::read_to_string(sb.root.join("texmf-var/keep.txt")).unwrap(),
            "kept"
        );
        // Symlinks are copied as symlinks, not followed.
        let link = sb.root.join("bin/arch/tlmgr");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            Path::new("../../texmf-dist/scripts/tlmgr.pl")
        );
        assert!(!sb.root.join("texmf-var/fonts/conf").exists());
        assert!(!sb.root.join("texmf-var/luatex-cache").exists());
        assert!(sb.home().is_dir());
        assert!(
            src.path().join("texmf-var/fonts/conf/leak.conf").exists(),
            "the source is untouched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_refuses_an_absolute_symlink_and_leaves_nothing_behind() {
        let (_b, base) = base();
        let src = source();
        std::os::unix::fs::symlink("/usr/bin", src.path().join("texmf-dist/abs")).unwrap();
        let err = create(src.path(), &base).unwrap_err().to_string();
        assert!(err.contains("absolute symlink"), "{err}");
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn create_refuses_a_relative_symlink_that_escapes_the_tree() {
        let (_b, base) = base();
        let src = source();
        std::os::unix::fs::symlink("../../../outside", src.path().join("texmf-dist/up")).unwrap();
        let err = create(src.path(), &base).unwrap_err().to_string();
        assert!(err.contains("escapes"), "{err}");
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn create_refuses_a_source_that_is_itself_a_sandbox() {
        let (_b, base) = base();
        let src = source();
        std::fs::write(src.path().join(SENTINEL), "x\ny\n").unwrap();
        assert!(create(src.path(), &base).is_err());
    }

    #[test]
    fn create_refuses_a_directory_that_is_not_a_tex_tree() {
        let (_b, base) = base();
        let empty = tempfile::tempdir().unwrap();
        assert!(create(empty.path(), &base).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn delete_needs_this_runs_nonce_and_removes_the_tree_and_its_home() {
        let (_b, base) = base();
        let sb = create(source().path(), &base).unwrap();
        assert!(delete(&sb.root, Some("not-the-nonce"), &base).is_err());
        assert!(sb.root.exists(), "a wrong nonce must delete nothing");
        delete(&sb.root, Some(&sb.nonce), &base).unwrap();
        assert!(!sb.root.exists() && !sb.home().exists());
    }

    #[test]
    fn delete_refuses_a_directory_without_the_prefix_or_outside_the_base() {
        let (_b, base) = base();
        let plain = base.join("some-other-dir");
        std::fs::create_dir(&plain).unwrap();
        std::fs::write(plain.join(SENTINEL), "p\nn\n").unwrap();
        assert!(delete(&plain, Some("n"), &base).is_err());
        assert!(plain.exists());

        let elsewhere = tempfile::tempdir().unwrap();
        let far = elsewhere
            .path()
            .canonicalize()
            .unwrap()
            .join(format!("{PREFIX}zzzzzz"));
        std::fs::create_dir(&far).unwrap();
        std::fs::write(far.join(SENTINEL), "p\nn\n").unwrap();
        assert!(delete(&far, Some("n"), &base).is_err());
        assert!(far.exists());
    }

    #[test]
    fn delete_refuses_a_directory_that_merely_starts_with_the_base_string() {
        // A sibling named `<base>-evil` shares the string prefix but not the parent.
        let (b, base) = base();
        let sibling_parent = PathBuf::from(format!("{}-evil", base.display()));
        std::fs::create_dir(&sibling_parent).unwrap();
        let far = sibling_parent.join(format!("{PREFIX}abcdef"));
        std::fs::create_dir(&far).unwrap();
        std::fs::write(far.join(SENTINEL), "p\nn\n").unwrap();
        assert!(delete(&far, Some("n"), &base).is_err());
        assert!(far.exists());
        std::fs::remove_dir_all(&sibling_parent).unwrap();
        drop(b);
    }

    #[cfg(unix)]
    #[test]
    fn delete_refuses_a_symlink_even_when_its_target_passes_every_other_check() {
        // The link resolves to a real sandbox-shaped directory directly under the
        // base, with the prefix and a sentinel holding the nonce: only the
        // "not a symlink" rule stops the delete.
        let (_b, base) = base();
        let real = base.join(format!("{PREFIX}real"));
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join(SENTINEL), "p\nn\n").unwrap();
        std::fs::write(real.join("precious"), "data").unwrap();
        let link = base.join(format!("{PREFIX}link"));
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(delete(&link, Some("n"), &base).is_err());
        assert!(real.join("precious").exists());
        assert!(link.symlink_metadata().is_ok());
    }

    #[test]
    fn clean_removes_a_half_copied_tree_and_leaves_one_without_a_sentinel() {
        let (_b, base) = base();
        // What a crash between the sentinel and the marker leaves behind.
        let half = base.join(format!("{PREFIX}half123"));
        std::fs::create_dir(&half).unwrap();
        std::fs::write(half.join(SENTINEL), "p\nn\n").unwrap();
        std::fs::create_dir(home_of(&half)).unwrap();
        // Carries the prefix but no sentinel: not ours.
        let foreign = base.join(format!("{PREFIX}foreign"));
        std::fs::create_dir(&foreign).unwrap();
        std::fs::write(foreign.join("data"), "x").unwrap();

        let removed = clean(&base).unwrap();
        assert_eq!(removed, [half.clone()]);
        assert!(!half.exists() && !home_of(&half).exists());
        assert!(foreign.join("data").exists());
    }
}
