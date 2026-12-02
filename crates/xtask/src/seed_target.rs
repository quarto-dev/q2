//! `cargo xtask seed-target` — start a checkout from another checkout's
//! build output instead of a cold build (bd-brei3r4s).
//!
//! A *seed* is a checkout that is rebuilt from scratch now and then (say
//! nightly, with `cargo xtask build-all`). This command clones the seed's
//! cargo build tree into another checkout with copy-on-write file clones
//! (APFS `clonefile`, Linux reflinks), so the copy is fast and takes no
//! disk space until the two trees diverge.
//!
//! Cargo then reuses every unit of the seed's build that is still valid
//! here: all third-party crates, and the workspace crates whose sources
//! match the seed's and that do not embed files from outside their package.
//!
//! ## What is cloned
//!
//! [`BUILD_TREES`], without the `incremental/` directories: the
//! incremental cache made no measurable difference in a checkout at a
//! different path (59s without it, 57s with it) and is about 40% of the
//! tree.
//!
//! ## How cargo is kept honest
//!
//! Cargo decides freshness by mtime: a source file is unchanged if it is
//! not newer than the fingerprint of the unit it belongs to, and a cloned
//! fingerprint keeps the seed's build time. Two steps make that comparison
//! mean the right thing in the seeded checkout.
//!
//! 1. **Source mtimes are aligned with the seed** ([`sync_mtimes`]). A
//!    file that is byte-identical to the seed's copy takes the seed's
//!    mtime, so cargo sees what it saw in the seed. Any other file is made
//!    newer than the seed's build if it is not already, so cargo rebuilds
//!    what it belongs to. Without the second half, a file that differs
//!    from the seed's but is older than the seed's build would be taken
//!    as unchanged.
//!
//! 2. **Units tied to the seed's location are dropped**
//!    ([`path_bound_units`]). Cargo records a dependency outside its
//!    package directory by absolute path: an `include_str!` of
//!    `../../resources/...`, or a build script's `rerun-if-changed` on a
//!    workspace-level tree. A cloned fingerprint of such a unit checks the
//!    *seed's* copy of the file, so an edit here would go unnoticed.
//!    Every cloned fingerprint that names the seed's path is deleted,
//!    which makes cargo rebuild that unit (and what depends on it) and
//!    record this checkout's paths.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

/// Environment variable naming the seed checkout when `--from` is absent.
pub const SEED_ENV: &str = "Q2_SEED_CHECKOUT";

/// The cargo target directories to clone, relative to the checkout root.
/// The first entry is required in the seed; any others are cloned when
/// present.
///
/// The WASM crates' own target directories are deliberately absent: their
/// release profile is fat LTO with one codegen unit, so the final crate
/// dominates and a seeded `npm run build:wasm` took as long as a cold one
/// (117-132s against 129s). They become worth cloning only once a seeded
/// checkout can be fully fresh.
const BUILD_TREES: &[&str] = &["target"];

/// Name of cargo's incremental-compilation cache directory.
const INCREMENTAL: &str = "incremental";

/// How far below a target directory an `incremental/` can sit:
/// `<target>/<triple>/<profile>/incremental`.
const INCREMENTAL_DEPTH: usize = 3;

/// `cp` takes this many sources per invocation.
const CP_BATCH: usize = 256;

pub struct Args {
    /// The seed checkout. Falls back to [`SEED_ENV`].
    pub from: Option<PathBuf>,
    /// The checkout to seed. Defaults to the current one.
    pub to: Option<PathBuf>,
    /// Delete build trees that already exist in the destination.
    pub replace: bool,
    /// Fall back to a full copy where a copy-on-write clone is impossible.
    pub allow_copy: bool,
}

