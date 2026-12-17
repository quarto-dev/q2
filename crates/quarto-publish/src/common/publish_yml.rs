//! `_publish.yml` reader and writer (Q1-compatible).
//!
//! Q1 schema:
//!
//! ```yaml
//! - source: project
//!   connect:
//!     - id: 0f6c6b9e-1d2a-4c3b-9f00-123456789abc
//!       url: https://connect.example.com/content/0f6c6b9e-.../
//! - source: index.qmd
//!   gh-pages:
//!     - id: gh-pages
//!       url: https://example.com/
//! ```
//!
//! The file lives in the project root (for a project publish) or
//! next to the document (for a single-document publish). Each
//! top-level array item is keyed by `source` and has one list of
//! records per provider. `source` is the literal string `project` for
//! a directory-shaped source, and the file's basename for a
//! document — this is exactly Q1's `resolveDeploymentSource`
//! (`quarto-cli/src/publish/config.ts`), so `_publish.yml` files
//! written by Q1 and q2 are interchangeable.
//!
//! The writer round-trips the file through an untyped YAML value, so
//! entries for other sources and other providers — and unknown
//! fields inside records — survive unchanged. Comments and the
//! original indentation are not preserved (Q1 re-serializes too).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_yaml::{Mapping, Value};

use crate::common::errors::unable_to_publish;
use crate::types::{PublishError, PublishRecord};

const FILE_NAMES: &[&str] = &["_publish.yml", "_publish.yaml"];

/// File name used when no `_publish.yml`/`_publish.yaml` exists yet.
const DEFAULT_FILE_NAME: &str = "_publish.yml";

/// `source:` value for directory-shaped (project) sources (Q1 parity).
pub const PROJECT_SOURCE: &str = "project";

/// Aggregated publish history for one source.
#[derive(Debug, Clone, Default)]
pub struct PublishDeployments {
    /// Directory the file was found in (or would-be found in).
    pub dir: PathBuf,
    /// `source:` key the records belong to (`project` or a basename).
    pub source: String,
    /// Provider record key → list of historical publish records.
    pub records: HashMap<String, Vec<PublishRecord>>,
}

/// Locate `_publish.yml` (or `_publish.yaml`) next to `source`.
///
/// `source` can be a directory (we look in it directly) or a file
/// (we look in its parent). Returns `None` if no such file exists.
pub fn locate_publish_yml(source: &Path) -> Option<PathBuf> {
    let (dir, _) = resolve_deployment_source(source);
    FILE_NAMES
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.exists())
}

/// Read all publish deployments for `source` from the matching
/// `_publish.yml`. Returns an empty `PublishDeployments` (with
/// resolved `dir` and `source`) when no file or no entry exists.
pub fn read_publish_deployments(source: &Path) -> Result<PublishDeployments, PublishError> {
    let (dir, source_key) = resolve_deployment_source(source);
    let file = match locate_publish_yml(source) {
        Some(p) => p,
        None => {
            return Ok(PublishDeployments {
                dir,
                source: source_key,
                records: HashMap::new(),
            });
        }
    };

    let bytes = std::fs::read(&file).map_err(|e| {
        unable_to_publish("publish", format!("could not read {}: {e}", file.display()))
    })?;
    let raw: Vec<RawSourceEntry> = serde_yaml::from_slice(&bytes).map_err(|e| {
        unable_to_publish(
            "publish",
            format!(
                "{} is not a valid _publish.yml (expected an array of mappings): {e}",
                file.display()
            ),
        )
    })?;

    let mut records: HashMap<String, Vec<PublishRecord>> = HashMap::new();
    if let Some(entry) = raw.into_iter().find(|e| e.source == source_key) {
        for (provider, recs) in entry.providers {
            records.insert(provider, recs);
        }
    }

    Ok(PublishDeployments {
        dir,
        source: source_key,
        records,
    })
}

