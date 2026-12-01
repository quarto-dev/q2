/*
 * diagnostic_policy.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Per-code diagnostic policy read from merged document metadata.
 */

//! Warning suppression (bd-lone-bracket-diagnostic-mxu41qbt).
//!
//! A project can declare that a diagnostic q2 emits is not, for that
//! project, a problem:
//!
//! ```yaml
//! # _quarto.yml, or a document's front matter
//! diagnostics:
//!   Q-2-49: off
//! ```
//!
//! …or, preferably, with a reason:
//!
//! ```yaml
//! diagnostics:
//!   Q-2-49:
//!     level: off
//!     reason: "bare spans are hooks for our annotate.lua filter"
//! ```
//!
//! # Why this exists
//!
//! Without suppression, "some project might use this construct
//! deliberately" is an unanswerable objection to *any* diagnostic on an
//! ambiguous-but-usually-wrong construct — the project that means it has
//! no way to say so. The cost of honoring that objection is paid by every
//! reader of every *other* project, silently. With suppression the cost
//! inverts: the few projects that mean it opt out once, in one place.
//! `Q-2-49` (a lone bare `[text]`, whose brackets q2 deletes) is the
//! diagnostic this mechanism was built to unblock.
//!
//! # Which scopes silence a diagnostic
//!
//! A diagnostic is silenced when any scope it belongs to turns its code
//! off: the project, the document being rendered when it was collected,
//! or the file its location points into. [`ScopedPolicies`] is that rule
//! (bd-i72u0l3v, GH #1436). Precedence *within* a scope (project →
//! directory → document) is whatever the metadata merge decides — no
//! separate precedence rules.
//!
//! # Where it applies
//!
//! In two places, which never disagree because the second is a superset
//! of the first:
//!
//! - [`crate::pipeline::run_pipeline`] applies the document's merged
//!   policy (resolved by `MetadataMergeStage`) to everything the
//!   document's pipeline collected. It is the only application for hosts
//!   that run a pipeline without the project orchestrator (the WASM
//!   single-document render, `get-config`, Pass 1).
//! - `finish_project_diagnostics` in `project/orchestrator.rs` applies
//!   [`ScopedPolicies`] to **every** diagnostic of a project render, at
//!   the one point all of them have been gathered: per-document outputs,
//!   Pass-1 and Pass-2 failures, dry-run diagnostics and project-scoped
//!   diagnostics. This is what reaches a warning added to a document's
//!   diagnostics after its pipeline returned (`Q-5-6`), and what lets a
//!   `_metadata.yml` govern warnings located in its directory.
//!
//! Both happen inside the render, so both precede `--strict`'s
//! warnings-to-errors promotion at the CLI summary boundary
//! (`ProjectRenderSummary::promote_warnings_to_errors`). A suppressed
//! warning therefore stays suppressed under `--strict` rather than
//! reappearing as an error, which is the intended ordering: suppression is
//! the author's statement about *what counts as a problem*; strict mode is
//! a statement about *what to do with problems*.
//!
//! The config diagnostics `q2 render` and `q2 preview` print before the
//! render starts (`config_diagnostics`, Q-5-11, Q-5-18) are filtered by
//! the project policy at those print sites
//! ([`DiagnosticPolicy::for_project`]).
//!
//! # Deliberate limits
//!
//! - **Errors are never suppressed.** Silencing an error means shipping
//!   broken output with no signal at all — the exact failure mode this
//!   feature exists to prevent.
//! - **Only diagnostics that carry a code can be suppressed.** Roughly
//!   25–30 warnings in the tree are still built with a bare
//!   `DiagnosticMessage::warning(...)` and no `.with_code(...)`; those are
//!   invisible to any code-keyed policy. `bd-m2w7a` tracks the backfill.
//! - **A diagnostic with no location and no rendering document is
//!   governed by the project config only.** A document's front matter
//!   cannot silence a warning that is about the project (Q-5-53).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use hashlink::LinkedHashMap;
use quarto_config::MergedConfig;
use quarto_error_reporting::{DiagnosticKind, DiagnosticMessage, DiagnosticMessageBuilder};
use quarto_pandoc_types::{ConfigMapEntry, ConfigValue, ConfigValueKind, MergeOp};
use quarto_source_map::{FileId, SourceContext, SourceInfo};
use quarto_system_runtime::SystemRuntime;
use yaml_rust2::Yaml;

