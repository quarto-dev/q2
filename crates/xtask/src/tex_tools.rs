//! Detection of the TeX toolset for `cargo xtask dev-setup` and `verify`
//! (plan 6.1).
//!
//! `xtask` cannot depend on `quarto-test` (it is meant to build fast), so the
//! probe here repeats the gate's order: an engine on `PATH`, then
//! `TINYTEX_DIR`, then a TinyTeX in its platform-standard directory. Plan 6.5a
//! replaces both probes with the `tinytex` crate's `find`.

use std::path::{Path, PathBuf};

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

/// TinyTeX roots in probe order: `(label, root)`.
fn roots(
    tinytex_dir: Option<&Path>,
    home: Option<&Path>,
    appdata: Option<&Path>,
) -> Vec<(String, PathBuf)> {
    let mut r = Vec::new();
    if let Some(d) = tinytex_dir {
        r.push(("TINYTEX_DIR".to_string(), d.to_path_buf()));
    }
    if let Some(h) = home {
        r.push(("~/Library/TinyTeX".to_string(), h.join("Library/TinyTeX")));
        r.push(("~/.TinyTeX".to_string(), h.join(".TinyTeX")));
    }
    if let Some(a) = appdata {
        r.push(("%APPDATA%/TinyTeX".to_string(), a.join("TinyTeX")));
    }
    r
}

fn tool_in_root(root: &Path, name: &str) -> bool {
    if root.join(exe(name)).is_file() {
        return true;
    }
    std::fs::read_dir(root.join("bin")).is_ok_and(|rd| {
        rd.filter_map(|e| e.ok())
            .any(|e| e.path().join(exe(name)).is_file())
    })
}

/// A tool that ships in TinyTeX: on `PATH`, else in a TinyTeX root.
fn tinytex_tool(
    path_dirs: &[PathBuf],
    name: &str,
    tinytex_dir: Option<&Path>,
    home: Option<&Path>,
    appdata: Option<&Path>,
) -> bool {
    on_path(path_dirs, name)
        || roots(tinytex_dir, home, appdata)
            .iter()
            .any(|(_, r)| tool_in_root(r, name))
}

/// Probe an explicit environment (testable against temporary layouts).
pub(crate) fn detect_in(
    path_dirs: &[PathBuf],
    tinytex_dir: Option<&Path>,
    home: Option<&Path>,
    appdata: Option<&Path>,
) -> Found {
    Found {
        engine: tinytex_tool(path_dirs, "pdflatex", tinytex_dir, home, appdata),
        context: tinytex_tool(path_dirs, "context", tinytex_dir, home, appdata),
        tectonic: on_path(path_dirs, "tectonic"),
        rsvg_convert: on_path(path_dirs, "rsvg-convert"),
    }
}

/// Probe the real environment.
pub(crate) fn detect() -> Found {
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let tinytex_dir = std::env::var_os("TINYTEX_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    detect_in(
        &path_dirs,
        tinytex_dir.as_deref(),
        home.as_deref(),
        appdata.as_deref(),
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

    #[test]
    fn detection_finds_a_tinytex_that_is_not_on_path() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join("Library/TinyTeX/bin/universal-darwin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(exe("pdflatex")), "").unwrap();
        let found = detect_in(&[], None, Some(home.path()), None);
        assert!(found.engine);
        assert!(!found.tectonic && !found.rsvg_convert && !found.context);
        assert!(!detect_in(&[], None, Some(tempfile::tempdir().unwrap().path()), None).engine);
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
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(exe("pdflatex")), "").unwrap();
        assert!(!detect_in(&[], None, Some(home.path()), None).context);
        fs::write(bin.join(exe("context")), "").unwrap();
        assert!(detect_in(&[], None, Some(home.path()), None).context);
        let on_path = tempfile::tempdir().unwrap();
        fs::write(on_path.path().join(exe("context")), "").unwrap();
        let found = detect_in(&[on_path.path().to_path_buf()], None, None, None);
        assert!(found.context && !found.engine);
    }
}