/// Record a publish of `source` to `provider_key` in `_publish.yml`.
///
/// Q1's `writePublishDeployment`: within the entry for `source`, a
/// record with the same `id` is replaced in place, otherwise the
/// record is appended; a missing entry (or file) is created. A
/// `code: false` field is omitted, as in Q1. Returns the path
/// written.
pub fn write_publish_deployment(
    source: &Path,
    provider_key: &str,
    record: &PublishRecord,
) -> Result<PathBuf, PublishError> {
    let (dir, source_key) = resolve_deployment_source(source);
    let file = locate_publish_yml(source).unwrap_or_else(|| dir.join(DEFAULT_FILE_NAME));

    let mut entries: Vec<Value> = if file.exists() {
        let bytes = std::fs::read(&file).map_err(|e| {
            unable_to_publish("publish", format!("could not read {}: {e}", file.display()))
        })?;
        match serde_yaml::from_slice::<Value>(&bytes) {
            Ok(Value::Sequence(seq)) => seq,
            // An empty file parses as null: start fresh.
            Ok(Value::Null) => Vec::new(),
            Ok(_) | Err(_) => {
                return Err(unable_to_publish(
                    "publish",
                    format!(
                        "{} is not a valid _publish.yml (expected an array of mappings); \
                         not recording this publish",
                        file.display()
                    ),
                ));
            }
        }
    } else {
        Vec::new()
    };

    let record_value = record_to_yaml(record)?;
    let source_key_value = Value::String(source_key.clone());
    let provider_key_value = Value::String(provider_key.to_string());

    let entry = entries.iter_mut().find_map(|e| match e {
        Value::Mapping(m) if m.get("source") == Some(&source_key_value) => Some(m),
        _ => None,
    });
    match entry {
        Some(entry) => match entry.get_mut(&provider_key_value) {
            Some(Value::Sequence(recs)) => {
                let same_id = recs
                    .iter()
                    .position(|r| r.get("id").and_then(Value::as_str) == Some(record.id.as_str()));
                match same_id {
                    Some(i) => recs[i] = record_value,
                    None => recs.push(record_value),
                }
            }
            _ => {
                entry.insert(provider_key_value, Value::Sequence(vec![record_value]));
            }
        },
        None => {
            let mut m = Mapping::new();
            m.insert(Value::String("source".into()), source_key_value);
            m.insert(provider_key_value, Value::Sequence(vec![record_value]));
            entries.push(Value::Mapping(m));
        }
    }

    let text = serde_yaml::to_string(&Value::Sequence(entries))
        .map_err(|e| PublishError::Other(anyhow::anyhow!("serializing _publish.yml: {e}")))?;
    std::fs::write(&file, text).map_err(|e| {
        unable_to_publish(
            "publish",
            format!("could not write {}: {e}", file.display()),
        )
    })?;
    Ok(file)
}

fn record_to_yaml(record: &PublishRecord) -> Result<Value, PublishError> {
    let mut record = record.clone();
    if record.code == Some(false) {
        record.code = None;
    }
    serde_yaml::to_value(&record)
        .map_err(|e| PublishError::Other(anyhow::anyhow!("serializing publish record: {e}")))
}

/// Split `source` into `(dir, source_key)`: a directory maps to
/// itself and the key `project`; a file maps to its parent and its
/// basename (Q1's `resolveDeploymentSource`).
fn resolve_deployment_source(source: &Path) -> (PathBuf, String) {
    if source.is_dir() {
        (source.to_path_buf(), PROJECT_SOURCE.to_string())
    } else {
        let dir = source.parent().unwrap_or(Path::new(".")).to_path_buf();
        let name = source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        (dir, name)
    }
}

/// Internal: one entry under the top-level array.
#[derive(Debug, Deserialize)]
struct RawSourceEntry {
    source: String,
    /// Everything else is provider-keyed: `gh-pages: [...]`,
    /// `connect: [...]`, etc. Captured via `flatten` into a free
    /// map so unknown providers are read without erroring.
    #[serde(flatten)]
    providers: HashMap<String, Vec<PublishRecord>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(dir: &Path, name: &str, contents: &str) {
        fs::write(dir.join(name), contents).unwrap();
    }

    // ── locate_publish_yml ──────────────────────────────────────

    #[test]
    fn locate_finds_publish_yml_in_directory() {
        let temp = TempDir::new().unwrap();
        write(temp.path(), "_publish.yml", "[]\n");
        assert_eq!(
            locate_publish_yml(temp.path()).unwrap(),
            temp.path().join("_publish.yml")
        );
    }

    #[test]
    fn locate_finds_publish_yaml_extension() {
        let temp = TempDir::new().unwrap();
        write(temp.path(), "_publish.yaml", "[]\n");
        assert_eq!(
            locate_publish_yml(temp.path()).unwrap(),
            temp.path().join("_publish.yaml")
        );
    }

    #[test]
    fn locate_returns_none_when_absent() {
        let temp = TempDir::new().unwrap();
        assert!(locate_publish_yml(temp.path()).is_none());
    }

    #[test]
    fn locate_uses_file_parent_when_source_is_a_file() {
        let temp = TempDir::new().unwrap();
        write(temp.path(), "_publish.yml", "[]\n");
        let qmd = temp.path().join("index.qmd");
        write(temp.path(), "index.qmd", "# hi");
        assert_eq!(
            locate_publish_yml(&qmd).unwrap(),
            temp.path().join("_publish.yml")
        );
    }

