//! The record's types: notebook, cells, engine entries, and the builder's inputs.
//!
//! The schema reference is in the EXR-4 plan. Maps are `BTreeMap` so serialization is
//! deterministic. Unknown `quarto_` keys survive a read and write (forward compatibility): a
//! flattened `extra` map on the notebook metadata, on the engine entry and on each cell's
//! metadata catches them.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::hash_definition::HashDefinition;

/// One execution record: an nbformat 4.5 notebook with `quarto_` metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub nbformat: u32,
    pub nbformat_minor: u32,
    pub metadata: RecordMetadata,
    pub cells: Vec<RecordCell>,
}

impl Record {
    pub const NBFORMAT: u32 = 4;
    pub const NBFORMAT_MINOR: u32 = 5;
    /// q2's schema version.
    pub const RECORD_VERSION: u32 = 1;
    /// Emitted only while the schema subset really is Positron-compatible.
    pub const CACHE_VERSION: u32 = 1;

    /// Whether the record carries anything a reader can use: an engine entry or a cell.
    ///
    /// An engine that builds no record leaves one that describes nothing, which must never
    /// replace the legacy captures (EXR-15). A record with cells and no engines, which only the
    /// Positron importer produces, does describe something.
    pub fn describes_something(&self) -> bool {
        !self.metadata.quarto_engines.is_empty() || !self.cells.is_empty()
    }
}

/// Notebook `metadata`: flat keys.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RecordMetadata {
    /// q2's schema version (required).
    pub quarto_record_version: u32,
    /// Positron's cache version, kept while the schemas stay compatible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_cache_version: Option<u32>,
    /// Project-relative document path, forward slashes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_source: Option<String>,
    /// One entry per engine that ran, in execution order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quarto_engines: Vec<EngineEntry>,
    /// Supporting files by doc-relative forward-slash path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quarto_files: BTreeMap<String, RecordFile>,
    /// Hash over the ordered per-engine document hashes (what record-level staleness compares).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_execution_hash: Option<String>,
    /// Informational only: the execution-relevant keys an overlay contributed. Never hashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_overlay: Option<BTreeMap<String, Value>>,
    /// Reserved, parsed and ignored; the writer never emits it (Phase 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_files_ref: Option<Value>,
    /// Unknown keys, so a newer record survives a read and write.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A supporting file in `quarto_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordFile {
    /// Base64 (standard alphabet, padded) contents.
    pub data: String,
    /// Decoded size in bytes.
    pub size: u64,
}

