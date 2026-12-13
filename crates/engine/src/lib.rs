//! Deterministic planet simulation core.
//!
//! Rules: all randomness comes from the run's seeded `rand_chacha` stream (`rng::SimRng`); no time,
//! thread or hash-map-order dependence; no I/O. Writing files belongs in the `store` crate.

pub mod config;
pub mod events;
pub mod metrics;
pub mod replay;
pub mod rng;
pub mod sim;
pub mod world;

pub use config::FullConfig;
pub use sim::{Sim, Snapshot, YearOutput};