pub fn run(args: Args) -> Result<()> {
    // No Unix API is used below; only running `cp` is Unix-only, so this is
    // a runtime guard and the module still compiles and tests on Windows.
    if !cfg!(unix) {
        bail!(
            "seed-target needs copy-on-write file clones (APFS or a reflink-capable \
             Linux filesystem); it is not supported on this platform"
        );
    }

    let seed = args
        .from
        .clone()
        .with_context(|| format!("no seed checkout given: pass --from <path> or set {SEED_ENV}"))?;
    let seed = canonical_checkout(&seed, "seed")?;
    let dest = match &args.to {
        Some(to) => to.clone(),
        None => crate::switch_task::current_worktree_root()?,
    };
    let dest = canonical_checkout(&dest, "destination")?;
    if seed == dest {
        bail!(
            "the seed and the destination are the same checkout: {}",
            seed.display()
        );
    }

    let trees: Vec<&str> = BUILD_TREES
        .iter()
        .copied()
        .filter(|tree| seed.join(tree).is_dir())
        .collect();
    if !trees.contains(&BUILD_TREES[0]) {
        bail!(
            "the seed has no {}/ directory; build it first (cargo xtask build-all in {})",
            BUILD_TREES[0],
            seed.display()
        );
    }
    let stamp = seed_build_stamp(&seed, &trees)?.with_context(|| {
        format!(
            "found no cargo fingerprints under {}; has the seed been built?",
            seed.join(BUILD_TREES[0]).display()
        )
    })?;

    // Every check runs before anything in the destination is changed.
    let existing: Vec<&str> = trees
        .iter()
        .copied()
        .filter(|tree| dest.join(tree).exists())
        .collect();
    if !existing.is_empty() && !args.replace {
        bail!(
            "the destination already has {}; pass --replace to delete and re-seed \
             (or run this from the seed with --to, before the first build)",
            existing.join(", ")
        );
    }
    if !args.allow_copy && !same_device(&seed, &dest)? {
        bail!(
            "{} and {} are on different filesystems, so the build trees cannot be \
             cloned copy-on-write; pass --allow-copy to copy them in full",
            seed.display(),
            dest.display()
        );
    }
    let files = source_files(&dest)?;

    let started = std::time::Instant::now();
    for tree in &existing {
        let path = dest.join(tree);
        println!("removing {}", path.display());
        std::fs::remove_dir_all(&path).with_context(|| format!("removing {}", path.display()))?;
    }
    for tree in &trees {
        println!("cloning {tree}/");
        clone_tree(
            &seed.join(tree),
            &dest.join(tree),
            INCREMENTAL_DEPTH,
            args.allow_copy,
        )?;
    }
    let synced = sync_mtimes(&seed, &dest, &files, stamp)?;
    println!(
        "{} source file(s) match the seed; {} differ and were made newer than its build",
        synced.matched, synced.bumped
    );
    let mut dropped = 0;
    for tree in &trees {
        for unit in path_bound_units(&dest.join(tree), &seed_needles(&seed, args.from.as_deref()))?
        {
            std::fs::remove_dir_all(&unit)
                .with_context(|| format!("removing {}", unit.display()))?;
            dropped += 1;
        }
    }
    println!("dropped {dropped} cloned unit(s) that were tied to the seed's location");
    println!(
        "✓ seeded {} from {} in {:.0}s",
        dest.display(),
        seed.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// `path` canonicalized, checked to be a checkout of this workspace.
fn canonical_checkout(path: &Path, role: &str) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("the {role} checkout {} does not exist", path.display()))?;
    if !path.join("Cargo.toml").is_file() || !path.join("crates").join("xtask").is_dir() {
        bail!(
            "the {role} {} is not a checkout of this workspace",
            path.display()
        );
    }
    Ok(path)
}

/// Whether two existing paths are on the same filesystem (a clone cannot
/// cross filesystems).
#[cfg(unix)]
fn same_device(a: &Path, b: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let dev = |p: &Path| -> Result<u64> {
        Ok(std::fs::metadata(p)
            .with_context(|| format!("reading metadata of {}", p.display()))?
            .dev())
    };
    Ok(dev(a)? == dev(b)?)
}

/// Unreachable in practice: `run` bails on non-Unix before asking.
#[cfg(not(unix))]
fn same_device(_a: &Path, _b: &Path) -> Result<bool> {
    Ok(false)
}