/// One engine's entry in `quarto_engines`: identity, its hash declaration and document hash,
/// and its folded `ExecuteResult`. Each engine's result is kept separate and applied in order
/// at consumption, so no cross-engine merge is needed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineEntry {
    pub name: String,
    /// Engine version, kernelspec name and language, executor version, platform.
    /// Informational only; in no hash.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provenance: BTreeMap<String, Value>,
    pub can_freeze: bool,
    /// The engine's full declaration, so a consumer with no engine loaded can recompute.
    pub hash_definition: HashDefinition,
    /// This engine's document-level execution-input hash.
    pub document_hash: String,
    /// The languages the engine owned for this document.
    #[serde(default)]
    pub owned_languages: Vec<String>,

    // The folded `ExecuteResult` (`engine/context.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub includes: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub preserve: BTreeMap<String, String>,
    #[serde(default)]
    pub needs_postprocess: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub html_dependencies: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pandoc: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Value>,

    /// The option names the engine knows, from the engine that ran (knitr:
    /// `names(knitr::opts_chunk$get())`). The presenter subtracts them from a chunk's current
    /// options to find the ones to forward as cell attributes. Absent means no filtering, as for
    /// Jupyter and records written before the field existed; optional, so
    /// `quarto_record_version` stays 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_options: Option<Vec<String>>,

    /// Whether the engine presents a cell's outputs interleaved with its source by default, when
    /// the cell carries anchors (`output-interleave`, 2026-11-13). Absent is `false`: every
    /// engine holds outputs after the source unless it declares otherwise (knitr does), and the
    /// author can override either way. Optional, so `quarto_record_version` stays 1.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interleaves_output: bool,

    /// Whether the presenter hides this engine's output instead of dropping it when
    /// `output: false` or `include: false` would drop it. For an engine whose outputs are
    /// executable (Quarto 1's OJS: the output is the compiled cell the page runs), dropping them
    /// breaks every cell that depends on a hidden one. The outputs are kept inside a `hidden`
    /// container, for HTML targets. Absent is `false`: outputs are dropped as for any engine.
    /// Optional, so `quarto_record_version` stays 1.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hides_output_instead_of_dropping: bool,

    /// What kind of page-dependency data the engine's outputs carry (OPR-7i), a label core maps to
    /// a strategy at present time. The one value today is `"jupyter-outputs"`: the cell outputs
    /// are nbformat outputs, and the page dependencies (requirejs, jQuery, hoisted libraries) are
    /// derived from their MIME types. Absent means no handling, so knitr, marimo, an older engine
    /// and any unknown engine are unchanged. Set only for a record core presented itself
    /// (`presentedBy: "core"` acknowledged), so "present" means "core presents, so derive".
    /// Outside the hash definition; optional, so `quarto_record_version` stays 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_data: Option<String>,

    /// The bytes of the stylesheet and script files the engine's `html_dependencies` name, keyed
    /// by output path (forward slashes), so a non-static preview can present them without the
    /// engine's files on disk. Empty when the engine embedded none. Outside the hash definition;
    /// optional, so `quarto_record_version` stays 1.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub html_dependency_files: BTreeMap<String, DependencyBytes>,

    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// How [`DependencyBytes::data`] encodes the file's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DependencyEncoding {
    /// The bytes are valid UTF-8 and `data` is that text, unchanged (newlines included).
    Utf8,
    /// `data` is the standard base64 of the bytes.
    Base64,
}

/// One embedded dependency file: its bytes as text, with the encoding that recovers them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyBytes {
    pub data: String,
    pub encoding: DependencyEncoding,
}

impl DependencyBytes {
    /// Valid UTF-8 is stored as text (newlines untouched); anything else as base64.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        match std::str::from_utf8(bytes) {
            Ok(text) => Self {
                data: text.to_string(),
                encoding: DependencyEncoding::Utf8,
            },
            Err(_) => Self {
                data: base64::engine::general_purpose::STANDARD.encode(bytes),
                encoding: DependencyEncoding::Base64,
            },
        }
    }

    /// The original bytes. Fails only for `base64` data that does not decode.
    pub fn to_bytes(&self) -> Result<Vec<u8>, base64::DecodeError> {
        match self.encoding {
            DependencyEncoding::Utf8 => Ok(self.data.clone().into_bytes()),
            DependencyEncoding::Base64 => {
                base64::engine::general_purpose::STANDARD.decode(&self.data)
            }
        }
    }
}

/// nbformat cell type. A record holds only code cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CellType {
    Code,
}

/// A record cell: one execution unit with its outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordCell {
    pub cell_type: CellType,
    /// The count the kernel reported; `null` when unknown.
    pub execution_count: Option<u64>,
    /// nbformat 4.5 cell id: the content hash with `-2`, `-3` for later duplicates. Never
    /// the index-bearing `quarto_cell_id`.
    pub id: String,
    pub metadata: CellMetadata,
    /// nbformat outputs as JSON values.
    pub outputs: Vec<Value>,
    /// The author text as a line array (every line but the last keeps its newline).
    pub source: Vec<String>,
}

/// Whether a unit is a fenced cell or an inline span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitKind {
    Cell,
    Inline,
}

/// Where a unit sits when it is not in the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitLocation {
    /// A span in the document's own front matter; never spliceable.
    Metadata,
}