use crate::metadata_layers::{DocumentLayer, LayerInputs, collect_metadata_layers};
use crate::project::{ProjectConfig, ProjectContext};

/// The metadata key a policy is read from.
const METADATA_KEY: &str = "diagnostics";

/// `Q-5-27` — an entry under `diagnostics:` that could not be understood.
const CODE_INVALID_ENTRY: &str = "Q-5-27";

/// What a policy says to do with one diagnostic code.
///
/// Only [`PolicyLevel::Off`] exists today. The config shape is a per-code
/// map (rather than a flat `suppress:` list) specifically so that
/// `warning` / `error` levels can be added here later without a second,
/// competing config key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyLevel {
    /// Drop diagnostics carrying this code.
    Off,
}

/// One code's entry in a [`DiagnosticPolicy`].
#[derive(Debug, Clone)]
pub struct PolicyEntry {
    /// What to do with diagnostics carrying this code.
    pub level: PolicyLevel,
    /// Why the author suppressed it. Optional, but strongly encouraged —
    /// it is the difference between a suppression that can be reviewed a
    /// year later and one that can only be deleted and re-discovered.
    pub reason: Option<String>,
    /// Where the entry was written, for future diagnostics about the
    /// policy itself (unused-suppression reporting, unknown codes).
    pub source: SourceInfo,
}

/// A resolved per-code diagnostic policy for one document.
///
/// `LinkedHashMap` rather than `HashMap`: entries are lookup-only today,
/// but the deferred unused-suppression report (bd-91rgxmav) will iterate
/// them to produce user-visible output, and author-config order is the
/// order that report should use.
#[derive(Debug, Clone, Default)]
pub struct DiagnosticPolicy {
    entries: LinkedHashMap<String, PolicyEntry>,
}

impl DiagnosticPolicy {
    /// True when the policy has nothing to say (the overwhelmingly common
    /// case — applying it is then a no-op).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry for one code, if any.
    pub fn entry(&self, code: &str) -> Option<&PolicyEntry> {
        self.entries.get(code)
    }

    /// Read a policy out of merged document metadata.
    ///
    /// Returns the policy plus diagnostics about the policy *itself* —
    /// malformed entries are reported rather than ignored, because q2 has
    /// no config schema layer to catch them (an unrecognized key in
    /// `_quarto.yml` is otherwise silently dropped, which would turn a
    /// typo'd suppression into a mystery).
    pub fn from_metadata(meta: &ConfigValue) -> (Self, Vec<DiagnosticMessage>) {
        let mut entries = LinkedHashMap::new();
        let mut diagnostics = Vec::new();

        let Some(section) = meta.get(METADATA_KEY) else {
            return (Self { entries }, diagnostics);
        };

        let Some(map_entries) = section.as_map_entries() else {
            diagnostics.push(invalid_entry(
                format!(
                    "`{METADATA_KEY}:` must be a map of error code to level, \
                     e.g. `{METADATA_KEY}:\\n  Q-2-49: off`."
                ),
                &section.source_info,
            ));
            return (Self { entries }, diagnostics);
        };

        for map_entry in map_entries {
            match parse_entry(&map_entry.value) {
                Ok(entry) => {
                    entries.insert(map_entry.key.clone(), entry);
                }
                Err(message) => diagnostics.push(invalid_entry(
                    format!("`{METADATA_KEY}.{}`: {message}", map_entry.key),
                    &map_entry.key_source,
                )),
            }
        }

        (Self { entries }, diagnostics)
    }

    /// The policy the project config declares (`_quarto.yml`, with
    /// profiles and `_quarto.yml.local` merged in). Empty when the
    /// project has no config. Malformed entries are not reported here:
    /// every document's metadata merge already reports them (Q-5-27).
    pub fn for_project(config: &ProjectConfig) -> Self {
        config
            .metadata
            .as_ref()
            .map(|metadata| Self::from_metadata(metadata).0)
            .unwrap_or_default()
    }

