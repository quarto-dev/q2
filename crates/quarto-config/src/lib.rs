//! Configuration merging with source tracking for Quarto.
//!
//! This crate provides the infrastructure for merging configuration from multiple
//! sources (project-level, directory-level, document-level) while preserving source
//! location information for error reporting.
//!
//! # Key Features
//!
//! - **Source location preservation**: Every value carries its `SourceInfo`
//! - **Explicit merge semantics**: `!prefer` and `!concat` YAML tags control behavior
//! - **Lazy evaluation**: `MergedConfig<'a>` avoids unnecessary copying
//! - **Associativity**: `(a <> b) <> c == a <> (b <> c)` for any configs
//!
//! # Architecture
//!
//! The crate is organized around these core concepts:
//!
//! - [`ConfigValue`]: A configuration value with explicit merge semantics
//! - [`MergeOp`]: Controls whether values prefer (override) or concat (append)
//! - [`Interpretation`]: Hints for how strings should be interpreted (`!md`, `!str`, etc.)
//!
//! # Example
//!
//! ```rust,no_run
//! use quarto_config::{ConfigValue, MergeOp, MergedConfig};
//!
//! // Parse config layers (from YAML files)
//! let project_config: ConfigValue = /* ... */ todo!();
//! let doc_config: ConfigValue = /* ... */ todo!();
//!
//! // Create merged config (zero-copy)
//! let merged = MergedConfig::new(vec![&project_config, &doc_config]);
//!
//! // Access merged values
//! if let Some(theme) = merged.get_scalar(&["format", "html", "theme"]) {
//!     println!("Theme: {:?}", theme.value);
//! }
//! ```

mod convert;
mod format;
mod materialize;
mod merged;
#[cfg(feature = "span-assert")]
pub mod span_assert;
mod tag;
mod types;
mod website;

pub use types::{
    ConfigError, ConfigMapEntry, ConfigValue, ConfigValueKind, Interpretation,
    InterpretationContext, MergeOp,
};

pub use tag::{ParsedTag, parse_tag};

pub use merged::{
    MergedArray, MergedArrayItem, MergedConfig, MergedCursor, MergedMap, MergedScalar, MergedValue,
};

pub use materialize::{MaterializeOptions, merge_with_diagnostics};

pub use format::{
    LIST_JOIN_KEYS, SCALAR_LIST_KEYS, coerce_list_join_keys, coerce_list_join_layers,
    dedup_scalar_list_keys, normalize_scalar_list_keys, resolve_format_config,
};

pub use website::resolve_website_value;

// Re-export for convenience
pub use quarto_source_map::SourceInfo;
