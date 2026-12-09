//! The fail-closed gate for tests that install or remove TeX packages.
//!
//! Such a test may run only inside a disposable copy of a TeX tree built by
//! `cargo xtask tex-sandbox` (see `dev-docs/tex.md`). [`gate`] decides that from
//! the environment (`TINYTEX_DIR` names the copy, `TINYTEX_SANDBOX_NONCE` is the
//! nonce the command printed) and returns a [`Sandbox`] only when every check
//! passes:
//!
//! 1. the root is set, exists, and is not (or inside) a default install
//!    directory (`~/.TinyTeX`, `~/Library/TinyTeX`), compared canonically;
//! 2. it lies strictly inside the temporary directory or `$RUNNER_TEMP`;
//! 3. `DISPOSABLE_TINYTEX` holds the root's canonical path and the nonce, and
//!    `COMPLETE` exists;
//! 4. the system and extra directories of the child `PATH` hold no `tlmgr`,
//!    `kpsewhich`, or `pdflatex`;
//! 5. the distribution the code under test will use, resolved with the child's
//!    `HOME` and `PATH` (not the test process's), is rooted there;
//! 6. the real paths of `tlmgr`, the engine `bin` directory, and `kpsewhich`
//!    are under the root (`tlmgr` derives its tree from its own location);
//! 7. `kpsewhich -var-value=TEXMFROOT`, run in the child environment, prints
//!    the root.
//!
//! Children come from [`Sandbox::command`]: a cleared environment with only
//! `PATH` (the copy's `bin`, system directories, and the directory of `pandoc`),
//! `HOME` (a fresh directory next to the copy), `TMPDIR`, `LANG`, and
//! `TINYTEX_DIR`, plus the `tlmgr` downloader settings when the test process has
//! them ([`DOWNLOAD_ENV`]). The test process's `TEXMF*` variables are not checked,
//! because children never inherit them.
//!
//! On refusal the test is skipped with a message, or fails when
//! `QUARTO_REQUIRE_SANDBOX=1` (`cargo xtask tex-sandbox -- ...` and CI set it).
//! The gate deliberately ignores `QUARTO_REQUIRE_TEX`, `QUARTO_TEX_ALLOW_MUTATION`
//! and `CI`: none of them says that the tree is disposable. In particular
//! `cargo xtask verify` sets `QUARTO_REQUIRE_TEX` on every developer machine that
//! has a complete toolset, so a gate keyed on it would break `verify` for
//! everyone with a real `~/Library/TinyTeX`.
//!
//! This is the `tinytex-rs` crate's gate (`tests/integration/sandbox.rs` there),
//! ported; keep the checks in step.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tinytex::detect::{HostEnv, find_with};
use tinytex::{Config, Distribution};

/// The tools whose presence on the child's `PATH` outside the copy would let a
/// lookup fall through to another installation.
const TEX_TOOLS: [&str; 3] = ["tlmgr", "kpsewhich", "pdflatex"];