/// The time of the seed's most recent build: the newest mtime among the
/// cargo fingerprint files of `trees`. `None` when there are none.
fn seed_build_stamp(seed: &Path, trees: &[&str]) -> Result<Option<SystemTime>> {
    let mut newest: Option<SystemTime> = None;
    for tree in trees {
        // `<tree>/[<triple>/]<profile>/.fingerprint/<unit>/<file>`.
        let walk = walkdir::WalkDir::new(seed.join(tree))
            .max_depth(INCREMENTAL_DEPTH + 2)
            .into_iter()
            .filter_entry(|e| !is_pruned(e));
        for entry in walk {
            let entry = entry.with_context(|| format!("walking the seed's {tree}/"))?;
            if !entry.file_type().is_file()
                || !entry
                    .path()
                    .components()
                    .any(|c| c.as_os_str() == ".fingerprint")
            {
                continue;
            }
            let mtime = entry
                .metadata()
                .with_context(|| format!("reading metadata of {}", entry.path().display()))?
                .modified()?;
            if newest.is_none_or(|n| mtime > n) {
                newest = Some(mtime);
            }
        }
    }
    Ok(newest)
}

/// The files of `checkout` that git tracks or would track (untracked but
/// not ignored), relative to it: everything a build can read as a source.
fn source_files(checkout: &Path) -> Result<Vec<PathBuf>> {
    let out = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(checkout)
        .output()
        .context("running git ls-files")?;
    if !out.status.success() {
        bail!(
            "git ls-files failed in {}: {}",
            checkout.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|rel| !rel.is_empty())
        .map(|rel| PathBuf::from(String::from_utf8_lossy(rel).into_owned()))
        .collect())
}

/// What [`sync_mtimes`] did.
#[derive(Debug, PartialEq, Eq)]
struct Synced {
    /// Files identical to the seed's, now carrying the seed's mtime.
    matched: usize,
    /// Files that differ from the seed's and had to be made newer than
    /// the seed's build.
    bumped: usize,
}

/// Align the mtimes of `files` (relative to both checkouts) in `dest`
/// with what cargo saw in `seed`, whose last build was at `stamp`.
///
/// A file is taken to match the seed only if the seed's copy has the same
/// bytes *and* is not newer than `stamp`: a seed file edited after the
/// build is not what the seed's artifacts were built from. Symlinks and
/// files missing from `dest` are left alone.
fn sync_mtimes(seed: &Path, dest: &Path, files: &[PathBuf], stamp: SystemTime) -> Result<Synced> {
    let now = SystemTime::now();
    let mut synced = Synced {
        matched: 0,
        bumped: 0,
    };
    for rel in files {
        let path = dest.join(rel);
        let Some(meta) = std::fs::symlink_metadata(&path)
            .ok()
            .filter(|m| m.is_file())
        else {
            continue;
        };
        let seed_mtime = seed_match(&seed.join(rel), &path, &meta, stamp);
        let target = match seed_mtime {
            Some(mtime) => {
                synced.matched += 1;
                mtime
            }
            None if meta.modified()? <= stamp => {
                synced.bumped += 1;
                now
            }
            None => continue,
        };
        if meta.modified()? != target {
            std::fs::File::options()
                .append(true)
                .open(&path)
                .and_then(|file| file.set_modified(target))
                .with_context(|| format!("setting the mtime of {}", path.display()))?;
        }
    }
    Ok(synced)
}

/// The mtime of `seed_file` if it is a regular file, not newer than
/// `stamp`, with the same bytes as `dest_file` (whose metadata is
/// `dest_meta`).
fn seed_match(
    seed_file: &Path,
    dest_file: &Path,
    dest_meta: &std::fs::Metadata,
    stamp: SystemTime,
) -> Option<SystemTime> {
    let seed_meta = std::fs::symlink_metadata(seed_file).ok()?;
    let mtime = seed_meta.modified().ok()?;
    if !seed_meta.is_file() || mtime > stamp || seed_meta.len() != dest_meta.len() {
        return None;
    }
    (std::fs::read(seed_file).ok()? == std::fs::read(dest_file).ok()?).then_some(mtime)
}

/// The byte strings that mark a fingerprint as tied to the seed's
/// location: the seed's root as cargo may have spelled it (canonical, and
/// as given when that differs), each with a trailing separator so a
/// sibling directory sharing the prefix does not match.
fn seed_needles(seed: &Path, as_given: Option<&Path>) -> Vec<Vec<u8>> {
    let needle = |p: &Path| {
        let mut bytes = p.to_string_lossy().into_owned().into_bytes();
        bytes.push(std::path::MAIN_SEPARATOR as u8);
        bytes
    };
    let mut needles = vec![needle(seed)];
    if let Some(given) = as_given.and_then(|p| std::path::absolute(p).ok()) {
        let given = needle(&given);
        if !needles.contains(&given) {
            needles.push(given);
        }
    }
    needles
}

