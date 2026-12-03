//! Registry operations over the flat sidecar (G6, G7, G8, G11, G12).
//!
//! This module is plain data: a [`RegistryView`] in, a list of [`RegistryOp`] out, with no Automerge. The
//! [`doc`] submodule reads a view out of a sidecar document and applies ops to it, exactly as the contract's
//! "Sidecar doc" section says. See the contract, "Operations".

pub mod doc;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub blob: String,
    pub doc: String,
    /// The doc's generation; stored as an Automerge `int`. Fixture rows spell it `gen`.
    #[serde(rename = "gen")]
    pub generation: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryView {
    pub entries: Vec<Entry>,
    pub retired: Vec<Entry>,
}

/// A write to the sidecar. Applying a plan's ops is one Automerge change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryOp {
    /// Set a key of `entries`.
    Put { key: String, generation: i64 },
    /// Remove a key of `entries` (only a move forward does this).
    Delete { key: String },
    /// Add a key to the grow-only `retired` map.
    Retire { key: String, generation: i64 },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("registry path must use forward slashes: {0}")]
    Backslash(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyParts {
    pub path: String,
    pub blob: String,
    pub doc: String,
}

const NUL: char = '\0';

/// `path NUL blob NUL doc`. Paths always use `/` (a native Windows path is a caller bug).
pub fn registry_key(path: &str, blob: &str, doc: &str) -> Result<String, RegistryError> {
    if path.contains('\\') {
        return Err(RegistryError::Backslash(path.to_string()));
    }
    Ok(format!("{path}{NUL}{blob}{NUL}{doc}"))
}

pub fn parse_key(key: &str) -> Option<KeyParts> {
    let mut it = key.split(NUL);
    let (path, blob, doc) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() {
        return None;
    }
    Some(KeyParts {
        path: path.into(),
        blob: blob.into(),
        doc: doc.into(),
    })
}

fn key_of(e: &Entry) -> String {
    // Entries read from a doc already passed `registry_key` on the way in, or are built by tests with `/` paths.
    format!("{}{NUL}{}{NUL}{}", e.path, e.blob, e.doc)
}

fn is_retired(v: &RegistryView, path: &str, blob: &str, doc: &str) -> bool {
    v.retired
        .iter()
        .any(|e| e.path == path && e.blob == blob && e.doc == doc)
}

/// Lowest `(generation, docId)` among the non-retired entries of `(path, blob)`; the doc id compares bytewise
/// on its string form (Rust `str` ordering, identical to the TypeScript comparison). `None` when there is none.
pub fn canonical<'a>(v: &'a RegistryView, path: &str, blob: &str) -> Option<&'a Entry> {
    v.entries
        .iter()
        .filter(|e| e.path == path && e.blob == blob && !is_retired(v, &e.path, &e.blob, &e.doc))
        .min_by(|a, b| {
            a.generation
                .cmp(&b.generation)
                .then_with(|| a.doc.cmp(&b.doc))
        })
}

pub fn entries_for<'a>(v: &'a RegistryView, path: &str) -> Vec<&'a Entry> {
    v.entries.iter().filter(|e| e.path == path).collect()
}

/// `max + 1` over every entry of the path on any blob; the first doc of a path gets 0.
pub fn next_generation(v: &RegistryView, path: &str) -> i64 {
    entries_for(v, path)
        .iter()
        .map(|e| e.generation)
        .max()
        .unwrap_or(-1)
        + 1
}

fn has_entry(v: &RegistryView, key: &str) -> Option<i64> {
    v.entries
        .iter()
        .find(|e| key_of(e) == key)
        .map(|e| e.generation)
}

/// Put-if-absent.
pub fn plan_register(v: &RegistryView, e: &Entry) -> Vec<RegistryOp> {
    let key = key_of(e);
    if has_entry(v, &key).is_some() {
        return vec![];
    }
    vec![RegistryOp::Put {
        key,
        generation: e.generation,
    }]
}

/// Kept for the hub's existing commit path until GS-22: the ops of [`plan_relabel`].
pub fn plan_move_forward(
    v: &RegistryView,
    path: &str,
    old_blob: &str,
    new_blob: &str,
    doc: &str,
) -> Vec<RegistryOp> {
    plan_relabel(v, path, old_blob, new_blob, doc).ops
}

/// The `reset --hard` step: grow-only `retired`; the entry stays in `entries`. The retired value copies the
/// entry's generation (0 when the entry is absent).
pub fn plan_retire(v: &RegistryView, path: &str, blob: &str, doc: &str) -> Vec<RegistryOp> {
    if is_retired(v, path, blob, doc) {
        return vec![];
    }
    let key = format!("{path}{NUL}{blob}{NUL}{doc}");
    let generation = has_entry(v, &key).unwrap_or(0);
    vec![RegistryOp::Retire { key, generation }]
}