    // ── read_publish_deployments ────────────────────────────────

    #[test]
    fn read_returns_empty_records_when_file_absent() {
        let temp = TempDir::new().unwrap();
        let qmd = temp.path().join("index.qmd");
        fs::write(&qmd, "# hi").unwrap();
        let d = read_publish_deployments(&qmd).unwrap();
        assert_eq!(d.source, "index.qmd");
        assert!(d.records.is_empty());
    }

    #[test]
    fn read_parses_q1_shape_with_gh_pages_and_netlify() {
        let temp = TempDir::new().unwrap();
        let yml = "- source: index.qmd
  gh-pages:
    - id: gh-pages
      url: https://example.com/
  netlify:
    - id: 01234567-89ab-cdef-0123-456789abcdef
      url: https://example.netlify.app
- source: other.qmd
  gh-pages:
    - id: gh-pages
      url: https://other.example.com/
";
        write(temp.path(), "_publish.yml", yml);
        let qmd = temp.path().join("index.qmd");
        fs::write(&qmd, "# hi").unwrap();
        let d = read_publish_deployments(&qmd).unwrap();
        assert_eq!(d.source, "index.qmd");
        assert_eq!(d.records.len(), 2);

        let gh = &d.records["gh-pages"];
        assert_eq!(gh.len(), 1);
        assert_eq!(gh[0].id, "gh-pages");
        assert_eq!(gh[0].url.as_deref(), Some("https://example.com/"));

        let nf = &d.records["netlify"];
        assert_eq!(nf.len(), 1);
        assert_eq!(nf[0].id, "01234567-89ab-cdef-0123-456789abcdef");
    }

    #[test]
    fn read_isolates_records_to_the_named_source() {
        let temp = TempDir::new().unwrap();
        let yml = "- source: index.qmd
  gh-pages:
    - id: gh-pages
      url: https://index.example.com/
- source: other.qmd
  gh-pages:
    - id: gh-pages
      url: https://other.example.com/
";
        write(temp.path(), "_publish.yml", yml);

        let other = temp.path().join("other.qmd");
        fs::write(&other, "# hi").unwrap();
        let d = read_publish_deployments(&other).unwrap();
        let gh = &d.records["gh-pages"];
        assert_eq!(gh[0].url.as_deref(), Some("https://other.example.com/"));
    }

    #[test]
    fn read_returns_empty_when_named_source_not_in_yml() {
        let temp = TempDir::new().unwrap();
        let yml = "- source: index.qmd
  gh-pages:
    - id: gh-pages
      url: https://example.com/
";
        write(temp.path(), "_publish.yml", yml);
        let other = temp.path().join("missing.qmd");
        fs::write(&other, "x").unwrap();
        let d = read_publish_deployments(&other).unwrap();
        assert!(d.records.is_empty());
    }