/// The fingerprint directories under the target directory `tree` in
/// which any file contains one of `needles`: the units cargo recorded
/// with a path into the seed checkout.
fn path_bound_units(tree: &Path, needles: &[Vec<u8>]) -> Result<Vec<PathBuf>> {
    let mut units = Vec::new();
    for fingerprints in fingerprint_dirs(tree)? {
        for unit in std::fs::read_dir(&fingerprints)
            .with_context(|| format!("reading {}", fingerprints.display()))?
        {
            let unit = unit?.path();
            if !unit.is_dir() {
                continue;
            }
            let mut bound = false;
            for file in
                std::fs::read_dir(&unit).with_context(|| format!("reading {}", unit.display()))?
            {
                let bytes = std::fs::read(file?.path()).unwrap_or_default();
                if needles
                    .iter()
                    .any(|n| bytes.windows(n.len()).any(|w| w == n.as_slice()))
                {
                    bound = true;
                    break;
                }
            }
            if bound {
                units.push(unit);
            }
        }
    }
    units.sort();
    Ok(units)
}

/// Every `.fingerprint/` directory of the target directory `tree`:
/// `<tree>/[<triple>/]<profile>/.fingerprint`.
fn fingerprint_dirs(tree: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    let walk = walkdir::WalkDir::new(tree)
        .max_depth(INCREMENTAL_DEPTH)
        .into_iter()
        .filter_entry(|e| !is_pruned(e));
    for entry in walk {
        let entry = entry.with_context(|| format!("walking {}", tree.display()))?;
        if entry.file_type().is_dir() && entry.file_name() == ".fingerprint" {
            dirs.push(entry.into_path());
        }
    }
    Ok(dirs)
}

/// The big siblings of `.fingerprint/`, which hold no fingerprints;
/// skipping them keeps a walk to a few thousand small files.
fn is_pruned(entry: &walkdir::DirEntry) -> bool {
    const PRUNED: &[&str] = &[
        "deps",
        "build",
        INCREMENTAL,
        "examples",
        "doc",
        "package",
        "tmp",
    ];
    entry.file_type().is_dir() && PRUNED.contains(&entry.file_name().to_string_lossy().as_ref())
}

/// Clone the directory `src` to `dst`, leaving out any `incremental/`
/// directory found up to `depth` levels down. A directory that holds an
/// `incremental/`, or sits at the depth limit, has its other entries
/// cloned whole; directories above that are recreated and descended into.
fn clone_tree(src: &Path, dst: &Path, depth: usize, allow_copy: bool) -> Result<()> {
    std::fs::create_dir_all(dst).with_context(|| format!("creating {}", dst.display()))?;
    let mut whole: Vec<PathBuf> = Vec::new();
    let mut subdirs: Vec<std::ffi::OsString> = Vec::new();
    let mut has_incremental = false;
    for entry in std::fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
        let entry = entry.with_context(|| format!("reading {}", src.display()))?;
        // `file_type` does not follow symlinks, so a symlink is cloned as one.
        if !entry.file_type()?.is_dir() {
            whole.push(entry.path());
        } else if entry.file_name() == INCREMENTAL {
            has_incremental = true;
        } else {
            subdirs.push(entry.file_name());
        }
    }
    if has_incremental || depth <= 1 {
        whole.extend(subdirs.iter().map(|name| src.join(name)));
    } else {
        for name in &subdirs {
            clone_tree(&src.join(name), &dst.join(name), depth - 1, allow_copy)?;
        }
    }
    for batch in whole.chunks(CP_BATCH) {
        cp_into(batch, dst, allow_copy)?;
    }
    Ok(())
}