/// The `tlmgr` downloader settings a child inherits from the test process. CI's
/// `setup-tex` action sets them to bound every download, so a stalled mirror
/// fails an install in minutes instead of hanging it (bd-eo2yetnp). They select
/// a download program, not a TeX tree, so the gate's isolation is unaffected.
pub const DOWNLOAD_ENV: [&str; 2] = ["TL_DOWNLOAD_PROGRAM", "TL_DOWNLOAD_ARGS"];

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// This platform has no sandbox support (the copy holds symlinks and the
    /// helper is Unix-first).
    Unsupported,
    RootUnset,
    RootUnreadable(PathBuf),
    DefaultInstallDir(PathBuf),
    NotUnderTemp(PathBuf),
    SentinelMissing,
    SentinelPath {
        expected: PathBuf,
        found: String,
    },
    NonceMismatch,
    Incomplete,
    NoDistribution,
    EscapesRoot {
        what: &'static str,
        real: PathBuf,
    },
    SystemPathHasTex(PathBuf),
    KpsewhichRoot {
        got: String,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Unsupported => f.write_str("no sandbox support on this platform"),
            Refusal::RootUnset => f.write_str("TINYTEX_DIR is not set"),
            Refusal::RootUnreadable(p) => {
                write!(f, "{} cannot be resolved", p.display())
            }
            Refusal::DefaultInstallDir(p) => write!(
                f,
                "TINYTEX_DIR is, or lies inside, the default install directory {}",
                p.display()
            ),
            Refusal::NotUnderTemp(p) => write!(
                f,
                "{} is not inside the temporary directory or $RUNNER_TEMP",
                p.display()
            ),
            Refusal::SentinelMissing => f.write_str("DISPOSABLE_TINYTEX is missing"),
            Refusal::SentinelPath { expected, found } => write!(
                f,
                "DISPOSABLE_TINYTEX names {found:?}, not {} (a copy of a sandbox?)",
                expected.display()
            ),
            Refusal::NonceMismatch => {
                f.write_str("TINYTEX_SANDBOX_NONCE is unset or differs from DISPOSABLE_TINYTEX")
            }
            Refusal::Incomplete => {
                f.write_str("the COMPLETE marker is missing (a half-built copy)")
            }
            Refusal::NoDistribution => f.write_str("no bin/*/tlmgr under TINYTEX_DIR"),
            Refusal::EscapesRoot { what, real } => write!(
                f,
                "the real path of {what} is {}, outside the sandbox",
                real.display()
            ),
            Refusal::SystemPathHasTex(p) => {
                write!(f, "{} on the child PATH holds a TeX tool", p.display())
            }
            Refusal::KpsewhichRoot { got } => write!(
                f,
                "kpsewhich -var-value=TEXMFROOT printed {got:?}, not the sandbox root"
            ),
        }
    }
}

/// Everything the gate reads from outside, so a test can supply it.
#[derive(Debug, Clone)]
pub struct Inputs {
    /// `TINYTEX_DIR`.
    pub root: Option<PathBuf>,
    /// `TINYTEX_SANDBOX_NONCE`.
    pub nonce: Option<String>,
    /// The allowed bases: the temporary directory and `$RUNNER_TEMP`.
    pub temp_dirs: Vec<PathBuf>,
    /// The default install directories a sandbox must not be.
    pub default_dirs: Vec<PathBuf>,
    /// System directories of the child `PATH`.
    pub system_path: Vec<PathBuf>,
    /// Further directories of the child `PATH` (the tool `q2` needs from
    /// outside the copy, such as `pandoc`); each must hold no TeX tool.
    pub extra_path: Vec<PathBuf>,
    /// The [`DOWNLOAD_ENV`] variables the test process has, passed to children.
    pub download_env: Vec<(OsString, OsString)>,
}

impl Inputs {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        let home = var("HOME").map(PathBuf::from);
        let mut temp_dirs = vec![std::env::temp_dir()];
        temp_dirs.extend(var("RUNNER_TEMP").map(PathBuf::from));
        let pandoc = if cfg!(windows) {
            "pandoc.exe"
        } else {
            "pandoc"
        };
        let extra_path = var("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .find(|d| d.join(pandoc).is_file())
            .into_iter()
            .collect();
        Self {
            root: var("TINYTEX_DIR").map(PathBuf::from),
            nonce: var("TINYTEX_SANDBOX_NONCE").map(|v| v.to_string_lossy().into_owned()),
            temp_dirs,
            default_dirs: home
                .into_iter()
                .flat_map(|h| [h.join(".TinyTeX"), h.join("Library").join("TinyTeX")])
                .collect(),
            system_path: ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
                .iter()
                .map(PathBuf::from)
                .collect(),
            extra_path,
            // Not filtered for emptiness: an empty TL_DOWNLOAD_ARGS is meaningful to tlmgr.
            download_env: DOWNLOAD_ENV
                .iter()
                .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
                .collect(),
        }
    }
}

