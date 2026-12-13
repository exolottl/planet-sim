//! Notable events, in the shape of the replay format's `events` list and `events.jsonl`.

use serde::{Deserialize, Serialize};

use crate::config::Nudge;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub year: u32,
    pub day: u32,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    Landing {
        citizens: Vec<u32>,
        x: i32,
        y: i32,
    },
    Birth {
        citizen: u32,
        parents: [u32; 2],
        x: i32,
        y: i32,
    },
    Death {
        citizen: u32,
        cause: DeathCause,
        age: u32,
        x: i32,
        y: i32,
    },
    Partnered {
        citizens: [u32; 2],
    },
    HutBuilt {
        hut: u32,
        builder: u32,
        x: i32,
        y: i32,
    },
    HutAbandoned {
        hut: u32,
        x: i32,
        y: i32,
    },
    SettlementFounded {
        settlement: u32,
        x: i32,
        y: i32,
    },
    /// A god-mode intervention was applied (docs/live-protocol.md).
    Nudge {
        /// Position of the nudge in the run config's `nudges` list.
        id: u32,
        nudge: Nudge,
        /// Plague only: how many citizens it killed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        died: Option<u32>,
    },
    SettlementAbandoned {
        settlement: u32,
        x: i32,
        y: i32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeathCause {
    Starvation,
    Thirst,
    OldAge,
    Other,
}
