//! Dev setup command - Install required development tools.
//!
//! Checks for required tools and installs any that are missing.
//! Uses `cargo-binstall` for faster installs when available,
//! falling back to `cargo install` (`--locked` except for wasm-bindgen-cli) otherwise.

use anyhow::{Context, Result, bail};
use std::process::Command;

/// A tool required for development.
struct Tool {
    /// Cargo package name (used for install).
    package: &'static str,
    /// Command and args to check if the tool is installed.
    check_cmd: &'static str,
    check_args: &'static [&'static str],
    /// If set, the tool must report exactly this version string (matched as a
    /// substring of its `--version` output).  A wrong version is treated the
    /// same as "not installed" and the pinned version is (re-)installed.
    required_version: Option<&'static str>,
    /// Pass `--locked` to the `cargo install` fallback.
    locked: bool,
}

const TOOLS: &[Tool] = &[
    Tool {
        package: "cargo-nextest",
        check_cmd: "cargo",
        check_args: &["nextest", "--version"],
        required_version: None,
        locked: true,
    },
    Tool {
        package: "tree-sitter-cli",
        check_cmd: "tree-sitter",
        check_args: &["--version"],
        required_version: None,
        locked: true,
    },
    // wasm-bindgen-cli must exactly match the wasm-bindgen crate version locked
    // in crates/wasm-quarto-hub-client/Cargo.lock.  A version mismatch produces
    // a hard build error ("schema version … must exactly match").
    Tool {
        package: "wasm-bindgen-cli",
        check_cmd: "wasm-bindgen",
        check_args: &["--version"],
        required_version: Some("0.2.114"),
        // Unlocked on purpose: see `wasm_bindgen_cli_is_installed_without_locked`.
        locked: false,
    },
];

fn is_installed(tool: &Tool) -> bool {
    let output = Command::new(tool.check_cmd).args(tool.check_args).output();

    let Ok(output) = output else { return false };
    if !output.status.success() {
        return false;
    }

    if let Some(required) = tool.required_version {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined = format!("{stdout}{stderr}");
        if !combined.contains(required) {
            let found = combined.lines().next().unwrap_or("unknown").trim();
            println!(
                "  {} — wrong version installed ({found}), need {required}",
                tool.package
            );
            return false;
        }
    }

    true
}