/// After a sidecar sync: an attached doc with no entry on any blob, and not retired, is registered again under
/// its HEAD blob with its persisted generation. Never revives a retired entry, never re-registers a doc that
/// moved forward.
pub fn plan_repair(
    v: &RegistryView,
    path: &str,
    doc: &str,
    generation: i64,
    head_blob: &str,
) -> Vec<RegistryOp> {
    let any_entry = v.entries.iter().any(|e| e.path == path && e.doc == doc);
    let any_retired = v.retired.iter().any(|e| e.path == path && e.doc == doc);
    if any_entry || any_retired {
        return vec![];
    }
    plan_register(
        v,
        &Entry {
            path: path.into(),
            blob: head_blob.into(),
            doc: doc.into(),
            generation,
        },
    )
}

/// Paths whose lowercased form collides with another path's: they fall back to ordinary sync (G12).
pub fn case_collisions(v: &RegistryView) -> BTreeSet<String> {
    let mut by_lower: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for e in &v.entries {
        by_lower
            .entry(e.path.to_lowercase())
            .or_default()
            .insert(&e.path);
    }
    by_lower
        .into_values()
        .filter(|s| s.len() > 1)
        .flatten()
        .map(str::to_string)
        .collect()
}

/// True when the doc is registered under a path other than `path` (a doc is live under at most one path); the
/// fork rule (G12) then applies.
pub fn live_elsewhere(v: &RegistryView, doc: &str, path: &str) -> bool {
    v.entries.iter().any(|e| e.doc == doc && e.path != path)
}

pub struct RelabelPlan {
    pub ops: Vec<RegistryOp>,
    /// The generation of the Put; `None` when nothing is planned.
    pub generation: Option<i64>,
}

/// Decision AD: one change that adds `(path, new_blob, doc)` and removes `(path, old_blob, doc)`. The new entry
/// keeps the document's generation only when no *other* document is registered at `(path, new_blob)`; otherwise it
/// takes `max + 1`, so a relabel never displaces an established document. A document with no entry under the old
/// blob (a row 6 document) gets `max + 1`. Equal blobs plan nothing.
pub fn plan_relabel(
    v: &RegistryView,
    path: &str,
    old_blob: &str,
    new_blob: &str,
    doc: &str,
) -> RelabelPlan {
    let none = RelabelPlan {
        ops: vec![],
        generation: None,
    };
    // Nothing moves when the blob did not change; without this, Put(k) then Delete(k) would remove the entry.
    if old_blob == new_blob {
        return none;
    }
    let old_key = format!("{path}{NUL}{old_blob}{NUL}{doc}");
    let new_key = format!("{path}{NUL}{new_blob}{NUL}{doc}");
    let other_at_new = v
        .entries
        .iter()
        .any(|e| e.path == path && e.blob == new_blob && e.doc != doc);
    let generation = match has_entry(v, &old_key) {
        Some(g) if !other_at_new => g,
        Some(_) => next_generation(v, path),
        None => match has_entry(v, &new_key) {
            // A row 6 document that already holds the new key: nothing to register.
            Some(g) if !other_at_new => {
                return RelabelPlan {
                    ops: vec![],
                    generation: Some(g),
                };
            }
            _ => next_generation(v, path),
        },
    };
    let mut ops = vec![RegistryOp::Put {
        key: new_key,
        generation,
    }];
    if has_entry(v, &old_key).is_some() {
        ops.push(RegistryOp::Delete { key: old_key });
    }
    RelabelPlan {
        ops,
        generation: Some(generation),
    }
}

/// Decision P: registers `(path, attach_blob, doc)` at `generation` only when the key is gone AND `attach_blob`
/// still equals the peer's current HEAD blob for the path.
pub fn plan_repair_attached(
    v: &RegistryView,
    path: &str,
    attach_blob: &str,
    current_blob: &str,
    doc: &str,
    generation: i64,
) -> Vec<RegistryOp> {
    if attach_blob != current_blob {
        return vec![];
    }
    plan_register(
        v,
        &Entry {
            path: path.into(),
            blob: attach_blob.into(),
            doc: doc.into(),
            generation,
        },
    )
}

/// True only for `attached_doc` registered at `(path, blob)` that is not canonical there.
pub fn needs_reevaluation(v: &RegistryView, path: &str, attached_doc: &str, blob: &str) -> bool {
    let registered = v
        .entries
        .iter()
        .any(|e| e.path == path && e.blob == blob && e.doc == attached_doc);
    registered && canonical(v, path, blob).is_some_and(|c| c.doc != attached_doc)
}