/// A cell's metadata: Positron's three keys, q2's keys, and the execution-relevant options as
/// flat keys under their Quarto names (isomorphic to executable-block metadata, so
/// `fig-width: 7` in a `#|` line is `"fig-width": 7` here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellMetadata {
    pub quarto_cell_id: String,
    /// Positron's content hash: the key for matching.
    pub quarto_content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_label: Option<String>,
    pub quarto_kind: UnitKind,
    /// The full language token as written (every comparison of it is case-insensitive).
    pub quarto_lang: String,
    /// Absent in a record that predates engine tags; engines then derive from ownership.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_engine: Option<String>,
    /// Provenance only, in no hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_kernel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_location: Option<UnitLocation>,
    /// The unit's execution-input hash.
    pub quarto_exec_hash: String,
    /// The hash profile the unit was hashed under; absent means the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarto_hash_rule: Option<String>,
    /// The execution-relevant options (flat keys) and any unknown `quarto_` keys.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl CellMetadata {
    /// The execution-relevant options: every flat key that is not a `quarto_` key.
    pub fn options(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.extra.iter().filter(|(k, _)| !k.starts_with("quarto_"))
    }
}

/// The author's text for one unit, as Positron hashes it (epic decision 36).
///
/// `text` is the lines strictly between the fences, split on `\r?\n` and rejoined with `\n`,
/// with the `#|` lines (label and caption lines included) exactly as written; for a span it
/// is the expression. `content_hash` is the Positron hash of `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorText {
    pub text: String,
    pub content_hash: String,
}

/// One [`AuthorText`] per unit, aligned index-for-index with the stage's unit list, so it is
/// total: there is never a gap.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthorTexts(pub Vec<AuthorText>);

impl AuthorTexts {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, unit_index: usize) -> Option<&AuthorText> {
        self.0.get(unit_index)
    }
}

/// What an engine reports for one unit it ran: the only inputs the builder takes from the
/// engine, so code an engine trimmed or rewrote cannot change matching.
/// `KernelExecuteResult`-shaped: Jupyter converts from it and a TS engine fills it from its
/// notebook's cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UnitResult {
    /// nbformat outputs as JSON values.
    pub outputs: Vec<Value>,
    /// The execution count the kernel reported.
    pub execution_count: Option<u64>,
    /// The kernel that ran the unit.
    pub kernel: Option<String>,
}