fn has_binstall() -> bool {
    Command::new("cargo")
        .args(["binstall", "--version"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Arguments for the `cargo install` fallback.
fn cargo_install_args(tool: &Tool) -> Vec<&'static str> {
    let mut args = vec!["install"];
    if tool.locked {
        args.push("--locked");
    }
    if let Some(v) = tool.required_version {
        args.extend(["--version", v]);
    }
    args.push(tool.package);
    args
}

fn install(tool: &Tool, use_binstall: bool) -> Result<()> {
    let package = tool.package;
    // Build the versioned package spec, e.g. "wasm-bindgen-cli@0.2.114"
    let versioned = tool
        .required_version
        .map_or_else(|| package.to_string(), |v| format!("{package}@{v}"));

    if use_binstall {
        println!("  Installing {versioned} via cargo binstall...");
        let status = Command::new("cargo")
            .args(["binstall", "--no-confirm", &versioned])
            .status()
            .with_context(|| format!("Failed to run cargo binstall {versioned}"))?;

        if status.success() {
            return Ok(());
        }
        println!("  binstall failed, falling back to cargo install...");
    }

    let args = cargo_install_args(tool);

    println!("  Installing {versioned} via cargo install...");
    let status = Command::new("cargo")
        .args(&args)
        .status()
        .with_context(|| format!("Failed to run cargo install {versioned}"))?;

    if !status.success() {
        bail!("Failed to install {versioned}");
    }

    Ok(())
}

pub fn run() -> Result<()> {
    println!("Checking development tools...\n");

    let use_binstall = has_binstall();
    if use_binstall {
        println!("  cargo-binstall detected — using binary installs\n");
    }

    let mut installed = 0u32;
    let mut already = 0u32;

    for tool in TOOLS {
        if is_installed(tool) {
            println!("  {} — already installed", tool.package);
            already += 1;
        } else {
            install(tool, use_binstall)?;
            installed += 1;
        }
    }

    println!();
    if installed == 0 {
        println!("All {already} tools already installed. Nothing to do.");
    } else {
        println!("Installed {installed} tool(s), {already} already present.");
    }

    check_cmake();
    check_node();
    check_pandoc();
    check_tex();
    check_wasm_opt();

    Ok(())
}

/// Check that the `node` on PATH satisfies the repo's pin (`engines.node` in
/// the root `package.json`, mirrored in `.nvmrc`). Warn-only here; `cargo
/// xtask verify` enforces it. See `node_version.rs` for why the pin needs
/// enforcing at all (bd-lh30hlvd).
fn check_node() {
    match crate::verify::find_project_root() {
        Ok(root) => crate::node_version::report_dev_setup(&root),
        Err(e) => println!("\n  Warning: cannot locate the project root to check Node: {e:#}"),
    }
}

/// Check for cmake (required — `cargo build --workspace` pulls in
/// wasmtime-c-api-impl transitively via quarto-highlight, and its build.rs
/// shells out to cmake).
fn check_cmake() {
    let Ok(output) = Command::new("cmake").arg("--version").output() else {
        warn_cmake_missing();
        return;
    };
    if !output.status.success() {
        warn_cmake_missing();
        return;
    }

    let first_line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("cmake")
        .trim()
        .to_string();
    println!("\n  {first_line} — detected");
}

fn warn_cmake_missing() {
    println!(
        "\n  Warning: cmake not found. `cargo build --workspace` will fail.\n  \
         cmake is required transitively by quarto-highlight (wasmtime-c-api-impl).\n  \
         Install:"
    );
    for line in cmake_install_hints() {
        println!("    {line}");
    }
}

/// Platform-specific cmake install commands. Order matters: preferred first.
fn cmake_install_hints() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["scoop install cmake", "winget install Kitware.CMake"]
    }
    #[cfg(target_os = "macos")]
    {
        &["brew install cmake"]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &[
            "apt install cmake    # Debian/Ubuntu",
            "dnf install cmake    # Fedora/RHEL",
        ]
    }
    #[cfg(not(any(windows, unix)))]
    {
        &["See https://cmake.org/download/"]
    }
}

/// Check for wasm-opt (required — `npm run build:wasm` runs `wasm-opt -Oz`
/// on the hub-client WASM after wasm-bindgen; live-share payload plan
/// Phase 1). Not cargo-installed: the `wasm-opt` crate builds all of
/// binaryen from C++ source, which is a heavy install when every platform
/// already packages the binary.
fn check_wasm_opt() {
    let Ok(output) = Command::new("wasm-opt").arg("--version").output() else {
        warn_wasm_opt_missing();
        return;
    };
    if !output.status.success() {
        warn_wasm_opt_missing();
        return;
    }

    let first_line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("wasm-opt")
        .trim()
        .to_string();
    println!("\n  {first_line} — detected");
}

fn warn_wasm_opt_missing() {
    println!(
        "\n  Warning: wasm-opt not found. `npm run build:wasm` (hub-client) will fail.\n  \
         wasm-opt ships with binaryen. Install:"
    );
    for line in wasm_opt_install_hints() {
        println!("    {line}");
    }
}

/// Platform-specific binaryen install commands. Order matters: preferred first.
fn wasm_opt_install_hints() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["npm install -g binaryen", "scoop install binaryen"]
    }
    #[cfg(target_os = "macos")]
    {
        &["brew install binaryen", "npm install -g binaryen"]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &[
            "apt install binaryen          # Debian/Ubuntu",
            "dnf install binaryen          # Fedora/RHEL",
            "npm install -g binaryen       # any OS with node",
        ]
    }
    #[cfg(not(any(windows, unix)))]
    {
        &["npm install -g binaryen"]
    }
}

