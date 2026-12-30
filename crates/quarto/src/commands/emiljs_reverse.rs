//! `q2 call emiljs-reverse` — hidden helper for debugging the reverse pass
//! of `format: emiljs`.
//!
//! Given a document, the deck Quarto wrote from it with `keep-emiljs: true`
//! (`deck-emiljs.md` and `deck-emiljs.map.json`), and an edited copy of that
//! deck, prints the document as the edit changes it (see
//! [`quarto_core::emiljs::reverse`]). Quarto Hub does the same in the
//! browser; this is the way to try an edit by hand.

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use quarto_core::emiljs::reverse::{apply_edits, reverse};
use quarto_core::emiljs::sidecar::Sidecar;

pub struct EmiljsReverseArgs {
    /// The document.
    pub qmd: PathBuf,
    /// The deck as rendered (`deck-emiljs.md`).
    pub old: PathBuf,
    /// The deck after the edit.
    pub new: PathBuf,
    /// The sidecar. Defaults to the deck's name with `.map.json`.
    pub map: Option<PathBuf>,
    /// Print the edits as JSON instead of the changed document.
    pub edits: bool,
}

pub fn execute(args: EmiljsReverseArgs) -> Result<()> {
    let read = |path: &PathBuf| {
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
    };
    let map = args
        .map
        .clone()
        .unwrap_or_else(|| args.old.with_extension("map.json"));
    let qmd = read(&args.qmd)?;
    let old = read(&args.old)?;
    let new = read(&args.new)?;
    let sidecar =
        Sidecar::from_json(&read(&map)?).map_err(|e| anyhow::anyhow!("{}: {e}", map.display()))?;
    let edits = match reverse(&qmd, &sidecar, &old, &new) {
        Ok(edits) => edits,
        Err(rejection) => bail!("{rejection}"),
    };
    let mut stdout = std::io::stdout();
    if args.edits {
        let json: Vec<serde_json::Value> = edits
            .iter()
            .map(|e| serde_json::json!({ "start": e.start, "end": e.end, "text": e.text }))
            .collect();
        writeln!(stdout, "{}", serde_json::to_string_pretty(&json)?)?;
    } else {
        stdout.write_all(apply_edits(&qmd, &edits).as_bytes())?;
    }
    Ok(())
}