    /// Drop every suppressed diagnostic from `diagnostics`, in place.
    ///
    /// Errors are retained regardless of policy.
    pub fn apply(&self, diagnostics: &mut Vec<DiagnosticMessage>) {
        if self.entries.is_empty() {
            return;
        }
        diagnostics.retain(|diagnostic| !self.suppresses(diagnostic));
    }

    /// Whether this policy silences one specific diagnostic.
    fn suppresses(&self, diagnostic: &DiagnosticMessage) -> bool {
        if diagnostic.kind == DiagnosticKind::Error {
            return false;
        }
        let Some(code) = diagnostic.code.as_deref() else {
            return false;
        };
        matches!(
            self.entries.get(code).map(|entry| entry.level),
            Some(PolicyLevel::Off)
        )
    }
}

/// The policies of every scope a diagnostic can belong to, resolved on
/// demand (bd-i72u0l3v, GH #1436).
///
/// A diagnostic is silenced when **any** of these scopes turns its code
/// off:
///
/// 1. the **project** (`_quarto.yml`, profiles included) — always;
/// 2. the **document being rendered** when the diagnostic was collected,
///    if there is one;
/// 3. the **file the diagnostic's location points into**, if the location
///    resolves to one.
///
/// A file's scope is the project config, then the `_metadata.yml` chain
/// of the file's directory, then — when the file is a document — its own
/// front matter. So a diagnostic located in `_quarto.yml` is governed by
/// the project, one located in a `_metadata.yml` by that directory, and
/// one located in a document (or a file a document includes) by that
/// file.
///
/// Scope 3 alone would be the whole rule if every diagnostic carried a
/// location, but many do not; scopes 1 and 2 are what make every coded
/// warning suppressible from *somewhere*. The union also makes this a
/// strict superset of the per-document policy `run_pipeline` applies, so
/// applying both never disagrees.
///
/// A file's policy is read from the metadata layers
/// ([`collect_metadata_layers`]) reduced to the `diagnostics` key, and
/// cached. Nothing is read from disk unless a coded warning survives the
/// project policy. A policy nested under a format
/// (`format: html: diagnostics:`) is not visible here; the in-pipeline
/// application still honors it for the document's own pipeline.
pub struct ScopedPolicies<'a> {
    project: &'a ProjectContext,
    runtime: &'a dyn SystemRuntime,
    project_policy: DiagnosticPolicy,
    by_file: HashMap<PathBuf, DiagnosticPolicy>,
}

impl<'a> ScopedPolicies<'a> {
    pub fn new(project: &'a ProjectContext, runtime: &'a dyn SystemRuntime) -> Self {
        Self {
            project,
            runtime,
            project_policy: DiagnosticPolicy::for_project(&project.config),
            by_file: HashMap::new(),
        }
    }

    /// Drop every silenced diagnostic from `diagnostics`, in place.
    ///
    /// `rendering` is the document whose render collected them (`None`
    /// for project-scoped diagnostics). `source_context` is the context
    /// their locations resolve in; without one only scopes 1 and 2 apply.
    pub fn apply(
        &mut self,
        diagnostics: &mut Vec<DiagnosticMessage>,
        rendering: Option<&Path>,
        source_context: Option<&SourceContext>,
    ) {
        let mut kept = Vec::with_capacity(diagnostics.len());
        for diagnostic in diagnostics.drain(..) {
            if !self.suppresses(&diagnostic, rendering, source_context) {
                kept.push(diagnostic);
            }
        }
        *diagnostics = kept;
    }

    fn suppresses(
        &mut self,
        diagnostic: &DiagnosticMessage,
        rendering: Option<&Path>,
        source_context: Option<&SourceContext>,
    ) -> bool {
        // The cheap exits first: an error or an uncoded diagnostic is
        // beyond any policy, so no scope needs resolving for it.
        if diagnostic.kind == DiagnosticKind::Error || diagnostic.code.is_none() {
            return false;
        }
        if self.project_policy.suppresses(diagnostic) {
            return true;
        }
        if let Some(rendering) = rendering
            && self.for_file(rendering).suppresses(diagnostic)
        {
            return true;
        }
        if let Some(located) = location_file(diagnostic, source_context)
            && self.for_file(&located).suppresses(diagnostic)
        {
            return true;
        }
        false
    }

