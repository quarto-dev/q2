/*
 * emiljs/build.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! Runs emil.js's build in a Node subprocess.
//!
//! emil.js ships its build as one ES module, `emiljs-build.mjs`, vendored in
//! `resources/emiljs/` and compiled into the binary. A render writes it to a
//! per-version folder in the system temp directory (once; later renders find
//! it there) and runs a small driver, piped to `node -`, that imports it and
//! calls `buildDeck`. The driver answers with one line of JSON on stdout.
//!
//! `QUARTO_EMILJS_BUILD` names another `emiljs-build.mjs` to use instead, for
//! developing against a local emil.js checkout (Quarto 1 has the same
//! override).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

/// Environment variable naming an `emiljs-build.mjs` to use in place of the
/// vendored one.
pub const BUILD_OVERRIDE_ENV: &str = "QUARTO_EMILJS_BUILD";

/// Environment variable that carries the job to the driver, as JSON.
const JOB_ENV: &str = "QUARTO_EMILJS_JOB";

/// The driver. It never throws: every outcome is one JSON line on stdout.
const DRIVER: &str = r#"
import { pathToFileURL } from 'node:url';
const job = JSON.parse(process.env.QUARTO_EMILJS_JOB);
const warnings = [];
let result;
try {
  const emiljs = await import(pathToFileURL(job.bundle).href);
  emiljs.buildDeck({
    input: job.input,
    outFile: job.outFile,
    assets: job.embed ? 'inline' : 'external',
    assetInlineLimit: job.embed ? Number.MAX_SAFE_INTEGER : undefined,
    theme: job.theme ?? undefined,
    onWarning: (w) => warnings.push(String(w && w.message ? w.message : w)),
  });
  result = { ok: true, version: String(emiljs.VERSION ?? ''), warnings };
} catch (e) {
  result = { ok: false, message: e instanceof Error ? e.message : String(e), warnings };
}
process.stdout.write(JSON.stringify(result) + '\n');
"#;

/// A built deck.
#[derive(Debug)]
pub struct BuiltDeck {
    /// The deck: one self-contained HTML document.
    pub html: String,
    /// Warnings emil.js reported while building.
    pub warnings: Vec<String>,
}

/// Why a deck could not be built.
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// No usable Node.js.
    #[error("{0}")]
    Node(#[from] quarto_node_discovery::NodeError),
    /// emil.js rejected the deck. `message` is emil.js's own.
    #[error("{message}")]
    Rejected {
        message: String,
        warnings: Vec<String>,
    },
    /// The subprocess could not be run, or did not answer.
    #[error("{0}")]
    Failed(String),
}

#[derive(Deserialize)]
struct DriverAnswer {
    ok: bool,
    #[serde(default)]
    message: String,
    #[serde(default)]
    warnings: Vec<String>,
}

/// Build `markdown`, a deck in emil.js's dialect, into HTML.
///
/// Local assets (images) stay references: emil.js resolves them against the
/// deck's own location in the browser, so the HTML can be built anywhere and
/// written beside the document afterwards.
///
/// `themes` replaces the deck's `theme:` for the build (emil.js's `theme`
/// option). It carries local theme files as absolute paths, since the build
/// runs in a temporary folder.
///
/// `embed_from`, when set, is the document's directory: the deck's local
/// assets are read from there and inlined, however large
/// (`embed-resources: true`). emil.js resolves assets against its input
/// file's folder, so the intermediate is written there under a temporary
/// name for the length of the build.
pub fn build_deck(
    markdown: &str,
    themes: Option<&[String]>,
    embed_from: Option<&Path>,
) -> Result<BuiltDeck, BuildError> {
    let node = quarto_node_discovery::find_node(
        &quarto_node_discovery::Discovery::from_env(),
        "`format: emiljs`",
    )?;
    let bundle = bundle_path()?;

    let work = tempfile::Builder::new()
        .prefix("quarto-emiljs-")
        .tempdir()
        .map_err(|e| BuildError::Failed(format!("could not create a temporary folder: {e}")))?;
    // Removed when dropped. emil.js reads local assets from the folder of
    // its input file, so for `embed_from` the input goes there under a
    // temporary name; the output never does.
    let embedded_input = match embed_from {
        Some(dir) => Some(
            tempfile::Builder::new()
                .prefix(".quarto-emiljs-")
                .suffix(".md")
                .tempfile_in(dir)
                .map_err(|e| {
                    BuildError::Failed(format!("could not write to {}: {e}", dir.display()))
                })?,
        ),
        None => None,
    };
    let input = match &embedded_input {
        Some(file) => file.path().to_path_buf(),
        None => work.path().join("deck.md"),
    };
    let out_file = work.path().join("deck.html");
    std::fs::write(&input, markdown)
        .map_err(|e| BuildError::Failed(format!("could not write {}: {e}", input.display())))?;

    let job = serde_json::json!({
        "bundle": bundle,
        "input": input,
        "outFile": out_file,
        "theme": themes,
        "embed": embed_from.is_some(),
    })
    .to_string();

    let mut child = Command::new(&node.path)
        .args(["--input-type=module", "-"])
        .current_dir(work.path())
        .env(JOB_ENV, job)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            BuildError::Failed(format!(
                "could not run Node at {}: {e}",
                node.path.display()
            ))
        })?;
    // Node reads the whole script before running it. A write error means it
    // exited early; its status and stderr, read below, say why.
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let _ = stdin.write_all(DRIVER.as_bytes());
    drop(stdin);
    let output = child
        .wait_with_output()
        .map_err(|e| BuildError::Failed(format!("could not wait for Node: {e}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let answer = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<DriverAnswer>(line).ok());
    let Some(answer) = answer else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BuildError::Failed(format!(
            "Node exited with {} and no result.\n{}",
            output.status,
            stderr.trim_end()
        )));
    };
    if !answer.ok {
        return Err(BuildError::Rejected {
            message: answer.message,
            warnings: answer.warnings,
        });
    }
    let html = std::fs::read_to_string(&out_file)
        .map_err(|e| BuildError::Failed(format!("emil.js wrote no deck: {e}")))?;
    Ok(BuiltDeck {
        html,
        warnings: answer.warnings,
    })
}

/// Where `emiljs-build.mjs` is on disk: the override, or the vendored bundle,
/// written out on first use.
fn bundle_path() -> Result<PathBuf, BuildError> {
    if let Some(path) = std::env::var_os(BUILD_OVERRIDE_ENV).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err(BuildError::Failed(format!(
                "{BUILD_OVERRIDE_ENV} points at {}, which is not a file",
                path.display()
            )));
        }
        return Ok(path);
    }
    let dir =
        std::env::temp_dir().join(format!("quarto-emiljs-build-{}", &bundle_checksum()[..16]));
    extract_bundle(&dir)
}

/// The checksum recorded beside the vendored bundle.
fn bundle_checksum() -> &'static str {
    quarto_resources::EMILJS_EMILJS_BUILD_MJS_SHA256
        .split_whitespace()
        .next()
        .unwrap_or("")
}

/// Write the vendored bundle into `dir` unless it is already there. The file
/// is written under another name and renamed, so a concurrent render never
/// imports half of it.
fn extract_bundle(dir: &Path) -> Result<PathBuf, BuildError> {
    let bundle = quarto_resources::EMILJS_EMILJS_BUILD_MJS;
    let target = dir.join("emiljs-build.mjs");
    if std::fs::metadata(&target).is_ok_and(|m| m.len() == bundle.len() as u64) {
        return Ok(target);
    }
    let fail = |what: &str, e: std::io::Error| {
        BuildError::Failed(format!("could not {what} {}: {e}", dir.display()))
    };
    std::fs::create_dir_all(dir).map_err(|e| fail("create", e))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir).map_err(|e| fail("write to", e))?;
    staged
        .write_all(bundle.as_bytes())
        .map_err(|e| fail("write to", e))?;
    staged
        .persist(&target)
        .map_err(|e| fail("write to", e.error))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// The guard named in `resources/vendored.toml`: a bundle edited or
    /// replaced without its checksum fails here.
    #[test]
    fn vendored_bundle_matches_its_checksum() {
        let digest = Sha256::digest(quarto_resources::EMILJS_EMILJS_BUILD_MJS.as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, bundle_checksum());
    }

    #[test]
    fn vendored_version_is_recorded() {
        assert_eq!(quarto_resources::EMILJS_VERSION.trim(), "0.1.0");
    }

    #[test]
    fn extract_writes_once_and_reuses() {
        let dir = tempfile::tempdir().unwrap();
        let first = extract_bundle(dir.path()).unwrap();
        let written = std::fs::metadata(&first).unwrap().modified().unwrap();
        let second = extract_bundle(dir.path()).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            std::fs::metadata(&second).unwrap().modified().unwrap(),
            written
        );
        // Only the bundle is left behind: the staging file was renamed.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
