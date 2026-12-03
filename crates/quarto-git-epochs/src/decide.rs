//! The per-file decision (contract: "The decision"). Pure; no I/O.

use crate::arrival::Policy;
use crate::classify::Peer;
use crate::vocabulary::EventKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    #[serde(rename = "owner")]
    Owner,
    #[serde(rename = "clone")]
    ClonePeer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecideInput {
    pub peer: Peer,
    pub role: Role,
    #[serde(default)]
    pub policy: Option<Policy>,
    pub blob_changed: bool,
    pub plain_commits: bool,
    pub disk_eq_synced: bool,
    pub disk_eq_blob: bool,
    #[serde(default)]
    pub jj: bool,
    #[serde(default)]
    pub stay_detached: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Row {
    #[serde(rename = "1")]
    R1,
    #[serde(rename = "2")]
    R2,
    #[serde(rename = "3")]
    R3,
    #[serde(rename = "4")]
    R4,
    #[serde(rename = "5")]
    R5,
    #[serde(rename = "6")]
    R6,
}

impl Row {
    pub fn as_str(self) -> &'static str {
        match self {
            Row::R1 => "1",
            Row::R2 => "2",
            Row::R3 => "3",
            Row::R4 => "4",
            Row::R5 => "5",
            Row::R6 => "6",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecideAction {
    OrdinarySync,
    Relabel,
    Arrive,
    DetachNotice,
    CreateFlipSeeded,
    DetachAsk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecideOutput {
    pub row: Row,
    pub action: DecideAction,
    pub event: Option<EventKind>,
    pub arrive_if_canonical_elsewhere: bool,
}

/// `None` when no row matches: the file is not a candidate (blob unchanged and disk equals the baseline, or a
/// detached file whose blob is unchanged).
pub fn decide(input: &DecideInput) -> Option<DecideOutput> {
    if input.stay_detached {
        return None;
    }
    if !input.blob_changed && input.disk_eq_synced {
        return None;
    }
    let owner = input.role == Role::Owner;
    let out = |row, action, event, arrive| {
        Some(DecideOutput {
            row,
            action,
            event,
            arrive_if_canonical_elsewhere: arrive,
        })
    };
    // Row 6's action, which rows 5 (under jj) and 6 share.
    let row6 = |row| {
        if owner {
            out(
                row,
                DecideAction::CreateFlipSeeded,
                Some(EventKind::Seeded),
                false,
            )
        } else {
            out(
                row,
                DecideAction::DetachAsk,
                Some(EventKind::Detached),
                false,
            )
        }
    };
    if !input.blob_changed {
        // Here `disk_eq_synced` is false.
        if !input.disk_eq_blob {
            return out(Row::R1, DecideAction::OrdinarySync, None, false);
        }
        return if owner {
            out(
                Row::R2,
                DecideAction::OrdinarySync,
                Some(EventKind::Discarded),
                false,
            )
        } else {
            out(
                Row::R2,
                DecideAction::DetachNotice,
                Some(EventKind::Detached),
                false,
            )
        };
    }
    if input.plain_commits {
        return out(
            Row::R3,
            DecideAction::Relabel,
            Some(EventKind::MovedForward),
            false,
        );
    }
    if input.disk_eq_synced {
        return out(
            Row::R4,
            DecideAction::Relabel,
            Some(EventKind::MovedForward),
            input.disk_eq_blob,
        );
    }
    if input.disk_eq_blob {
        if input.jj {
            return row6(Row::R5);
        }
        return out(Row::R5, DecideAction::Arrive, None, false);
    }
    row6(Row::R6)
}

/// True when the span is non-empty and every subject is a plain `git commit` (not a merge, cherry-pick or revert).
pub fn plain_commits(reflog: Option<&[String]>) -> bool {
    match reflog {
        Some(log) if !log.is_empty() => log.iter().all(|s| {
            ["commit:", "commit (amend):", "commit (initial):"]
                .iter()
                .any(|p| s.starts_with(p))
        }),
        _ => false,
    }
}