/// Clone `sources` (files or whole directories) into the directory `dst`,
/// keeping mtimes: cargo compares them against the sources'.
fn cp_into(sources: &[PathBuf], dst: &Path, allow_copy: bool) -> Result<()> {
    let mut cmd = std::process::Command::new("cp");
    if cfg!(target_os = "macos") {
        // `-c` clones with clonefile(2) and silently copies where it cannot;
        // `run` has already refused a cross-filesystem seed.
        cmd.arg("-cRp");
    } else {
        cmd.arg("-Rp").arg(if allow_copy {
            "--reflink=auto"
        } else {
            "--reflink=always"
        });
    }
    let status = cmd.args(sources).arg(dst).status().context("running cp")?;
    if !status.success() {
        bail!(
            "cp failed cloning into {} (exit {:?}). If this filesystem cannot clone \
             files copy-on-write, pass --allow-copy to copy them in full.",
            dst.display(),
            status.code()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn write(path: &Path, mtime: SystemTime) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
        set_mtime(path, mtime);
    }

    fn set_mtime(path: &Path, mtime: SystemTime) {
        std::fs::File::options()
            .append(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    fn mtime(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    /// Whole seconds, so the comparison survives filesystems that store
    /// coarser timestamps than the clock reports.
    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + secs)
    }

    // `cp` is the Unix part; everything else here runs on every platform.
    #[cfg(unix)]
    #[test]
    fn clone_keeps_mtimes_and_leaves_out_incremental() {
        let tmp = tempfile::TempDir::new().unwrap();
        let src = tmp.path().join("seed-target");
        let dst = tmp.path().join("dest-target");
        write(&src.join("CACHEDIR.TAG"), at(1));
        write(&src.join("debug/deps/liba.rlib"), at(2));
        write(&src.join("debug/.fingerprint/a-1/dep-lib-a"), at(3));
        write(&src.join("debug/q2"), at(4));
        write(
            &src.join("debug/incremental/a-1/s-1/query-cache.bin"),
            at(5),
        );
        write(
            &src.join("wasm32-unknown-unknown/release/deps/b.wasm"),
            at(6),
        );
        write(
            &src.join("wasm32-unknown-unknown/release/incremental/b-1/x"),
            at(7),
        );
        write(&src.join("tree-sitter-lib/qmd/parser.dylib"), at(8));

        clone_tree(&src, &dst, INCREMENTAL_DEPTH, true).unwrap();

        for (rel, secs) in [
            ("CACHEDIR.TAG", 1),
            ("debug/deps/liba.rlib", 2),
            ("debug/.fingerprint/a-1/dep-lib-a", 3),
            ("debug/q2", 4),
            ("wasm32-unknown-unknown/release/deps/b.wasm", 6),
            ("tree-sitter-lib/qmd/parser.dylib", 8),
        ] {
            assert_eq!(mtime(&dst.join(rel)), at(secs), "{rel}");
        }
        assert!(!dst.join("debug/incremental").exists());
        assert!(
            !dst.join("wasm32-unknown-unknown/release/incremental")
                .exists()
        );
    }

    #[test]
    fn build_stamp_is_the_newest_fingerprint_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let seed = tmp.path();
        write(
            &seed.join("target/debug/.fingerprint/a-1/dep-lib-a"),
            at(10),
        );
        write(
            &seed.join("target/debug/.fingerprint/b-2/invoked.timestamp"),
            at(30),
        );
        write(
            &seed.join("target/wasm32-unknown-unknown/release/.fingerprint/c-3/dep-lib-c"),
            at(20),
        );
        // Not fingerprints: newer files elsewhere in the tree do not count.
        write(&seed.join("target/debug/deps/liba.rlib"), at(99));
        write(&seed.join("target/debug/q2"), at(99));
        write(
            &seed.join("wasm/target/release/.fingerprint/d-4/dep-lib-d"),
            at(40),
        );

        assert_eq!(seed_build_stamp(seed, &["target"]).unwrap(), Some(at(30)));
        assert_eq!(
            seed_build_stamp(seed, &["target", "wasm/target"]).unwrap(),
            Some(at(40))
        );
    }

    #[test]
    fn build_stamp_is_none_without_fingerprints() {
        let tmp = tempfile::TempDir::new().unwrap();
        write(&tmp.path().join("target/debug/deps/liba.rlib"), at(1));
        assert_eq!(seed_build_stamp(tmp.path(), &["target"]).unwrap(), None);
    }

    #[test]
    fn identical_files_take_the_seeds_mtime() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (seed, dest) = (tmp.path().join("seed"), tmp.path().join("dest"));
        write(&seed.join("src/lib.rs"), at(10));
        // Older or newer than the seed's build: either way it is the same
        // file cargo fingerprinted there.
        write(&dest.join("src/lib.rs"), at(5));
        write(&seed.join("src/a.rs"), at(11));
        write(&dest.join("src/a.rs"), at(50));
        let files = vec![PathBuf::from("src/lib.rs"), PathBuf::from("src/a.rs")];

        let synced = sync_mtimes(&seed, &dest, &files, at(20)).unwrap();

        assert_eq!(
            synced,
            Synced {
                matched: 2,
                bumped: 0
            }
        );
        assert_eq!(mtime(&dest.join("src/lib.rs")), at(10));
        assert_eq!(mtime(&dest.join("src/a.rs")), at(11));
    }

    #[test]
    fn differing_files_end_up_newer_than_the_seeds_build() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (seed, dest) = (tmp.path().join("seed"), tmp.path().join("dest"));
        // Same length, different bytes, and older than the seed's build:
        // the case cargo would otherwise take as unchanged.
        write(&seed.join("changed.rs"), at(10));
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("changed.rs"), "y").unwrap();
        set_mtime(&dest.join("changed.rs"), at(5));
        // Not in the seed at all.
        write(&dest.join("added.rs"), at(5));
        // Identical bytes, but the seed's copy was edited after its build.
        write(&seed.join("seed_edited.rs"), at(30));
        write(&dest.join("seed_edited.rs"), at(5));
        // Differs and is already newer: left exactly as it is.
        write(&seed.join("newer.rs"), at(10));
        std::fs::write(dest.join("newer.rs"), "z").unwrap();
        set_mtime(&dest.join("newer.rs"), at(40));
        let files: Vec<PathBuf> = [
            "changed.rs",
            "added.rs",
            "seed_edited.rs",
            "newer.rs",
            "gone.rs",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();

        let synced = sync_mtimes(&seed, &dest, &files, at(20)).unwrap();

        assert_eq!(
            synced,
            Synced {
                matched: 0,
                bumped: 3
            }
        );
        for rel in ["changed.rs", "added.rs", "seed_edited.rs"] {
            assert!(mtime(&dest.join(rel)) > at(20), "{rel}");
        }
        assert_eq!(mtime(&dest.join("newer.rs")), at(40));
        assert_eq!(
            std::fs::read_to_string(dest.join("changed.rs")).unwrap(),
            "y"
        );
    }

    #[test]
    fn units_naming_the_seed_path_are_found() {
        let tmp = tempfile::TempDir::new().unwrap();
        let tree = tmp.path().join("target");
        let seed = Path::new("/rooms/seed/q2");
        let fp = tree.join("debug/.fingerprint");
        std::fs::create_dir_all(fp.join("core-1")).unwrap();
        std::fs::write(
            fp.join("core-1/dep-lib-core"),
            b"\x01\x00src/lib.rs\x00/rooms/seed/q2/resources/a.css\x00",
        )
        .unwrap();
        std::fs::write(fp.join("core-1/lib-core.json"), "{}").unwrap();
        std::fs::create_dir_all(fp.join("util-2")).unwrap();
        std::fs::write(fp.join("util-2/dep-lib-util"), b"\x01src/lib.rs\x00").unwrap();
        // A sibling checkout sharing the prefix is not the seed.
        std::fs::create_dir_all(fp.join("other-3")).unwrap();
        std::fs::write(fp.join("other-3/dep-lib-other"), b"/rooms/seed/q2-old/x.rs").unwrap();
        // A second profile under a target triple.
        let wasm = tree.join("wasm32-unknown-unknown/release/.fingerprint/preview-4");
        std::fs::create_dir_all(&wasm).unwrap();
        std::fs::write(
            wasm.join("run-build-script-build-script-build.json"),
            r#"{"local":[{"RerunIfChanged":{"paths":["/rooms/seed/q2/hub-client/dist"]}}]}"#,
        )
        .unwrap();
        // The seed's path inside a compiled artifact is not a fingerprint.
        std::fs::create_dir_all(tree.join("debug/deps")).unwrap();
        std::fs::write(tree.join("debug/deps/libcore.rlib"), b"/rooms/seed/q2/src").unwrap();

        let units = path_bound_units(&tree, &seed_needles(seed, None)).unwrap();

        assert_eq!(units, vec![fp.join("core-1"), wasm]);
    }
}
