//! Arrival (G9, G14): what one file does after a decision that applies a new blob. Pure.
//! See the contract, "Arrival". Field and action names come from
//! `fixtures/decision-tables/arrival-cases.json`.

use crate::vocabulary::EventKind;
use serde::{Deserialize, Serialize};

/// Which peer is deciding. An input of [`crate::decide::decide`] and [`arrival_case`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Peer {
    Hub,
    Extension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Policy {
    ReadOnly,
    WriteBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attached {
    None,
    Canonical,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrivalAction {
    #[serde(rename = "create-from-disk")]
    CreateFromDisk,
    #[serde(rename = "attach-silently")]
    AttachSilently,
    #[serde(rename = "join-with-notice")]
    JoinWithNotice,
    #[serde(rename = "join-and-warn")]
    JoinAndWarn,
    #[serde(rename = "detach-and-ask")]
    DetachAndAsk,
    #[serde(rename = "create-from-disk-unregistered")]
    CreateFromDiskUnregistered,
    #[serde(rename = "wait-5s-then-create")]
    WaitFiveSecondsThenCreate,
    #[serde(rename = "fork-then-attach")]
    ForkThenAttach,
    #[serde(rename = "create-from-content-no-history")]
    CreateFromContentNoHistory,
    #[serde(rename = "ordinary-sync")]
    OrdinarySync,
}

/// Text compares after CRLF normalization (G9, `core.autocrlf`).
pub fn normalize_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrivalCaseKind {
    Create,
    Attach,
    Join,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArrivalCaseInput {
    pub peer: Peer,
    pub role: crate::decide::Role,
    #[serde(default)]
    pub policy: Option<Policy>,
    pub kind: Kind,
    pub disk: String,
    #[serde(default)]
    pub doc: Option<String>,
    pub attached: Attached,
    #[serde(default)]
    pub canonical_unavailable: bool,
    #[serde(default)]
    pub live_under_other_path: bool,
    #[serde(default)]
    pub fork_syncs: Option<bool>,
    #[serde(default)]
    pub case_collision: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrivalCaseOutput {
    pub case: ArrivalCaseKind,
    pub action: ArrivalAction,
    pub event: Option<EventKind>,
}

/// The arrival (contract: "Arrival"). It runs only on a disk that equals the blob, so it has no retire step
/// and no jj case.
pub fn arrival_case(i: &ArrivalCaseInput) -> ArrivalCaseOutput {
    let hub = i.peer == Peer::Hub;
    let ev = Some(if hub {
        EventKind::Flipped
    } else {
        EventKind::Switched
    });
    let no_doc = i.doc.is_none() || i.canonical_unavailable;
    let case = if no_doc {
        ArrivalCaseKind::Create
    } else if Some(&i.disk) == i.doc.as_ref() {
        ArrivalCaseKind::Attach
    } else {
        ArrivalCaseKind::Join
    };
    let mut result = match case {
        ArrivalCaseKind::Create => ArrivalCaseOutput {
            case,
            action: if i.canonical_unavailable {
                ArrivalAction::WaitFiveSecondsThenCreate
            } else {
                ArrivalAction::CreateFromDisk
            },
            event: ev,
        },
        ArrivalCaseKind::Attach => ArrivalCaseOutput {
            case,
            action: ArrivalAction::AttachSilently,
            event: ev,
        },
        ArrivalCaseKind::Join if hub => ArrivalCaseOutput {
            case,
            action: ArrivalAction::JoinAndWarn,
            event: Some(EventKind::Joined),
        },
        ArrivalCaseKind::Join => ArrivalCaseOutput {
            case,
            action: ArrivalAction::JoinWithNotice,
            event: Some(EventKind::Switched),
        },
    };

    // ReadOnly attaches only when the disk equals the document; otherwise it creates and leaves the document
    // unregistered. It never joins.
    if i.policy == Some(Policy::ReadOnly) && result.case != ArrivalCaseKind::Attach {
        result = ArrivalCaseOutput {
            case: ArrivalCaseKind::Create,
            action: ArrivalAction::CreateFromDiskUnregistered,
            event: None,
        };
    }

    // A document live under another path is forked, never attached twice (G12).
    if i.live_under_other_path
        && matches!(
            result.action,
            ArrivalAction::AttachSilently
                | ArrivalAction::JoinWithNotice
                | ArrivalAction::JoinAndWarn
        )
    {
        result.action = if i.fork_syncs == Some(false) {
            ArrivalAction::CreateFromContentNoHistory
        } else {
            ArrivalAction::ForkThenAttach
        };
    }

    if i.case_collision {
        return ArrivalCaseOutput {
            case: result.case,
            action: ArrivalAction::OrdinarySync,
            event: None,
        };
    }
    result
}
