//! The share tree as data: the entries native `extract_share_tree` writes
//! and the version that identifies them.

use std::collections::HashSet;
use std::sync::OnceLock;

use include_dir::{Dir, DirEntry};
use sha2::{Digest, Sha256};

use crate::pandoc_filters::{DATADIR_DIR, FILTER_HOST_DIR, FILTERS_DIR, FORMATS_DOCX_DIR};

/// One file of the share tree, `rel_path` relative to the tree root
/// (`filters/...`, `pandoc/datadir/...`, `formats/docx/...`).
pub struct ShareEntry {
    pub rel_path: String,
    pub bytes: &'static [u8],
}

fn collect(dir: &'static Dir<'static>, prefix: &str, out: &mut Vec<ShareEntry>) {
    for entry in dir.entries() {
        match entry {
            DirEntry::Dir(d) => collect(d, prefix, out),
            DirEntry::File(f) => out.push(ShareEntry {
                rel_path: format!("{prefix}/{}", f.path().to_string_lossy().replace('\\', "/")),
                bytes: f.contents(),
            }),
        }
    }
}

/// Every share-tree file, sorted by path (`include_dir` entry order is not a
/// contract). The sources are the resources repo's filters and datadir, q2's
/// docx formats and q2's filter-host directory, which join at `filters/`. Their
/// paths are disjoint, ignoring case; should two collide, the first source
/// wins.
pub fn share_tree_entries() -> &'static [ShareEntry] {
    static ENTRIES: OnceLock<Vec<ShareEntry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut entries = Vec::new();
        collect(FILTERS_DIR, "filters", &mut entries);
        collect(DATADIR_DIR, "pandoc/datadir", &mut entries);
        collect(FORMATS_DOCX_DIR, "formats/docx", &mut entries);
        collect(FILTER_HOST_DIR, "filters", &mut entries);
        let collected = entries.len();
        let mut seen = HashSet::new();
        entries.retain(|e| seen.insert(e.rel_path.to_lowercase()));
        debug_assert_eq!(collected, entries.len(), "share-tree paths collide");
        entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        entries
    })
}

/// The entry without which q2's Lua would silently run Quarto 1's list.
pub const HOST_PROFILE_ENTRY: &str = "filters/modules/quarto-host-profile.lua";

/// Fails when `entries` lacks q2's host profile. An absent profile is not an
/// error to the filters, which then run without the shim's handling and
/// change the output, so q2 checks for itself.
pub fn assert_host_profile_present(
    entries: &[ShareEntry],
) -> Result<(), Box<quarto_error_reporting::DiagnosticMessage>> {
    if entries.iter().any(|e| e.rel_path == HOST_PROFILE_ENTRY) {
        return Ok(());
    }
    Err(Box::new(
        quarto_error_reporting::DiagnosticMessageBuilder::error("Internal error")
            .with_code("Q-0-1")
            .problem(format!(
                "embedded filter tree lacks {HOST_PROFILE_ENTRY}; rebuild the embeds (cargo \
                 xtask build-all) or re-pull the subtree (cargo xtask pull-pandoc-resources \
                 pull --from <clone> --ref <tag-or-sha>)"
            ))
            .build(),
    ))
}

/// Total bytes of the share tree (counted against the mount size limit).
pub fn share_tree_total_bytes() -> u64 {
    share_tree_entries()
        .iter()
        .map(|e| e.bytes.len() as u64)
        .sum()
}

/// SHA-256 (hex) over the sorted `(path, bytes)` entries of the share tree.
pub fn share_tree_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let mut hasher = Sha256::new();
        for entry in share_tree_entries() {
            hasher.update((entry.rel_path.len() as u64).to_le_bytes());
            hasher.update(entry.rel_path.as_bytes());
            hasher.update((entry.bytes.len() as u64).to_le_bytes());
            hasher.update(entry.bytes);
        }
        hex::encode(hasher.finalize())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_host_paths_collide_with_no_repo_path() {
        let mut host = Vec::new();
        collect(FILTER_HOST_DIR, "filters", &mut host);
        let mut repo = Vec::new();
        collect(FILTERS_DIR, "filters", &mut repo);
        collect(DATADIR_DIR, "pandoc/datadir", &mut repo);
        collect(FORMATS_DOCX_DIR, "formats/docx", &mut repo);
        let repo: HashSet<String> = repo.iter().map(|e| e.rel_path.to_lowercase()).collect();
        for entry in &host {
            assert!(
                !repo.contains(&entry.rel_path.to_lowercase()),
                "{} is in both filter-host and the resources repo",
                entry.rel_path
            );
        }
    }

    #[test]
    fn nothing_outside_filters_and_no_ledger_is_in_the_tree() {
        for entry in share_tree_entries() {
            assert!(!entry.rel_path.ends_with(".jsonl"), "{}", entry.rel_path);
        }
        let mut host = Vec::new();
        collect(FILTER_HOST_DIR, "filters", &mut host);
        assert!(host.iter().all(|e| e.rel_path.starts_with("filters/")));
        assert!(host.iter().any(|e| e.rel_path == HOST_PROFILE_ENTRY));
    }

    #[test]
    fn entries_are_sorted_unique_and_cover_the_three_trees() {
        let entries = share_tree_entries();
        assert!(entries.windows(2).all(|w| w[0].rel_path < w[1].rel_path));
        for prefix in [
            "filters/main.lua",
            "pandoc/datadir/",
            "formats/docx/",
            HOST_PROFILE_ENTRY,
        ] {
            assert!(
                entries.iter().any(|e| e.rel_path.starts_with(prefix)),
                "no entry under {prefix}"
            );
        }
        assert_eq!(share_tree_version().len(), 64);
    }
}
