//! Detection of the TeX toolset for `cargo xtask dev-setup` and `verify`
//! (plan 6.1).
//!
//! `xtask` cannot depend on `quarto-test` (it is meant to build fast), so it
//! locates the TeX with the `tinytex` crate's `find`, as the compile and the
//! test gate do: the distribution it finds supplies the engine, and with none
//! the engine comes from `PATH`. A `TINYTEX_DIR` that names no TinyTeX is an
//! error, as it is for the compile, not a fall-through to another TeX.

use std::path::PathBuf;

/// What a probe found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub engine: bool,
    pub tectonic: bool,
    pub rsvg_convert: bool,
    /// `context` (plan 6.2), installed into TinyTeX or on `PATH`.
    pub context: bool,
}

/// What `verify` does about TeX, decided from what was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TexPreflight {
    /// Engine, `tectonic`, `rsvg-convert` and `context` all found: run the tests with
    /// `QUARTO_REQUIRE_TEX=1`, as CI does, so a broken install fails instead
    /// of skipping.
    Require,
    /// An engine but not every other tool: warn, name the missing tools and
    /// let the tests that need them skip. Requiring here would make every
    /// contributor with TinyTeX but no `tectonic` fail.
    Partial { missing: Vec<&'static str> },
    /// No engine: warn and run with the TeX tests skipping. A green local
    /// `verify` without TeX is looser than CI.
    Absent,
}

/// The preflight decision, pure over what was found.
pub(crate) fn classify(found: Found) -> TexPreflight {
    if !found.engine {
        return TexPreflight::Absent;
    }
    let mut missing = Vec::new();
    if !found.tectonic {
        missing.push("tectonic");
    }
    if !found.rsvg_convert {
        missing.push("rsvg-convert");
    }
    if !found.context {
        missing.push("context");
    }
    if missing.is_empty() {
        TexPreflight::Require
    } else {
        TexPreflight::Partial { missing }
    }
}

/// The `verify --e2e` gate over what was found (plan 6.11), pure.
///
/// Unlike [`classify`], which lets a contributor without TeX run the Rust
/// suite, this fails: the preview e2e specs that need TeX skip when it is
/// missing, so only a failing preflight makes a green `--e2e` mean they ran.
/// Only the tools the CLI PDF spec needs are required, a TeX engine and
/// `rsvg-convert`; `tectonic` and `context` stay optional.
pub(crate) fn e2e_preflight(found: Found) -> anyhow::Result<()> {
    let mut missing = Vec::new();
    if !found.engine {
        missing.push(format!(
            "a TeX engine (pdflatex; looked in {})",
            searched_places()
        ));
    }
    if !found.rsvg_convert {
        missing.push("rsvg-convert (on PATH)".to_string());
    }
    if missing.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "the TeX e2e specs need {}. Install TinyTeX and librsvg (see dev-docs/tex.md); \
         without them the specs would skip and a green --e2e would prove nothing",
        missing.join(" and ")
    )
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn on_path(path_dirs: &[PathBuf], name: &str) -> bool {
    path_dirs.iter().any(|d| d.join(exe(name)).is_file())
}

/// Whether a `typst` executable is on `PATH` (the Typst preflight of `verify`, plan 8.1).
pub(crate) fn typst_on_path() -> bool {
    let dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    on_path(&dirs, "typst")
}

/// Probe an explicit environment (testable against temporary layouts): the
/// distribution `find_with` picks under `cfg` and `host`, else `PATH`.
pub(crate) fn detect_in(
    cfg: &tinytex::Config,
    host: &tinytex::detect::HostEnv,
    path_dirs: &[PathBuf],
    extra: &[PathBuf],
) -> Result<Found, tinytex::detect::DetectError> {
    let path = std::env::join_paths(path_dirs).ok();
    let dist = tinytex::detect::find_with(cfg, host, path.as_deref(), extra)?;
    let bin = dist.map(|d| d.bin_dir);
    let in_bin = |name: &str| bin.as_ref().is_some_and(|b| b.join(exe(name)).is_file());
    Ok(Found {
        // The compile takes the engine from the distribution once it has one.
        engine: if bin.is_some() {
            in_bin("pdflatex")
        } else {
            on_path(path_dirs, "pdflatex")
        },
        // `context` is looked for on `PATH` first, then in the distribution.
        context: on_path(path_dirs, "context") || in_bin("context"),
        tectonic: on_path(path_dirs, "tectonic"),
        rsvg_convert: on_path(path_dirs, "rsvg-convert"),
    })
}

/// Probe the real environment.
pub(crate) fn detect() -> Result<Found, tinytex::detect::DetectError> {
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let extra = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Library/TeX/texbin")]
    } else {
        Vec::new()
    };
    detect_in(
        &tinytex::Config::from_env(),
        &tinytex::detect::HostEnv::current(),
        &path_dirs,
        &extra,
    )
}