    #[test]
    fn read_errors_on_malformed_yaml() {
        let temp = TempDir::new().unwrap();
        // A mapping at top-level is not the array Q1 expects.
        write(temp.path(), "_publish.yml", "key: value\n");
        let qmd = temp.path().join("index.qmd");
        fs::write(&qmd, "x").unwrap();
        let err = read_publish_deployments(&qmd).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("not a valid _publish.yml"), "got: {msg}");
    }

    #[test]
    fn read_returns_unknown_providers_unchanged() {
        // Forward compatibility: if a future provider lands and a
        // user has its records, we should round-trip them as
        // structured PublishRecords without erroring.
        let temp = TempDir::new().unwrap();
        let yml = "- source: index.qmd
  some-future-provider:
    - id: abc-123
      url: https://example.com/
";
        write(temp.path(), "_publish.yml", yml);
        let qmd = temp.path().join("index.qmd");
        fs::write(&qmd, "x").unwrap();
        let d = read_publish_deployments(&qmd).unwrap();
        assert!(d.records.contains_key("some-future-provider"));
    }

    #[test]
    fn read_directory_source_uses_project_key() {
        // Q1 keys a directory-shaped source as `source: project`,
        // not by the directory's name.
        let temp = TempDir::new().unwrap();
        let project = temp.path().join("my-project");
        fs::create_dir(&project).unwrap();
        let yml = "- source: project
  connect:
    - id: 0f6c6b9e
      url: https://connect.example.com/content/0f6c6b9e/
- source: my-project
  gh-pages:
    - id: gh-pages
";
        write(&project, "_publish.yml", yml);
        let d = read_publish_deployments(&project).unwrap();
        assert_eq!(d.source, "project");
        assert_eq!(d.records.len(), 1);
        assert_eq!(d.records["connect"][0].id, "0f6c6b9e");
    }

    // ── write_publish_deployment ────────────────────────────────

    fn rec(id: &str, url: &str) -> PublishRecord {
        PublishRecord {
            id: id.to_string(),
            url: Some(url.to_string()),
            code: None,
        }
    }

    #[test]
    fn write_creates_file_for_project_source() {
        let temp = TempDir::new().unwrap();
        let path =
            write_publish_deployment(temp.path(), "connect", &rec("g1", "https://c/1/")).unwrap();
        assert_eq!(path, temp.path().join("_publish.yml"));
        let d = read_publish_deployments(temp.path()).unwrap();
        assert_eq!(d.records["connect"], vec![rec("g1", "https://c/1/")]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("source: project"), "got: {text}");
    }

    #[test]
    fn write_document_source_uses_basename_and_parent_dir() {
        let temp = TempDir::new().unwrap();
        let qmd = temp.path().join("report.qmd");
        fs::write(&qmd, "# hi").unwrap();
        write_publish_deployment(&qmd, "connect", &rec("g1", "https://c/1/")).unwrap();
        let text = fs::read_to_string(temp.path().join("_publish.yml")).unwrap();
        assert!(text.contains("source: report.qmd"), "got: {text}");
        let d = read_publish_deployments(&qmd).unwrap();
        assert_eq!(d.records["connect"][0].id, "g1");
    }

    #[test]
    fn write_replaces_record_with_same_id_and_appends_new_ids() {
        let temp = TempDir::new().unwrap();
        write_publish_deployment(temp.path(), "connect", &rec("g1", "https://old/")).unwrap();
        write_publish_deployment(temp.path(), "connect", &rec("g1", "https://new/")).unwrap();
        write_publish_deployment(temp.path(), "connect", &rec("g2", "https://two/")).unwrap();
        let d = read_publish_deployments(temp.path()).unwrap();
        assert_eq!(
            d.records["connect"],
            vec![rec("g1", "https://new/"), rec("g2", "https://two/")]
        );
    }

    #[test]
    fn write_preserves_other_sources_providers_and_unknown_fields() {
        let temp = TempDir::new().unwrap();
        let yml = "- source: project
  netlify:
    - id: n1
      url: https://n.example/
      extra-field: kept
- source: other.qmd
  gh-pages:
    - id: gh-pages
";
        write(temp.path(), "_publish.yml", yml);
        write_publish_deployment(temp.path(), "connect", &rec("g1", "https://c/1/")).unwrap();

        let text = fs::read_to_string(temp.path().join("_publish.yml")).unwrap();
        assert!(text.contains("extra-field: kept"), "got: {text}");
        let d = read_publish_deployments(temp.path()).unwrap();
        assert_eq!(d.records.len(), 2);
        assert_eq!(d.records["netlify"][0].id, "n1");
        assert_eq!(d.records["connect"][0].id, "g1");
        let other = temp.path().join("other.qmd");
        fs::write(&other, "x").unwrap();
        assert_eq!(
            read_publish_deployments(&other).unwrap().records["gh-pages"][0].id,
            "gh-pages"
        );
    }

    #[test]
    fn write_updates_existing_publish_yaml_extension() {
        let temp = TempDir::new().unwrap();
        write(temp.path(), "_publish.yaml", "- source: project\n");
        let path =
            write_publish_deployment(temp.path(), "connect", &rec("g1", "https://c/")).unwrap();
        assert_eq!(path, temp.path().join("_publish.yaml"));
        assert!(!temp.path().join("_publish.yml").exists());
    }

    #[test]
    fn write_omits_code_false_and_keeps_code_true() {
        let temp = TempDir::new().unwrap();
        let mut r = rec("g1", "https://c/");
        r.code = Some(false);
        write_publish_deployment(temp.path(), "connect", &r).unwrap();
        let text = fs::read_to_string(temp.path().join("_publish.yml")).unwrap();
        assert!(!text.contains("code"), "got: {text}");

        r.code = Some(true);
        write_publish_deployment(temp.path(), "connect", &r).unwrap();
        let text = fs::read_to_string(temp.path().join("_publish.yml")).unwrap();
        assert!(text.contains("code: true"), "got: {text}");
    }

    #[test]
    fn write_refuses_malformed_file_without_clobbering_it() {
        let temp = TempDir::new().unwrap();
        write(temp.path(), "_publish.yml", "key: value\n");
        let err =
            write_publish_deployment(temp.path(), "connect", &rec("g1", "https://c/")).unwrap_err();
        assert!(err.to_string().contains("not a valid _publish.yml"));
        assert_eq!(
            fs::read_to_string(temp.path().join("_publish.yml")).unwrap(),
            "key: value\n"
        );
    }
}