    /// The policy of the scope `file` belongs to.
    fn for_file(&mut self, file: &Path) -> &DiagnosticPolicy {
        let key = self
            .runtime
            .canonicalize(file)
            .unwrap_or_else(|_| file.to_path_buf());
        if !self.by_file.contains_key(&key) {
            let policy = self.resolve_file(&key);
            self.by_file.insert(key.clone(), policy);
        }
        &self.by_file[&key]
    }

    fn resolve_file(&self, file: &Path) -> DiagnosticPolicy {
        // Only a document has front matter. Anything else (a
        // `_metadata.yml`, a filter, a stylesheet) contributes no layer
        // of its own and is governed by its directory.
        let content = if is_document(file) {
            self.runtime.file_read_string(file).unwrap_or_default()
        } else {
            String::new()
        };
        let layers = collect_metadata_layers(&LayerInputs {
            project: self.project,
            document_path: file,
            document_dir: file
                .parent()
                .map_or_else(|| self.project.dir.clone(), Path::to_path_buf),
            document: DocumentLayer::Content(&content),
            extensions: None,
            target_format: None,
            is_book: false,
            runtime: self.runtime,
        });

        // Merge only the `diagnostics` key, with the real merge, so
        // precedence between layers is what it is for every other key.
        let reduced: Vec<ConfigValue> = layers
            .iter()
            .filter_map(|layer| layer.config.get(METADATA_KEY))
            .map(|section| ConfigValue {
                value: ConfigValueKind::Map(vec![ConfigMapEntry {
                    key: METADATA_KEY.to_string(),
                    key_source: section.source_info.clone(),
                    value: section.clone(),
                }]),
                source_info: section.source_info.clone(),
                merge_op: MergeOp::default(),
            })
            .collect();
        if reduced.is_empty() {
            return DiagnosticPolicy::default();
        }
        match MergedConfig::new(reduced.iter().collect()).materialize() {
            Ok(merged) => DiagnosticPolicy::from_metadata(&merged).0,
            // Unmergeable layers: fall back to the layers one by one,
            // later layers overriding earlier ones per code.
            Err(_) => {
                let mut policy = DiagnosticPolicy::default();
                for layer in &reduced {
                    policy
                        .entries
                        .extend(DiagnosticPolicy::from_metadata(layer).0.entries);
                }
                policy
            }
        }
    }
}

/// The file `diagnostic`'s location points into, when it has a location,
/// the location resolves to a single file, and that file has a rooted
/// path (an in-memory `<anonymous>` document does not).
fn location_file(
    diagnostic: &DiagnosticMessage,
    source_context: Option<&SourceContext>,
) -> Option<PathBuf> {
    let (file_id, _, _) = diagnostic.location.as_ref()?.resolve_byte_range()?;
    let file = source_context?.get_file(FileId(file_id))?;
    let path = Path::new(&file.path);
    quarto_util::is_rooted(path).then(|| path.to_path_buf())
}