/// The pandoc-hybrid (docx/pptx) leg's floor — a distinct, stricter
/// requirement from the `3.6` pampa-comparison floor below, since it
/// exercises Lua filter APIs pampa's own tests don't touch. Named (not an
/// inline literal) so `cargo xtask lint`'s `pandoc-pin-agreement` rule can
/// reconcile it against `PANDOC_PIN` in
/// `crates/quarto-core/src/pandoc_filters/mod.rs` and the CI workflows'
/// `PANDOC_VERSION` — see
/// `claude-notes/plans/2026-09-18-pandoc-hybrid-P4-implementation.md`
/// Task 7 / Findings for Gordon, item 11(b).
pub(crate) const PANDOC_HYBRID_MIN_VERSION: (u32, u32) = (3, 13);

/// The pinned TinyTeX release the TeX tests run against. The authority is the
/// CI workflow's `TINYTEX_VERSION`; `cargo xtask lint`'s `tinytex-pin-agreement`
/// rule requires this constant and the setup section of `dev-docs/tex.md` to
/// equal it. Bump procedure: `dev-docs/tex.md`.
pub(crate) const TINYTEX_VERSION: &str = "v2026.12";

/// Check for the TeX toolset (warn-only, like [`check_pandoc`]): a TeX engine,
/// `tectonic`, `rsvg-convert` and `context`. The TeX tests skip without them; `cargo
/// xtask verify` and CI require them.
fn check_tex() {
    let found = match crate::tex_tools::detect() {
        Ok(found) => found,
        Err(e) => {
            println!("  ⚠ TeX: {e}");
            return;
        }
    };
    let mut missing = Vec::new();
    if !found.engine {
        missing.push(format!(
            "a TeX engine (looked in {})",
            crate::tex_tools::searched_places()
        ));
    }
    if !found.tectonic {
        missing.push("tectonic".to_string());
    }
    if !found.rsvg_convert {
        missing.push("rsvg-convert".to_string());
    }
    if !found.context {
        missing.push("context (ConTeXt; `tlmgr install context`)".to_string());
    }
    if missing.is_empty() {
        println!("\n  TeX — engine, tectonic, rsvg-convert and context found");
    } else {
        println!(
            "\n  Warning: missing for the TeX tests: {}.\n  They skip without them. \
             Install TinyTeX {TINYTEX_VERSION} (see dev-docs/tex.md).",
            missing.join("; ")
        );
    }
}

/// Check for Pandoc 3.6+ (optional — needed only for pampa comparison tests).
///
/// Also advises (still warn-only) on the separate, stricter
/// [`PANDOC_HYBRID_MIN_VERSION`] floor the docx/pptx Pandoc-hybrid leg
/// requires — that leg's own `L`-tier tests hard-panic on that floor
/// directly (`quarto_core::pandoc_filters::harness::assert_pandoc_available`),
/// so this stays advisory rather than promoted to a hard failure: most
/// `cargo xtask dev-setup` runs are not working on that leg, and a hard
/// failure here would block unrelated setup steps (cargo-nextest,
/// wasm-bindgen-cli, ...) for every contributor whose local pandoc happens
/// to be between 3.6 and that floor.
fn check_pandoc() {
    let output = Command::new("pandoc").arg("--version").output();

    let Ok(output) = output else {
        println!(
            "\n  Warning: pandoc not found. Four pampa comparison tests will fail.\n  \
             Install from https://pandoc.org/installing.html"
        );
        return;
    };

    let version_str = String::from_utf8_lossy(&output.stdout);
    let is_good = pandoc_version_at_least(&version_str, 3, 6);
    let first_line = version_str.lines().next().unwrap_or("unknown version");

    if is_good {
        println!("\n  pandoc — suitable version detected");
    } else {
        println!(
            "\n  Warning: {first_line} detected — pampa comparison tests require 3.6+.\n  \
             Four tests will fail. Update from https://pandoc.org/installing.html"
        );
    }

    let (hybrid_major, hybrid_minor) = PANDOC_HYBRID_MIN_VERSION;
    if !pandoc_version_at_least(&version_str, hybrid_major, hybrid_minor) {
        println!(
            "\n  Note: {first_line} detected — the Pandoc-hybrid docx/pptx render leg \
             requires {hybrid_major}.{hybrid_minor}+.\n  \
             Only relevant if you're working on that leg; its own tests will panic naming \
             this floor. Update from https://pandoc.org/installing.html"
        );
    }
}

