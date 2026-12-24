//! The recording-set manifest, `recordings/corpus-manifest.json`, and the
//! `corpus_id` that names the set (QPR plan 4b).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const MANIFEST_NAME: &str = "corpus-manifest.json";

/// One recording of the corpus. The fields are declared alphabetically so
/// that the compact serialization is canonical.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Row {
    /// `q2-reachable` or `synthetic`.
    pub class: String,
    pub fixture: String,
    pub format: String,
    pub recording: String,
    pub share_tree: String,
}

/// SHA-256 (hex) of the compact JSON of the rows, sorted by recording.
pub fn corpus_id(rows: &[Row]) -> String {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| a.recording.cmp(&b.recording));
    let bytes = serde_json::to_vec(&sorted).expect("rows serialize");
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn read(set_root: &Path) -> Result<Vec<Row>> {
    let path = set_root.join(MANIFEST_NAME);
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&bytes).context("corpus manifest")
}

/// Writes the rows sorted by recording.
pub fn write(set_root: &Path, rows: &[Row]) -> Result<()> {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| a.recording.cmp(&b.recording));
    std::fs::write(
        set_root.join(MANIFEST_NAME),
        serde_json::to_string_pretty(&sorted)? + "\n",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(recording: &str) -> Row {
        Row {
            class: "q2-reachable".into(),
            fixture: "f".into(),
            format: "docx".into(),
            recording: recording.into(),
            share_tree: "0".into(),
        }
    }

    #[test]
    fn corpus_id_ignores_row_order_and_sees_content() {
        let a = vec![row("a"), row("b")];
        let b = vec![row("b"), row("a")];
        assert_eq!(corpus_id(&a), corpus_id(&b));
        assert_ne!(corpus_id(&a), corpus_id(&a[..1]));
    }
}