/// Where the engine is looked for, for messages.
pub(crate) fn searched_places() -> String {
    "PATH, TINYTEX_DIR, ~/Library/TinyTeX, ~/.TinyTeX, %APPDATA%/TinyTeX".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tinytex::detect::{HostEnv, HostOs};

    fn all() -> Found {
        Found {
            engine: true,
            tectonic: true,
            rsvg_convert: true,
            context: true,
        }
    }

    /// Outcome 1: a complete toolset requires TeX.
    #[test]
    fn complete_toolset_requires_tex() {
        assert_eq!(classify(all()), TexPreflight::Require);
    }

    /// Outcome 2: an engine with a tool missing warns and does not require.
    #[test]
    fn engine_without_other_tools_is_partial() {
        let found = Found {
            tectonic: false,
            ..all()
        };
        assert_eq!(
            classify(found),
            TexPreflight::Partial {
                missing: vec!["tectonic"]
            }
        );
        let found = Found {
            tectonic: false,
            rsvg_convert: false,
            ..all()
        };
        assert_eq!(
            classify(found),
            TexPreflight::Partial {
                missing: vec!["tectonic", "rsvg-convert"]
            }
        );
        // ConTeXt (plan 6.2) is a fourth optional tool.
        let found = Found {
            context: false,
            ..all()
        };
        assert_eq!(
            classify(found),
            TexPreflight::Partial {
                missing: vec!["context"]
            }
        );
    }

    /// Outcome 3: no engine skips the TeX tests with a warning.
    #[test]
    fn no_engine_is_absent_whatever_else_is_found() {
        assert_eq!(
            classify(Found {
                engine: false,
                ..all()
            }),
            TexPreflight::Absent
        );
    }

    /// A host with `home` as its home directory.
    fn host(os: HostOs, home: Option<&Path>) -> HostEnv {
        HostEnv {
            os,
            home: home.map(Path::to_path_buf),
            appdata: None,
            program_data: None,
        }
    }

    /// A TinyTeX `bin` directory with `tlmgr` and `tools`, as `find` requires.
    fn tinytex_bin(bin: &Path, tools: &[&str]) {
        fs::create_dir_all(bin).unwrap();
        // tinytex looks for `tlmgr.bat` on Windows; the tools are `.exe` files.
        let tlmgr = bin.join(if cfg!(windows) { "tlmgr.bat" } else { "tlmgr" });
        fs::write(&tlmgr, "").unwrap();
        make_executable(&tlmgr);
        for t in tools {
            let f = bin.join(exe(t));
            fs::write(&f, "").unwrap();
            make_executable(&f);
        }
    }

    #[cfg(unix)]
    fn make_executable(f: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(f, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn make_executable(_: &Path) {}

    #[test]
    fn detection_finds_a_tinytex_that_is_not_on_path() {
        let home = tempfile::tempdir().unwrap();
        tinytex_bin(
            &home.path().join("Library/TinyTeX/bin/universal-darwin"),
            &["pdflatex"],
        );
        let cfg = tinytex::Config::default();
        let found = detect_in(&cfg, &host(HostOs::MacOs, Some(home.path())), &[], &[]).unwrap();
        assert!(found.engine);
        assert!(!found.tectonic && !found.rsvg_convert && !found.context);
        let empty = tempfile::tempdir().unwrap();
        let found = detect_in(&cfg, &host(HostOs::MacOs, Some(empty.path())), &[], &[]).unwrap();
        assert!(!found.engine);
    }

    /// A `TINYTEX_DIR` that names no TinyTeX is the error the compile reports, not the engine
    /// on `PATH` (robustness plan, Phase 4's q2 half).
    #[test]
    fn an_invalid_tinytex_dir_is_an_error_not_the_engine_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(exe("pdflatex")), "").unwrap();
        let mut cfg = tinytex::Config::default();
        cfg.install_dir = Some(tmp.path().join("no-such-tinytex"));
        let err = detect_in(
            &cfg,
            &host(HostOs::Linux, None),
            &[tmp.path().to_path_buf()],
            &[],
        )
        .unwrap_err();
        assert!(err.to_string().contains("TINYTEX_DIR"), "{err}");
    }

    /// `verify --e2e` fails, naming the cause, when the engine or
    /// `rsvg-convert` is missing; `tectonic` and `context` do not matter.
    #[test]
    fn e2e_preflight_requires_engine_and_rsvg_convert() {
        assert!(e2e_preflight(all()).is_ok());
        let only_needed = Found {
            tectonic: false,
            context: false,
            ..all()
        };
        assert!(e2e_preflight(only_needed).is_ok());

        let no_engine = e2e_preflight(Found {
            engine: false,
            ..all()
        })
        .unwrap_err()
        .to_string();
        assert!(no_engine.contains("TeX engine"), "{no_engine}");
        assert!(!no_engine.contains("rsvg-convert"), "{no_engine}");
        assert!(no_engine.contains(&searched_places()), "{no_engine}");

        let no_rsvg = e2e_preflight(Found {
            rsvg_convert: false,
            ..all()
        })
        .unwrap_err()
        .to_string();
        assert!(no_rsvg.contains("rsvg-convert"), "{no_rsvg}");
        assert!(!no_rsvg.contains("TeX engine"), "{no_rsvg}");

        let neither = e2e_preflight(Found {
            engine: false,
            rsvg_convert: false,
            ..all()
        })
        .unwrap_err()
        .to_string();
        assert!(neither.contains("TeX engine") && neither.contains("rsvg-convert"));
    }

    /// ConTeXt installed into a TinyTeX tree is found there, not only on
    /// `PATH` (plan 6.2 installs it with `tlmgr`).
    #[test]
    fn detection_finds_context_inside_tinytex() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".TinyTeX/bin/x86_64-linux");
        tinytex_bin(&bin, &["pdflatex"]);
        let cfg = tinytex::Config::default();
        let linux = host(HostOs::Linux, Some(home.path()));
        assert!(!detect_in(&cfg, &linux, &[], &[]).unwrap().context);
        fs::write(bin.join(exe("context")), "").unwrap();
        assert!(detect_in(&cfg, &linux, &[], &[]).unwrap().context);
        let on_path = tempfile::tempdir().unwrap();
        fs::write(on_path.path().join(exe("context")), "").unwrap();
        let found = detect_in(
            &cfg,
            &host(HostOs::Linux, None),
            &[on_path.path().to_path_buf()],
            &[],
        )
        .unwrap();
        assert!(found.context && !found.engine);
    }
}