/// One engine's cells, in that engine's unit order, with its entry.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineRecord {
    pub engine: EngineEntry,
    pub cells: Vec<RecordCell>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{Granularity, HashProfile};
    use serde_json::json;

    fn entry() -> EngineEntry {
        let mut def = HashDefinition::conservative("jupyter");
        def.granularity = Granularity::Unit;
        def.presentation_cell_options = vec!["echo".into()];
        def.document_keys = vec!["jupyter".into()];
        def.profiles.insert(
            "p".into(),
            HashProfile {
                presentation_cell_options: vec!["echo".into()],
                presentation_execute_keys: vec![],
            },
        );
        EngineEntry {
            name: "jupyter".into(),
            provenance: BTreeMap::from([("kernelspec".into(), json!("python3"))]),
            can_freeze: true,
            hash_definition: def,
            document_hash: "d".repeat(64),
            owned_languages: vec!["python".into()],
            includes: Some(json!({"in_header": ["<style/>"]})),
            filters: vec!["f.lua".into()],
            preserve: BTreeMap::from([("ph".into(), "<b/>".into())]),
            needs_postprocess: true,
            html_dependencies: vec![json!({"name": "d", "version": "1"})],
            pandoc: Some(BTreeMap::from([("to".into(), json!("html"))])),
            metadata: Some(BTreeMap::from([("title".into(), json!("t"))])),
            resource_files: vec!["a.png".into()],
            warnings: vec![json!({"title": "w"})],
            known_options: None,
            interleaves_output: false,
            hides_output_instead_of_dropping: false,
            dependency_data: None,
            html_dependency_files: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }

    fn cell() -> RecordCell {
        RecordCell {
            cell_type: CellType::Code,
            execution_count: Some(3),
            id: "4390f67858f3f1c7".into(),
            metadata: CellMetadata {
                quarto_cell_id: "0-4390f678-unlabeled".into(),
                quarto_content_hash: "4390f67858f3f1c7".into(),
                quarto_label: Some("fig-x".into()),
                quarto_kind: UnitKind::Cell,
                quarto_lang: "python.marimo".into(),
                quarto_engine: Some("jupyter".into()),
                quarto_kernel: Some("python3".into()),
                quarto_location: None,
                quarto_exec_hash: "e".repeat(64),
                quarto_hash_rule: None,
                extra: BTreeMap::from([("fig-width".into(), json!(7))]),
            },
            outputs: vec![json!({
                "output_type": "execute_result",
                "data": {"text/plain": "1"},
                "execution_count": 3,
                "metadata": {}
            })],
            source: vec!["#| label: fig-x\n".into(), "x = 1".into()],
        }
    }

    fn record() -> Record {
        Record {
            nbformat: Record::NBFORMAT,
            nbformat_minor: Record::NBFORMAT_MINOR,
            metadata: RecordMetadata {
                quarto_record_version: Record::RECORD_VERSION,
                quarto_cache_version: Some(Record::CACHE_VERSION),
                quarto_source: Some("docs/a.qmd".into()),
                quarto_engines: vec![entry()],
                quarto_files: BTreeMap::from([(
                    "a_files/x.png".into(),
                    RecordFile {
                        data: "AAAA".into(),
                        size: 3,
                    },
                )]),
                quarto_execution_hash: Some("f".repeat(64)),
                quarto_overlay: Some(BTreeMap::from([("params".into(), json!({"a": 1}))])),
                quarto_files_ref: None,
                extra: BTreeMap::new(),
            },
            cells: vec![cell()],
        }
    }

    #[test]
    fn describes_something_is_true_with_engines_or_cells_and_false_when_empty() {
        let full = record();
        assert!(full.describes_something());

        let mut cells_only = record();
        cells_only.metadata.quarto_engines.clear();
        assert!(!cells_only.cells.is_empty(), "fixture has cells");
        assert!(cells_only.describes_something());

        let mut engines_only = record();
        engines_only.cells.clear();
        assert!(!engines_only.metadata.quarto_engines.is_empty());
        assert!(engines_only.describes_something());

        let mut empty = record();
        empty.metadata.quarto_engines.clear();
        empty.cells.clear();
        assert!(!empty.describes_something());
    }

    #[test]
    fn known_options_round_trips_and_is_absent_when_unset() {
        // Absent means no filtering: the key is not written, and a record without it reads.
        let none = serde_json::to_value(entry()).unwrap();
        assert!(none.get("known_options").is_none());
        assert_eq!(
            serde_json::from_value::<EngineEntry>(none)
                .unwrap()
                .known_options,
            None
        );
        let mut with = entry();
        with.known_options = Some(vec!["echo".into(), "fig.cap".into()]);
        let json = serde_json::to_value(&with).unwrap();
        assert_eq!(json["known_options"], json!(["echo", "fig.cap"]));
        assert_eq!(serde_json::from_value::<EngineEntry>(json).unwrap(), with);
        // The schema version does not move for an optional field.
        assert_eq!(Record::RECORD_VERSION, 1);
    }

    #[test]
    fn every_schema_field_round_trips() {
        let rec = record();
        let json = serde_json::to_string(&rec).unwrap();
        assert_eq!(serde_json::from_str::<Record>(&json).unwrap(), rec);
    }

    #[test]
    fn options_are_flat_keys_on_the_cell() {
        let json = serde_json::to_value(cell()).unwrap();
        assert_eq!(json["metadata"]["fig-width"], 7);
        assert!(json["metadata"].get("quarto_options").is_none());
        let c = cell();
        let opts: Vec<_> = c.metadata.options().map(|(k, _)| k.as_str()).collect();
        assert_eq!(opts, ["fig-width"]);
    }

    #[test]
    fn unknown_quarto_keys_survive_a_read_and_write() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["metadata"]["quarto_future_notebook"] = json!({"k": 1});
        json["metadata"]["quarto_engines"][0]["quarto_future_engine"] = json!("e");
        json["cells"][0]["metadata"]["quarto_future_cell"] = json!([1, 2]);
        let rec: Record = serde_json::from_value(json.clone()).unwrap();
        assert!(rec.metadata.extra.contains_key("quarto_future_notebook"));
        assert_eq!(serde_json::to_value(&rec).unwrap(), json);
        // And an unknown key is not mistaken for an execution option.
        assert_eq!(rec.cells[0].metadata.options().count(), 1);
    }

    #[test]
    fn hash_definition_round_trips_inside_the_engine_entry() {
        let json = serde_json::to_value(entry()).unwrap();
        assert_eq!(
            json["hash_definition"]["presentationCellOptions"],
            json!(["echo"])
        );
        assert_eq!(json["hash_definition"]["granularity"], "unit");
        let back: EngineEntry = serde_json::from_value(json).unwrap();
        assert_eq!(back.hash_definition, entry().hash_definition);
        assert_eq!(back.hash_definition.profiles.len(), 1);
    }

    #[test]
    fn hash_rule_round_trips_and_is_absent_for_the_default_profile() {
        let default = serde_json::to_value(cell()).unwrap();
        assert!(default["metadata"].get("quarto_hash_rule").is_none());
        let mut named = cell();
        named.metadata.quarto_hash_rule = Some("fallback".into());
        let json = serde_json::to_value(&named).unwrap();
        assert_eq!(json["metadata"]["quarto_hash_rule"], "fallback");
        assert_eq!(serde_json::from_value::<RecordCell>(json).unwrap(), named);
    }

    #[test]
    fn a_front_matter_span_records_its_location() {
        let mut c = cell();
        c.metadata.quarto_kind = UnitKind::Inline;
        c.metadata.quarto_location = Some(UnitLocation::Metadata);
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["metadata"]["quarto_kind"], "inline");
        assert_eq!(json["metadata"]["quarto_location"], "metadata");
        assert_eq!(serde_json::from_value::<RecordCell>(json).unwrap(), c);
    }

    #[test]
    fn execution_count_is_always_present_and_null_when_unknown() {
        let mut c = cell();
        c.execution_count = None;
        let json = serde_json::to_value(&c).unwrap();
        assert!(json.get("execution_count").is_some_and(Value::is_null));
    }

    #[test]
    fn a_cell_without_an_engine_tag_still_reads() {
        let mut json = serde_json::to_value(cell()).unwrap();
        json["metadata"]
            .as_object_mut()
            .unwrap()
            .remove("quarto_engine");
        let c: RecordCell = serde_json::from_value(json).unwrap();
        assert_eq!(c.metadata.quarto_engine, None);
    }

    #[test]
    fn the_reserved_sidecar_field_is_parsed_and_never_emitted() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["metadata"]["quarto_files_ref"] = json!("sidecar.bin");
        let rec: Record = serde_json::from_value(json).unwrap();
        assert!(rec.metadata.quarto_files_ref.is_some());
        let mut out = rec.clone();
        out.metadata.quarto_files_ref = None;
        let emitted = serde_json::to_value(&out).unwrap();
        assert!(emitted["metadata"].get("quarto_files_ref").is_none());
    }

    #[test]
    fn author_texts_are_total_by_index() {
        let texts = AuthorTexts(vec![AuthorText {
            text: "x <- 1".into(),
            content_hash: "4390f67858f3f1c7".into(),
        }]);
        assert_eq!(texts.len(), 1);
        assert!(texts.get(1).is_none());
    }

    // === OPR-7i: the dependency-data label ===

    #[test]
    fn dependency_data_roundtrips_and_is_omitted_when_none() {
        let mut e = entry();
        let v = serde_json::to_value(&e).unwrap();
        assert!(v.get("dependency_data").is_none(), "{v}");
        e.dependency_data = Some("jupyter-outputs".into());
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["dependency_data"], "jupyter-outputs");
        let back: EngineEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back.dependency_data.as_deref(), Some("jupyter-outputs"));
        assert!(back.extra.is_empty(), "{:?}", back.extra);
    }

    #[test]
    fn an_entry_written_before_the_label_still_reads() {
        let v = serde_json::to_value(entry()).unwrap();
        let back: EngineEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back.dependency_data, None);
    }

    // === Embedded HTML dependency files (engine-html-dependencies plan 1.1) ===

    fn embedded_files() -> BTreeMap<String, DependencyBytes> {
        BTreeMap::from([
            (
                "site_libs/dep-1.0/dep.css".to_string(),
                DependencyBytes::from_bytes(b"body { color: red; }\r\n"),
            ),
            (
                "site_libs/dep-1.0/dep.js".to_string(),
                DependencyBytes::from_bytes(&[0xff, 0xfe, 0x00, 0x01]),
            ),
        ])
    }

    #[test]
    fn html_dependency_files_round_trip_and_are_omitted_when_empty() {
        let mut e = entry();
        let v = serde_json::to_value(&e).unwrap();
        assert!(v.get("html_dependency_files").is_none(), "{v}");
        e.html_dependency_files = embedded_files();
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(
            v["html_dependency_files"]["site_libs/dep-1.0/dep.css"],
            json!({"data": "body { color: red; }\r\n", "encoding": "utf8"})
        );
        assert_eq!(
            v["html_dependency_files"]["site_libs/dep-1.0/dep.js"]["encoding"],
            "base64"
        );
        let back: EngineEntry = serde_json::from_value(v).unwrap();
        assert_eq!(back, e);
        assert!(back.extra.is_empty(), "{:?}", back.extra);
    }

    #[test]
    fn an_entry_written_before_the_field_reads_with_an_empty_map() {
        let v = serde_json::to_value(entry()).unwrap();
        let back: EngineEntry = serde_json::from_value(v).unwrap();
        assert!(back.html_dependency_files.is_empty());
    }

    #[test]
    fn a_reader_without_the_field_keeps_it_in_extra() {
        // Simulate an older reader: a `Value` round trip keeps every key, and a struct whose
        // `extra` catches unknown keys is what an older `EngineEntry` is.
        #[derive(Deserialize, Serialize)]
        struct Older {
            name: String,
            #[serde(flatten)]
            extra: BTreeMap<String, Value>,
        }
        let mut e = entry();
        e.html_dependency_files = embedded_files();
        let older: Older = serde_json::from_value(serde_json::to_value(&e).unwrap()).unwrap();
        assert!(older.extra.contains_key("html_dependency_files"));
        let again = serde_json::to_value(&older).unwrap();
        let back: EngineEntry = serde_json::from_value(again).unwrap();
        assert_eq!(back.html_dependency_files, e.html_dependency_files);
    }

    #[test]
    fn dependency_file_keys_survive_as_given_and_bytes_are_stable() {
        let mut e = entry();
        e.html_dependency_files = embedded_files();
        let a = serde_json::to_string(&e).unwrap();
        let back: EngineEntry = serde_json::from_str(&a).unwrap();
        let b = serde_json::to_string(&back).unwrap();
        assert_eq!(a, b, "two writes agree");
        let keys: Vec<&str> = back
            .html_dependency_files
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            vec!["site_libs/dep-1.0/dep.css", "site_libs/dep-1.0/dep.js"]
        );
    }

    #[test]
    fn dependency_bytes_pick_utf8_or_base64_and_decode_to_the_original() {
        let text = b"a {\r\n  color: red;\r\n}\r\n";
        let t = DependencyBytes::from_bytes(text);
        assert_eq!(t.encoding, DependencyEncoding::Utf8);
        assert_eq!(t.data.as_bytes(), text, "CRLF is not normalized");
        assert_eq!(t.to_bytes().unwrap(), text);

        let bin: &[u8] = &[0xff, 0x00, 0xc3, 0x28];
        let b = DependencyBytes::from_bytes(bin);
        assert_eq!(b.encoding, DependencyEncoding::Base64);
        assert_eq!(b.to_bytes().unwrap(), bin);

        let bad = DependencyBytes {
            data: "!!!".into(),
            encoding: DependencyEncoding::Base64,
        };
        assert!(bad.to_bytes().is_err());
    }
}
