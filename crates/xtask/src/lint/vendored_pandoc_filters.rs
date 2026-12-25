//! Lint rule: the `quarto-pandoc-resources` subtree is unedited and q2's
//! filter-host directory is inventoried.
//!
//! The pins file records a hash of the subtree; a hand edit changes it, with no
//! git needed to tell. The subtree changes only through
//! `cargo xtask pull-pandoc-resources`. The files q2 adds to the share tree
//! live in the filter-host directory, and each is described in the pins file's
//! `[filter-host]` table.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use super::Violation;
use crate::pull_pandoc_resources::{PINS_REL, PREFIX, tree_hash};

/// The name of this lint rule.
const RULE_NAME: &str = "vendored-pandoc-filters";

/// q2's own share-tree files, relative to the workspace root.
const HOST_REL: &str = "crates/quarto-core/filter-host";

#[derive(Deserialize)]
struct Pins {
    subtree: Subtree,
    #[serde(rename = "filter-host", default)]
    filter_host: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Subtree {
    sha256: String,
}

/// Run the check against the tree at `workspace_root`.
pub fn check(workspace_root: &Path) -> Result<Vec<Violation>> {
    let pins_path = workspace_root.join(PINS_REL);
    let violation = |file: PathBuf, message: String| Violation {
        file,
        line: 1,
        column: 1,
        rule: RULE_NAME,
        message,
        suggestion: None,
    };

    let pins: Pins = match std::fs::read_to_string(&pins_path)
        .map_err(anyhow::Error::from)
        .and_then(|text| toml::from_str(&text).map_err(Into::into))
    {
        Ok(pins) => pins,
        Err(e) => {
            return Ok(vec![violation(
                pins_path,
                format!("cannot read {PINS_REL}: {e}"),
            )]);
        }
    };

    let mut violations = Vec::new();
    let prefix = workspace_root.join(PREFIX);
    if !prefix.is_dir() {
        violations.push(violation(prefix, format!("{PREFIX} is missing")));
    } else {
        let hash = tree_hash(&prefix)?;
        if hash != pins.subtree.sha256 {
            violations.push(violation(
                pins_path.clone(),
                format!(
                    "{PREFIX} was edited by hand (hash {hash}, manifest {}); never edit the \
                     subtree; run cargo xtask pull-pandoc-resources pull, or git checkout the \
                     prefix",
                    pins.subtree.sha256
                ),
            ));
        }
    }

    let host = workspace_root.join(HOST_REL);
    let mut present = BTreeSet::new();
    if host.is_dir() {
        for entry in walkdir::WalkDir::new(&host) {
            let entry = entry.with_context(|| format!("walking {}", host.display()))?;
            if entry.file_type().is_file() {
                let rel = entry.path().strip_prefix(&host)?.to_string_lossy();
                present.insert(rel.replace('\\', "/"));
            }
        }
    }
    for rel in &present {
        if !pins.filter_host.contains_key(rel) {
            violations.push(violation(
                host.join(rel),
                format!("{HOST_REL}/{rel} is not listed in the [filter-host] table of {PINS_REL}"),
            ));
        }
    }
    for rel in pins.filter_host.keys() {
        if !present.contains(rel) {
            violations.push(violation(
                pins_path.clone(),
                format!("[filter-host] lists {rel}, which is not in {HOST_REL}"),
            ));
        }
    }
    Ok(violations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// A tree with a subtree, one filter-host file and a matching pins file.
    fn tree() -> TempDir {
        let dir = TempDir::new().unwrap();
        write(
            dir.path(),
            &format!("{PREFIX}/filters/main.lua"),
            "return 1\n",
        );
        write(
            dir.path(),
            &format!("{HOST_REL}/filters/shim.lua"),
            "return 2\n",
        );
        let hash = tree_hash(&dir.path().join(PREFIX)).unwrap();
        write(
            dir.path(),
            PINS_REL,
            &format!(
                "[subtree]\ncommit = \"abc\"\nsha256 = \"{hash}\"\n\n\
                 [filter-host]\n\"filters/shim.lua\" = \"the shim\"\n"
            ),
        );
        dir
    }

    fn messages(dir: &TempDir) -> Vec<String> {
        check(dir.path())
            .unwrap()
            .into_iter()
            .map(|v| {
                assert_eq!(v.rule, RULE_NAME);
                v.message
            })
            .collect()
    }

    #[test]
    fn a_matching_tree_is_clean() {
        assert_eq!(messages(&tree()), Vec::<String>::new());
    }

    #[test]
    fn a_missing_pins_file_is_flagged() {
        let dir = tree();
        std::fs::remove_file(dir.path().join(PINS_REL)).unwrap();
        let found = messages(&dir);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("cannot read"), "{found:?}");
    }

    #[test]
    fn a_hand_edit_of_the_subtree_is_flagged() {
        let dir = tree();
        write(
            dir.path(),
            &format!("{PREFIX}/filters/main.lua"),
            "edited\n",
        );
        let found = messages(&dir);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("resources/pandoc-resources was edited by hand (hash "),
            "{found:?}"
        );
        assert!(
            found[0].ends_with(
                "never edit the subtree; run cargo xtask pull-pandoc-resources pull, or git \
                 checkout the prefix"
            ),
            "{found:?}"
        );
    }

    #[test]
    fn an_unlisted_host_file_and_a_listed_missing_one_are_flagged() {
        let dir = tree();
        write(dir.path(), &format!("{HOST_REL}/filters/new.lua"), "\n");
        std::fs::remove_file(dir.path().join(HOST_REL).join("filters/shim.lua")).unwrap();
        let found = messages(&dir);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found.iter().any(|m| m.contains("filters/new.lua")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|m| m.contains("filters/shim.lua")),
            "{found:?}"
        );
    }

    #[test]
    fn the_real_tree_is_clean() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let found = check(root).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }
}