/// A disposable tree that passed every check.
pub struct Sandbox {
    /// The canonical root.
    pub root: PathBuf,
    /// The fresh `HOME` the children get.
    pub home: PathBuf,
    /// The distribution resolved in the child environment.
    pub dist: Distribution,
    path: OsString,
    download_env: Vec<(OsString, OsString)>,
}

impl Sandbox {
    /// A command for `program` in the cleared child environment: only `PATH`,
    /// `HOME`, `TMPDIR`, `LANG`, and `TINYTEX_DIR` are set, plus the
    /// [`DOWNLOAD_ENV`] variables the test process had.
    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .env("PATH", &self.path)
            .env("HOME", &self.home)
            .env("TMPDIR", self.home.join("tmp"))
            .env("LANG", "C")
            .env("TINYTEX_DIR", &self.root)
            .envs(self.download_env.iter().map(|(k, v)| (k, v)));
        cmd
    }

    /// Runs one of the distribution's programs in the child environment.
    pub fn run(&self, program: &str, args: &[&str]) -> io::Result<Output> {
        self.command(self.dist.bin_dir.join(program))
            .args(args)
            .output()
    }

    /// The child's `PATH`.
    pub fn path(&self) -> &OsStr {
        &self.path
    }

    /// Whether TeX Live package `name` is installed in the sandbox (`tlmgr info --list
    /// --only-installed --data name`, which prints the name only when it is installed). Local:
    /// no download.
    pub fn is_installed(&self, name: &str) -> bool {
        let out = self
            .run(
                "tlmgr",
                &["info", "--list", "--only-installed", "--data", "name", name],
            )
            .unwrap_or_else(|e| panic!("run tlmgr info in the sandbox: {e}"));
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == name)
    }

    /// Remove TeX Live packages from the sandbox with `tlmgr remove`, and panic unless each is
    /// gone afterwards. An auto-install test calls it for a package the CI tree carries because
    /// other tests need it, so the test still starts without it (bd-eo2yetnp). Local: no
    /// download, so it needs no network.
    pub fn remove_packages(&self, names: &[&str]) {
        let mut args = vec!["remove"];
        args.extend_from_slice(names);
        let out = self
            .run("tlmgr", &args)
            .unwrap_or_else(|e| panic!("run tlmgr remove in the sandbox: {e}"));
        for name in names {
            assert!(
                !self.is_installed(name),
                "tlmgr remove {name} left it installed: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

fn canon(p: &Path) -> Result<PathBuf, Refusal> {
    p.canonicalize()
        .map_err(|_| Refusal::RootUnreadable(p.to_path_buf()))
}

/// The gate's decision for `i`.
pub fn check(i: &Inputs) -> Result<Sandbox, Refusal> {
    if !cfg!(unix) {
        return Err(Refusal::Unsupported);
    }
    let root = canon(i.root.as_deref().ok_or(Refusal::RootUnset)?)?;

    for d in &i.default_dirs {
        if let Ok(d) = d.canonicalize()
            && root.starts_with(&d)
        {
            return Err(Refusal::DefaultInstallDir(d));
        }
    }
    let under_temp = i
        .temp_dirs
        .iter()
        .filter_map(|t| t.canonicalize().ok())
        .any(|t| root != t && root.starts_with(&t));
    if !under_temp {
        return Err(Refusal::NotUnderTemp(root));
    }

    let sentinel = std::fs::read_to_string(root.join("DISPOSABLE_TINYTEX"))
        .map_err(|_| Refusal::SentinelMissing)?;
    let mut lines = sentinel.lines();
    let named = lines.next().unwrap_or("");
    if Path::new(named) != root {
        return Err(Refusal::SentinelPath {
            expected: root,
            found: named.to_owned(),
        });
    }
    match (&i.nonce, lines.next()) {
        (Some(want), Some(have)) if want == have => {}
        _ => return Err(Refusal::NonceMismatch),
    }
    if !root.join("COMPLETE").exists() {
        return Err(Refusal::Incomplete);
    }

    // The child environment: the copy's bin directories, then the others.
    let home = PathBuf::from(format!("{}.home", root.display()));
    std::fs::create_dir_all(home.join("tmp")).map_err(|_| Refusal::RootUnreadable(home.clone()))?;
    for dir in i.system_path.iter().chain(&i.extra_path) {
        if TEX_TOOLS.iter().any(|t| dir.join(t).exists()) {
            return Err(Refusal::SystemPathHasTex(dir.clone()));
        }
    }
    let mut bins: Vec<PathBuf> = std::fs::read_dir(root.join("bin"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    bins.sort();
    let path = std::env::join_paths(bins.iter().chain(&i.system_path).chain(&i.extra_path))
        .map_err(|_| Refusal::NoDistribution)?;

    // The distribution the code under test will use, resolved the way it would
    // be in the child: its HOME and its PATH, not this process's.
    let mut cfg = Config::default();
    cfg.install_dir = Some(root.clone());
    let mut host = HostEnv::current();
    host.home = Some(home.clone());
    let dist = find_with(&cfg, &host, Some(&path), &[])
        .ok()
        .flatten()
        .ok_or(Refusal::NoDistribution)?;
    if dist
        .root
        .as_deref()
        .and_then(|r| r.canonicalize().ok())
        .as_deref()
        != Some(root.as_path())
    {
        return Err(Refusal::NoDistribution);
    }
    let inside = |what: &'static str, p: &Path| -> Result<(), Refusal> {
        let real = p.canonicalize().map_err(|_| Refusal::EscapesRoot {
            what,
            real: p.to_path_buf(),
        })?;
        if real.starts_with(&root) {
            Ok(())
        } else {
            Err(Refusal::EscapesRoot { what, real })
        }
    };
    inside("tlmgr", &dist.tlmgr)?;
    inside("the engine bin directory", &dist.bin_dir)?;
    inside("kpsewhich", &dist.bin_dir.join("kpsewhich"))?;

    let sandbox = Sandbox {
        root: root.clone(),
        home,
        dist,
        path,
        download_env: i.download_env.clone(),
    };
    let out = sandbox
        .run("kpsewhich", &["-var-value=TEXMFROOT"])
        .map_err(|e| Refusal::KpsewhichRoot {
            got: format!("(failed to run: {e})"),
        })?;
    let got = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let same = out.status.success() && Path::new(&got).canonicalize().is_ok_and(|g| g == root);
    if !same {
        return Err(Refusal::KpsewhichRoot { got });
    }
    Ok(sandbox)
}

/// A [`Sandbox`], or `None` after printing why the test skips; panics instead
/// when `QUARTO_REQUIRE_SANDBOX=1`.
pub fn gate(test: &str) -> Option<Sandbox> {
    match check(&Inputs::from_env()) {
        Ok(s) => Some(s),
        Err(r) => {
            assert!(
                std::env::var("QUARTO_REQUIRE_SANDBOX").as_deref() != Ok("1"),
                "{test}: QUARTO_REQUIRE_SANDBOX=1 but the sandbox gate refused: {r}"
            );
            eprintln!(
                "skipped {test}: no disposable TeX tree ({r}); run it with \
                 `cargo xtask tex-sandbox -- -E 'test(/tex_mutates_tree::/)'` \
                 (QUARTO_REQUIRE_SANDBOX=1 fails instead)"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    //! One test per refusal, each with every other check satisfied, so a gate
    //! that skips one check fails that test.
    use super::*;

    #[cfg(unix)]
    mod unix {
        use std::os::unix::fs::{PermissionsExt, symlink};

        use tempfile::TempDir;

        use super::*;

        const NONCE: &str = "nonce-1";

        fn script(path: &Path, body: &str) {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        /// A kpsewhich that prints the root it lives in (shell builtins only:
        /// the child `PATH` holds no other tools).
        const KPSEWHICH_OWN_ROOT: &str = r#"cd "${0%/*}/../.." && pwd -P"#;

        struct Fixture {
            _keep: TempDir,
            tmp: PathBuf,
            root: PathBuf,
            other: PathBuf,
            system: PathBuf,
            extra: PathBuf,
        }

        impl Fixture {
            fn new() -> Self {
                let keep = tempfile::tempdir().unwrap();
                let top = keep.path().canonicalize().unwrap();
                let tmp = top.join("tmp");
                let other = top.join("other");
                let system = top.join("system");
                let extra = top.join("extra");
                for d in [&tmp, &other, &system, &extra] {
                    std::fs::create_dir(d).unwrap();
                }
                let root = tmp.join("tinytex-sandbox.test01");
                let bin = root.join("bin/arch");
                std::fs::create_dir_all(&bin).unwrap();
                script(&bin.join("tlmgr"), "exit 0");
                script(&bin.join("kpsewhich"), KPSEWHICH_OWN_ROOT);
                std::fs::write(
                    root.join("DISPOSABLE_TINYTEX"),
                    format!("{}\n{NONCE}\n", root.display()),
                )
                .unwrap();
                std::fs::write(root.join("COMPLETE"), "").unwrap();
                Self {
                    _keep: keep,
                    tmp,
                    root,
                    other,
                    system,
                    extra,
                }
            }

            fn inputs(&self) -> Inputs {
                Inputs {
                    root: Some(self.root.clone()),
                    nonce: Some(NONCE.to_owned()),
                    temp_dirs: vec![self.tmp.clone()],
                    default_dirs: vec![self.other.join(".TinyTeX")],
                    system_path: vec![self.system.clone()],
                    extra_path: vec![self.extra.clone()],
                    download_env: vec![
                        ("TL_DOWNLOAD_PROGRAM".into(), "curl".into()),
                        ("TL_DOWNLOAD_ARGS".into(), "--max-time 180 --output".into()),
                    ],
                }
            }

            fn bin(&self) -> PathBuf {
                self.root.join("bin/arch")
            }
        }

        fn refused(i: &Inputs) -> Refusal {
            match check(i) {
                Ok(_) => panic!("the gate accepted inputs that must be refused: {i:?}"),
                Err(r) => r,
            }
        }

        #[test]
        fn a_complete_sandbox_is_accepted() {
            let f = Fixture::new();
            let sb = check(&f.inputs()).unwrap_or_else(|r| panic!("refused: {r}"));
            assert_eq!(sb.root, f.root);
            assert_eq!(sb.home, PathBuf::from(format!("{}.home", f.root.display())));
            assert!(
                sb.home.is_dir(),
                "the gate creates the sibling home directory"
            );
            assert_eq!(sb.dist.root.as_deref(), Some(f.root.as_path()));
        }

        #[test]
        fn refuses_when_no_root_is_given() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.root = None;
            assert_eq!(refused(&i), Refusal::RootUnset);
        }

        #[test]
        fn refuses_a_root_that_does_not_exist() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.root = Some(f.tmp.join("tinytex-sandbox.typo"));
            assert!(matches!(refused(&i), Refusal::RootUnreadable(_)));
        }

        #[test]
        fn refuses_the_default_install_directory_itself() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.default_dirs = vec![f.root.clone()];
            assert!(matches!(refused(&i), Refusal::DefaultInstallDir(_)));
        }

        #[test]
        fn refuses_a_root_inside_a_default_install_directory() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.default_dirs = vec![f.tmp.clone()];
            assert!(matches!(refused(&i), Refusal::DefaultInstallDir(_)));
        }

        #[test]
        fn refuses_a_default_install_directory_named_through_a_symlink() {
            // A lexical comparison is defeated by a symlinked home.
            let f = Fixture::new();
            let link = f.other.join("home-link");
            symlink(&f.root, &link).unwrap();
            let mut i = f.inputs();
            i.default_dirs = vec![link];
            assert!(matches!(refused(&i), Refusal::DefaultInstallDir(_)));
        }

        #[test]
        fn refuses_a_root_outside_the_temporary_directories() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.temp_dirs = vec![f.other.clone()];
            assert!(matches!(refused(&i), Refusal::NotUnderTemp(_)));
        }

        #[test]
        fn a_root_inside_the_second_temporary_directory_is_accepted() {
            // $RUNNER_TEMP is a second allowed base.
            let f = Fixture::new();
            let mut i = f.inputs();
            i.temp_dirs = vec![f.other.clone(), f.tmp.clone()];
            check(&i).unwrap_or_else(|r| panic!("refused: {r}"));
        }

        #[test]
        fn refuses_a_root_without_the_sentinel() {
            let f = Fixture::new();
            std::fs::remove_file(f.root.join("DISPOSABLE_TINYTEX")).unwrap();
            assert_eq!(refused(&f.inputs()), Refusal::SentinelMissing);
        }

        #[test]
        fn refuses_a_sentinel_that_names_another_path() {
            // What a copy of a sandbox looks like.
            let f = Fixture::new();
            std::fs::write(
                f.root.join("DISPOSABLE_TINYTEX"),
                format!("/somewhere/else\n{NONCE}\n"),
            )
            .unwrap();
            assert!(matches!(refused(&f.inputs()), Refusal::SentinelPath { .. }));
        }

        #[test]
        fn refuses_another_runs_nonce() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.nonce = Some("a-different-nonce".to_owned());
            assert_eq!(refused(&i), Refusal::NonceMismatch);
        }

        #[test]
        fn refuses_when_the_nonce_is_not_exported() {
            let f = Fixture::new();
            let mut i = f.inputs();
            i.nonce = None;
            assert_eq!(refused(&i), Refusal::NonceMismatch);
        }

        #[test]
        fn refuses_a_copy_that_did_not_finish() {
            let f = Fixture::new();
            std::fs::remove_file(f.root.join("COMPLETE")).unwrap();
            assert_eq!(refused(&f.inputs()), Refusal::Incomplete);
        }

        #[test]
        fn refuses_a_root_without_a_tlmgr_and_does_not_fall_back_to_the_path() {
            let f = Fixture::new();
            std::fs::remove_file(f.bin().join("tlmgr")).unwrap();
            assert_eq!(refused(&f.inputs()), Refusal::NoDistribution);
        }

        #[test]
        fn refuses_a_tlmgr_whose_real_path_leaves_the_root() {
            let f = Fixture::new();
            let outside = f.other.join("tlmgr.pl");
            script(&outside, "exit 0");
            std::fs::remove_file(f.bin().join("tlmgr")).unwrap();
            symlink(&outside, f.bin().join("tlmgr")).unwrap();
            assert!(matches!(refused(&f.inputs()), Refusal::EscapesRoot { .. }));
        }

        #[test]
        fn refuses_a_kpsewhich_whose_real_path_leaves_the_root() {
            let f = Fixture::new();
            let outside = f.other.join("kpsewhich");
            // It would even print the right root: only the path check catches it.
            script(&outside, &format!("echo {}", f.root.display()));
            std::fs::remove_file(f.bin().join("kpsewhich")).unwrap();
            symlink(&outside, f.bin().join("kpsewhich")).unwrap();
            assert!(matches!(refused(&f.inputs()), Refusal::EscapesRoot { .. }));
        }

        #[test]
        fn refuses_a_system_directory_that_holds_a_tex_tool() {
            for tool in TEX_TOOLS {
                let f = Fixture::new();
                script(&f.system.join(tool), "exit 0");
                assert!(
                    matches!(refused(&f.inputs()), Refusal::SystemPathHasTex(_)),
                    "{tool}"
                );
            }
        }

        #[test]
        fn refuses_an_extra_directory_that_holds_a_tex_tool() {
            // `pandoc` may live next to a TeX install (`/usr/local/bin`).
            for tool in TEX_TOOLS {
                let f = Fixture::new();
                script(&f.extra.join(tool), "exit 0");
                assert!(
                    matches!(refused(&f.inputs()), Refusal::SystemPathHasTex(_)),
                    "{tool}"
                );
            }
        }

        #[test]
        fn refuses_a_kpsewhich_that_prints_another_root() {
            let f = Fixture::new();
            script(
                &f.bin().join("kpsewhich"),
                "echo /Users/someone/Library/TinyTeX",
            );
            assert!(matches!(
                refused(&f.inputs()),
                Refusal::KpsewhichRoot { .. }
            ));
        }

        #[test]
        fn refuses_a_kpsewhich_that_fails() {
            let f = Fixture::new();
            script(&f.bin().join("kpsewhich"), "exit 3");
            assert!(matches!(
                refused(&f.inputs()),
                Refusal::KpsewhichRoot { .. }
            ));
        }

        #[test]
        fn the_child_environment_is_cleared_and_the_paths_are_forced() {
            let f = Fixture::new();
            let sb = check(&f.inputs()).unwrap();
            let out = sb
                .command("/usr/bin/env")
                .env("KEEP_ME", "yes")
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let vars: std::collections::BTreeMap<&str, &str> =
                text.lines().filter_map(|l| l.split_once('=')).collect();

            assert_eq!(vars.get("HOME").copied(), Some(sb.home.to_str().unwrap()));
            assert_eq!(
                vars.get("TINYTEX_DIR").copied(),
                Some(f.root.to_str().unwrap())
            );
            let path = vars.get("PATH").copied().unwrap();
            assert!(path.starts_with(f.bin().to_str().unwrap()), "{path}");
            assert!(path.contains(f.extra.to_str().unwrap()), "{path}");
            assert_eq!(vars.get("KEEP_ME").copied(), Some("yes"));
            // The downloader bound reaches the child, so the on-demand installs of the
            // package-mutating tests cannot hang on a stalled mirror (bd-eo2yetnp).
            assert_eq!(vars.get("TL_DOWNLOAD_PROGRAM").copied(), Some("curl"));
            assert_eq!(
                vars.get("TL_DOWNLOAD_ARGS").copied(),
                Some("--max-time 180 --output")
            );
            // The parent's own variables do not reach the child.
            assert!(!vars.contains_key("CARGO_MANIFEST_DIR"), "{text}");
            assert!(!vars.contains_key("CARGO"), "{text}");
        }
    }

    /// When a sandbox is exported (CI's copy step, or `cargo xtask tex-sandbox`),
    /// the gate must accept it: otherwise every mutating test skips, or fails
    /// under `QUARTO_REQUIRE_SANDBOX=1` with a refusal that names no test. Skips
    /// when none is exported.
    #[test]
    fn the_exported_sandbox_is_accepted() {
        if std::env::var_os("TINYTEX_SANDBOX_NONCE").is_none() {
            eprintln!("skipped: no sandbox is exported (TINYTEX_SANDBOX_NONCE is unset)");
            return;
        }
        check(&Inputs::from_env())
            .unwrap_or_else(|r| panic!("the exported sandbox was refused: {r}"));
    }

    #[cfg(not(unix))]
    #[test]
    fn a_non_unix_build_refuses_everything() {
        let i = Inputs {
            root: None,
            nonce: None,
            temp_dirs: vec![],
            default_dirs: vec![],
            system_path: vec![],
            extra_path: vec![],
            download_env: vec![],
        };
        assert_eq!(check(&i).err(), Some(Refusal::Unsupported));
    }
}