/// Whether `file` is a document, i.e. can carry front matter.
fn is_document(file: &Path) -> bool {
    file.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["qmd", "md", "rmd", "markdown"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// Parse one `diagnostics.<CODE>` value: either the short form (`off`) or
/// the long form (`{level: off, reason: "…"}`).
fn parse_entry(value: &ConfigValue) -> Result<PolicyEntry, String> {
    if value.as_map_entries().is_some() {
        let level_value = value
            .get("level")
            .ok_or_else(|| "the long form requires a `level:` key.".to_string())?;
        let level = parse_level(level_value)?;
        let reason = value.get("reason").and_then(|r| r.as_plain_text());
        return Ok(PolicyEntry {
            level,
            reason,
            source: value.source_info.clone(),
        });
    }

    Ok(PolicyEntry {
        level: parse_level(value)?,
        reason: None,
        source: value.source_info.clone(),
    })
}

/// Parse a level scalar.
///
/// `off` is accepted both as the string `"off"` and as a boolean `false`,
/// because YAML 1.1 resolves a bare `off` to `false` — an author who
/// writes the documented spelling must not be told it is invalid.
fn parse_level(value: &ConfigValue) -> Result<PolicyLevel, String> {
    if matches!(
        &value.value,
        ConfigValueKind::Scalar {
            yaml: Yaml::Boolean(false),
            ..
        }
    ) {
        return Ok(PolicyLevel::Off);
    }
    // `as_plain_text` (not `as_str`) because a bare YAML string in
    // front-matter context is stored as `PandocInlines`, for which
    // `as_str` returns `None`.
    match value.as_plain_text().as_deref() {
        Some("off") => Ok(PolicyLevel::Off),
        Some(other) => Err(format!(
            "`{other}` is not a supported level; the only supported level is `off`."
        )),
        None => Err("expected `off`, or a map with a `level:` key.".to_string()),
    }
}

fn invalid_entry(message: String, source: &SourceInfo) -> DiagnosticMessage {
    DiagnosticMessageBuilder::warning(message)
        .with_code(CODE_INVALID_ENTRY)
        .with_location(source.clone())
        .add_hint(
            "Write `Q-2-49: off`, or give a reason with `Q-2-49: {level: off, reason: \"…\"}`?",
        )
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_source_map::{By, SourceInfo};

    /// Build a `ConfigValue` map from YAML-ish source so the tests read
    /// like the config they describe.
    fn meta(yaml: &str) -> ConfigValue {
        let docs = yaml_rust2::YamlLoader::load_from_str(yaml).expect("test YAML must parse");
        yaml_to_config(&docs[0])
    }

    fn yaml_to_config(yaml: &Yaml) -> ConfigValue {
        let source = SourceInfo::generated(By::programmatic_config());
        let kind = match yaml {
            Yaml::Hash(hash) => ConfigValueKind::Map(
                hash.iter()
                    .map(|(k, v)| quarto_pandoc_types::ConfigMapEntry {
                        key: k.as_str().expect("test keys are strings").to_string(),
                        key_source: SourceInfo::generated(By::programmatic_config()),
                        value: yaml_to_config(v),
                    })
                    .collect(),
            ),
            Yaml::Array(items) => {
                ConfigValueKind::Array(items.iter().map(yaml_to_config).collect())
            }
            scalar => ConfigValueKind::scalar(scalar.clone()),
        };
        ConfigValue {
            value: kind,
            source_info: source,
            merge_op: quarto_pandoc_types::MergeOp::default(),
        }
    }

    fn warning(code: &str) -> DiagnosticMessage {
        DiagnosticMessage::warning(format!("warning {code}")).with_code(code)
    }

    #[test]
    fn absent_key_yields_an_empty_policy() {
        let (policy, diagnostics) = DiagnosticPolicy::from_metadata(&meta("title: hello"));
        assert!(policy.is_empty());
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn short_form_suppresses() {
        let (policy, diagnostics) =
            DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: off"));
        assert!(diagnostics.is_empty(), "got {diagnostics:?}");
        assert_eq!(
            policy.entry("Q-2-49").map(|e| e.level),
            Some(PolicyLevel::Off)
        );
        assert_eq!(policy.entry("Q-2-49").unwrap().reason, None);
    }

    /// YAML 1.1 resolves a bare `off` to boolean `false`. The documented
    /// spelling must work regardless of which side of that the loader
    /// lands on.
    #[test]
    fn bare_off_parsed_as_boolean_false_still_means_off() {
        let value = yaml_to_config(&Yaml::Boolean(false));
        assert_eq!(parse_level(&value), Ok(PolicyLevel::Off));
    }

    #[test]
    fn long_form_captures_the_reason() {
        let (policy, diagnostics) = DiagnosticPolicy::from_metadata(&meta(
            "diagnostics:\n  Q-2-49:\n    level: off\n    reason: filter hook",
        ));
        assert!(diagnostics.is_empty(), "got {diagnostics:?}");
        let entry = policy.entry("Q-2-49").expect("entry must exist");
        assert_eq!(entry.level, PolicyLevel::Off);
        assert_eq!(entry.reason.as_deref(), Some("filter hook"));
    }

    #[test]
    fn apply_drops_only_the_suppressed_code() {
        let (policy, _) = DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: off"));
        let mut diagnostics = vec![warning("Q-2-49"), warning("Q-2-45"), warning("Q-2-49")];
        policy.apply(&mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code.as_deref(), Some("Q-2-45"));
    }

    /// The safety property: suppressing an error would ship broken output
    /// with no signal, which is the failure this whole feature prevents.
    #[test]
    fn errors_are_never_suppressed() {
        let (policy, _) = DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: off"));
        let mut diagnostics = vec![
            DiagnosticMessage::error("boom").with_code("Q-2-49"),
            warning("Q-2-49"),
        ];
        policy.apply(&mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].kind, DiagnosticKind::Error);
    }

    #[test]
    fn uncoded_diagnostics_are_never_suppressed() {
        let (policy, _) = DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: off"));
        let mut diagnostics = vec![DiagnosticMessage::warning("no code here")];
        policy.apply(&mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn empty_policy_application_is_a_no_op() {
        let policy = DiagnosticPolicy::default();
        let mut diagnostics = vec![warning("Q-2-49")];
        policy.apply(&mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn unsupported_level_is_reported_not_ignored() {
        let (policy, diagnostics) =
            DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: error"));
        assert!(policy.is_empty());
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code.as_deref(), Some(CODE_INVALID_ENTRY));
        assert!(
            diagnostics[0].title.contains("Q-2-49"),
            "the diagnostic must name the offending code; got {:?}",
            diagnostics[0].title
        );
    }

    #[test]
    fn long_form_without_level_is_reported() {
        let (policy, diagnostics) = DiagnosticPolicy::from_metadata(&meta(
            "diagnostics:\n  Q-2-49:\n    reason: no level given",
        ));
        assert!(policy.is_empty());
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code.as_deref(), Some(CODE_INVALID_ENTRY));
    }

    #[test]
    fn non_map_section_is_reported() {
        let (policy, diagnostics) =
            DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  - Q-2-49"));
        assert!(policy.is_empty());
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code.as_deref(), Some(CODE_INVALID_ENTRY));
    }

    fn located_warning(file: FileId) -> DiagnosticMessage {
        let mut diagnostic = warning("Q-5-6");
        diagnostic.location = Some(SourceInfo::original(file, 0, 5));
        diagnostic
    }

    #[test]
    fn only_documents_contribute_front_matter() {
        assert!(is_document(Path::new("/p/a.qmd")));
        assert!(is_document(Path::new("/p/a.Rmd")));
        assert!(!is_document(Path::new("/p/_metadata.yml")));
        assert!(!is_document(Path::new("/p/filter.lua")));
        assert!(!is_document(Path::new("/p/README")));
    }

    #[test]
    fn location_file_resolves_the_file_a_span_points_into() {
        let mut context = SourceContext::new();
        let rooted = Path::new("/").join("p").join("sub").join("_part.qmd");
        let id = context.add_file(rooted.display().to_string(), Some("hello".into()));
        let located = located_warning(id);
        assert_eq!(location_file(&located, Some(&context)), Some(rooted));
        // No context to resolve in, or no location at all: no file.
        assert_eq!(location_file(&located, None), None);
        assert_eq!(location_file(&warning("Q-5-6"), Some(&context)), None);
    }

    /// An in-memory document has no directory to take a scope from.
    #[test]
    fn location_file_ignores_an_unrooted_path() {
        let mut context = SourceContext::new();
        let id = context.add_file("<anonymous>".into(), Some("hello".into()));
        let located = located_warning(id);
        assert_eq!(location_file(&located, Some(&context)), None);
    }

    /// One bad entry must not discard the good ones alongside it.
    #[test]
    fn a_bad_entry_does_not_void_its_neighbours() {
        let (policy, diagnostics) =
            DiagnosticPolicy::from_metadata(&meta("diagnostics:\n  Q-2-49: off\n  Q-2-45: shout"));
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(
            policy.entry("Q-2-49").map(|e| e.level),
            Some(PolicyLevel::Off)
        );
        assert!(policy.entry("Q-2-45").is_none());
    }
}