/// Parse the first line of `pandoc --version` output into `(major, minor)`.
/// Expects format like "pandoc 3.6.1" or "pandoc 3.6". Malformed or empty
/// input parses as `(0, 0)`.
///
/// Duplicated (byte-for-byte identical behavior, pinned by
/// [`PANDOC_VERSION_PARSE_CASES`]) in
/// `crates/pampa/tests/integration/test.rs` — xtask is bin-only, so pampa's
/// test binary can't import this directly without pulling xtask's deps into
/// the test build. See bd-i9i5ad2t.
pub(crate) fn parse_pandoc_version(version_output: &str) -> (u32, u32) {
    let first_line = version_output.lines().next().unwrap_or("");
    let version_part = first_line.strip_prefix("pandoc ").unwrap_or(first_line);
    let mut parts = version_part.split('.');
    let major: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor)
}

/// Check if a parsed pandoc `--version` output is at least `major.minor`.
pub(crate) fn pandoc_version_at_least(
    version_output: &str,
    min_major: u32,
    min_minor: u32,
) -> bool {
    parse_pandoc_version(version_output) >= (min_major, min_minor)
}

/// Shared parse test vectors, duplicated identically in
/// `crates/pampa/tests/integration/test.rs`. Keep both copies in lockstep.
#[cfg(test)]
const PANDOC_VERSION_PARSE_CASES: &[(&str, (u32, u32))] = &[
    ("pandoc 3.6\n...", (3, 6)),
    ("pandoc 3.6.1\n...", (3, 6)),
    ("pandoc 3.9\n...", (3, 9)),
    ("pandoc 3.10\n...", (3, 10)),
    ("pandoc 4.0\n...", (4, 0)),
    ("pandoc 3.1.3\n...", (3, 1)),
    ("pandoc 2.19\n...", (2, 19)),
    ("garbage\n...", (0, 0)),
    ("", (0, 0)),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(package: &str) -> &'static Tool {
        TOOLS.iter().find(|t| t.package == package).unwrap()
    }

    #[test]
    fn wasm_bindgen_cli_is_installed_without_locked() {
        // `--locked` pins the CLI's own dependencies from its published
        // Cargo.lock; with walrus 0.24.4 the externref transform emits wasm
        // that `wasm-opt -Oz` rejects ("call param types must match ...
        // __wbindgen_object_drop_ref"). CI installs unlocked and gets 0.24.5.
        let args = cargo_install_args(tool("wasm-bindgen-cli"));
        assert!(!args.contains(&"--locked"), "{args:?}");
        assert_eq!(args[..3], ["install", "--version", "0.2.114"]);
    }

    #[test]
    fn other_tools_are_installed_locked() {
        let args = cargo_install_args(tool("cargo-nextest"));
        assert_eq!(args, ["install", "--locked", "cargo-nextest"]);
    }

    #[test]
    fn test_parse_pandoc_version_cases() {
        for (input, expected) in PANDOC_VERSION_PARSE_CASES {
            assert_eq!(parse_pandoc_version(input), *expected, "parsing {input:?}");
        }
    }

    #[test]
    fn test_pandoc_version_at_least() {
        assert!(pandoc_version_at_least("pandoc 3.6\n...", 3, 6));
        assert!(pandoc_version_at_least("pandoc 3.6.1\n...", 3, 6));
        assert!(pandoc_version_at_least("pandoc 3.9\n...", 3, 6));
        assert!(pandoc_version_at_least("pandoc 4.0\n...", 3, 6));
        assert!(!pandoc_version_at_least("pandoc 3.1.3\n...", 3, 6));
        assert!(!pandoc_version_at_least("pandoc 3.5.9\n...", 3, 6));
        assert!(!pandoc_version_at_least("pandoc 2.19\n...", 3, 6));
        assert!(!pandoc_version_at_least("", 3, 6));
    }
}
