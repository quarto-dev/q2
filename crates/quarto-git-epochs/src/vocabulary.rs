//! Event vocabulary (contract: "Event vocabulary"); equal to `fixtures/vocabulary.json`.

use serde::{Deserialize, Serialize};

pub const EVENTS: [&str; 8] = [
    "flipped",
    "switched",
    "detached",
    "reattached",
    "moved-forward",
    "joined",
    "seeded",
    "discarded",
];

/// The change message that marks the owner's row 2 discard (decision AX); equal to
/// `fixtures/vocabulary.json`'s `discardChangeMessage`.
pub const DISCARD_CHANGE_MESSAGE: &str = "git:discarded";

/// Swap phases (G26).
pub const SWAP_EVENTS: [&str; 3] = ["pending", "done", "unavailable"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventKind {
    Flipped,
    Switched,
    Detached,
    Reattached,
    MovedForward,
    Joined,
    Seeded,
    Discarded,
}

impl EventKind {
    pub const ALL: [EventKind; 8] = [
        EventKind::Flipped,
        EventKind::Switched,
        EventKind::Detached,
        EventKind::Reattached,
        EventKind::MovedForward,
        EventKind::Joined,
        EventKind::Seeded,
        EventKind::Discarded,
    ];

    pub fn as_str(self) -> &'static str {
        EVENTS[self as usize]
    }
}
